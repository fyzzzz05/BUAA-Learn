"""Persisted course-question runs that can outlive a page or be resumed after a restart."""

import asyncio
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from threading import Event, Lock, RLock
from uuid import uuid4

from .learning import LearningError
from .replay_assistant import Question, ReplayCancelled, answer_question, replay_progress
from .replay_attachments import extract_attachments
from .store import now


class ReplayRuns:
    active = frozenset({"queued", "running", "cancelling"})
    recoverable = frozenset({"interrupted", "failed", "cancelled"})

    def __init__(self, store, database, *, platform_summaries=None):
        self.store = store
        self.database = database
        self.platform_summaries = platform_summaries
        self.lock = RLock()
        self.executor = ThreadPoolExecutor(max_workers=2, thread_name_prefix="course-question")
        self.running = {}
        self.closing = False
        self.watch_lock = Lock()
        self.watchers = {}

    def close(self):
        with self.lock:
            self.closing = True
            for (owner, identifier), stop in self.running.items():
                stop.set()
                self._notify(owner, identifier)
        self.executor.shutdown(wait=False)

    def start(self, owner, body, configuration):
        identifier = body.request_id or uuid4().hex
        excluded = {"request_id"} if body.replay_range else {"request_id", "replay_range"}
        signature = sha256(body.model_dump_json(exclude=excluded).encode()).hexdigest()
        with self.lock:
            existing = self.store.get(owner, "replay_run", identifier)
            if existing:
                if existing["signature"] != signature:
                    raise LearningError("此问答编号已用于另一条消息")
                return self._view(owner, existing)
        prepared = extract_attachments(body.attachments)
        with self.lock:
            existing = self.store.get(owner, "replay_run", identifier)
            if existing:
                if existing["signature"] != signature:
                    raise LearningError("此问答编号已用于另一条消息")
                return self._view(owner, existing)
            if self.store.get(owner, "replay_request", identifier):
                raise LearningError("此问答编号已被使用")
            if prepared:
                self.store.put(owner, "replay_attachment", identifier, prepared)
            run = {"id": identifier, "signature": signature, "provider_url": configuration[0],
                   "model": configuration[1], "question": body.model_dump(exclude={"attachments", "request_id"}),
                   "attachments": [item["name"] for item in prepared.values()], "created_at": now()}
            return self._schedule(owner, run, configuration)

    def get(self, owner, identifier):
        with self.lock:
            run = self.store.get(owner, "replay_run", identifier)
            return self._view(owner, run) if run else None

    async def updates(self, owner, identifier):
        """Yield the current run and coalesce changes while the listener is busy."""
        key = owner, identifier
        changed = asyncio.Event()
        watcher = asyncio.get_running_loop(), changed
        with self.watch_lock:
            self.watchers.setdefault(key, set()).add(watcher)
        try:
            previous = None
            while True:
                # Subscribe before reading, so the initial snapshot can't miss a transition.
                changed.clear()
                run = await asyncio.to_thread(self.get, owner, identifier)
                if run is None:
                    return
                if run != previous:
                    yield run
                    previous = run
                if self.closing or run["status"] not in self.active:
                    return
                await changed.wait()
        finally:
            with self.watch_lock:
                watchers = self.watchers[key]
                watchers.remove(watcher)
                if not watchers:
                    del self.watchers[key]

    def _notify(self, owner, identifier):
        with self.watch_lock:
            for loop, changed in self.watchers.get((owner, identifier), ()):
                loop.call_soon_threadsafe(changed.set)

    def recent(self, owner):
        with self.lock:
            return [self._view(owner, item["body"]) for item in self.store.recent(owner, "replay_run", 30)]

    def resume(self, owner, identifier, configuration):
        with self.lock:
            run = self.store.get(owner, "replay_run", identifier)
            if not run:
                return None
            view = self._view(owner, run)
            if view["status"] not in self.recoverable or view.get("result"):
                return view
            if (run["provider_url"], run["model"]) != configuration[:2]:
                raise LearningError("请切回本次问答使用的模型服务和模型后再继续")
            return self._schedule(owner, run, configuration, recovering=True)

    def cancel(self, owner, identifier):
        with self.lock:
            run = self.store.get(owner, "replay_run", identifier)
            if not run:
                return None
            stop = self.running.get((owner, identifier))
            if stop and run["status"] in self.active and not self.store.get(owner, "replay_question", identifier):
                self._save(owner, run, "cancelling")
                stop.set()
            return self._view(owner, run)

    def _schedule(self, owner, run, configuration, *, recovering=False):
        if self.closing:
            raise LearningError("本地服务正在关闭，请重启后继续问答")
        identifier = run["id"]
        stop = Event()
        self.running[(owner, identifier)] = stop
        self._save(owner, run, "queued")
        self.executor.submit(self._execute, owner, run, configuration, stop, recovering)
        return self._view(owner, run)

    def _save(self, owner, run, status, error=None):
        run.update(status=status, error=error)
        self.store.put(owner, "replay_run", run["id"], run)
        self._notify(owner, run["id"])

    def _view(self, owner, run):
        identifier = run["id"]
        result = self.store.get(owner, "replay_question", identifier)
        trace = self.store.get(owner, "replay_request", identifier)
        status = run["status"]
        if result:
            status = result["progress"]["status"]
        elif status in self.active and (owner, identifier) not in self.running:
            status = "interrupted"
        question = run["question"]
        view = {"id": identifier, "status": status, "question": question["question"], "scope": question["scope"],
                "conversation": question["conversation"], "entry_lesson": question["entry_lesson"],
                "model": run["model"], "attachments": run["attachments"], "created_at": run["created_at"]}
        if question.get("replay_range"):
            view["replay_range"] = question["replay_range"]
        if trace:
            view["progress"] = {**replay_progress(trace), "status": status}
        if run.get("error"):
            view["error"] = run["error"]
        if result:
            view["result"] = result
        return view

    def _execute(self, owner, run, configuration, stop, recovering):
        identifier = run["id"]
        status, message = "failed", None
        previous = self.store.get(owner, "replay_checkpoint", identifier, {}) if recovering else None
        saved_checkpoint = previous

        def checkpoint(snapshot):
            nonlocal saved_checkpoint
            if snapshot["evidence"] and snapshot != saved_checkpoint:
                self.store.put(owner, "replay_checkpoint", identifier, snapshot)
                saved_checkpoint = snapshot
            self._notify(owner, identifier)

        try:
            with self.lock:
                if stop.is_set():
                    raise ReplayCancelled("已停止问答")
                self._save(owner, run, "running")
            body = Question(**run["question"], request_id=identifier)
            prepared = self.store.get(owner, "replay_attachment", identifier, {})
            result = answer_question(self.store, owner, self.database, configuration, body, prepared_attachments=prepared,
                                     stop=stop.is_set, checkpoint=previous, on_checkpoint=checkpoint,
                                     platform_summaries=self.platform_summaries)
            status = result["progress"]["status"]
            if not result.get("material_request"):
                self.store.remove(owner, "replay_checkpoint", identifier)
        except ReplayCancelled:
            status = "interrupted" if self.closing else "cancelled"
            if status == "interrupted":
                trace = self.store.get(owner, "replay_request", identifier)
                if trace:
                    self.store.put(owner, "replay_request", identifier, {**trace, "status": status})
        except LearningError as failure:
            message = str(failure)
        except Exception:
            message = "本地问答执行失败，可继续本次问答"
        finally:
            with self.lock:
                self._save(owner, run, status, message)
                self.running.pop((owner, identifier), None)
