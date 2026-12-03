import hashlib
import logging
import queue
import sqlite3
import threading
import uuid
from datetime import date, timedelta
from pathlib import Path
from traceback import extract_tb

from . import learning, materials, replay_index, replay_schedule, slide_export
from .portal import LoginRequired, PortalError
from .store import now

# Teaching weeks from the same BUAA calendar used by the native timetable.
TEACHING_TERMS = {
    "2026-20271": (date(2026, 9, 7), 19),
    "2026-20272": (date(2027, 3, 1), 18),
    "2026-20273": (date(2027, 7, 5), 8),
}


logger = logging.getLogger(__name__)


class Service:
    def __init__(self, store, auth, model, replay_database=None):
        self.store, self.auth, self.model = store, auth, model
        self.replay_database = replay_database
        self.queue = queue.Queue()
        self.stop = threading.Event()
        self.lock = threading.RLock()
        self.workers = []

    def start(self):
        # Pending work cannot safely resume without the user's in-memory school session.
        for job in self.store.list(self.auth.owner, "job"):
            if job["status"] in ("queued", "running"):
                job.update(status="interrupted", message="服务已重启，请重新运行此任务", finished_at=now())
                self.store.put(self.auth.owner, "job", job["id"], job)
        self.enqueue_replay_backfill(self.auth.owner)
        for target in (self._worker, self._scheduler):
            thread = threading.Thread(target=target, daemon=True)
            thread.start()
            self.workers.append(thread)

    def close(self):
        self.stop.set()
        self.auth.cancel.set()
        for thread in self.workers:
            thread.join(timeout=3)

    def enqueue(self, kind, target="", owner=None):
        owner = owner or self.auth.owner
        if not owner:
            raise LoginRequired("请先登录并同步课程")
        with self.lock:
            for row in self.store.list(owner, "job"):
                if row["kind"] == kind and row["target"] == target and row["status"] in ("queued", "running"):
                    return row
            job = {"id": uuid.uuid4().hex, "kind": kind, "target": target,
                   "status": "queued", "message": "等待处理", "created_at": now()}
            if kind in ("analyze", "materials", "slides-pdf"):
                lesson = self.store.get(owner, "lesson", target, {})
                job.update(course_name=lesson.get("course_name", ""), lesson_title=lesson.get("title", ""))
            elif kind in ("course", "automation"):
                job["course_name"] = self.store.get(owner, "course", target, {}).get("name", "")
            self.store.put(owner, "job", job["id"], job)
            self.queue.put((owner, job["id"]))
            return job

    def _worker(self):
        while not self.stop.is_set():
            try:
                owner, identifier = self.queue.get(timeout=0.5)
            except queue.Empty:
                continue
            job = self.store.get(owner, "job", identifier)
            try:
                self._update(owner, job, status="running", message="正在处理", started_at=now())
                message = self._execute(owner, job)
                self._update(owner, job, status="completed", message=message or "处理完成",
                             finished_at=now())
            except LoginRequired as exc:
                self._log_job_failure(job, "needs_login", exc, reason=str(exc))
                self._update(owner, job, status="needs_login", message=str(exc), finished_at=now())
            except (PortalError, learning.LearningError) as exc:
                self._log_job_failure(job, "failed", exc, reason=str(exc) if isinstance(exc, learning.LearningError) or job["kind"] == "analyze" else None)
                self._update(owner, job, status="failed", message=str(exc), finished_at=now())
            except Exception as exc:
                self._log_job_failure(job, "failed", exc)
                self._update(owner, job, status="failed", message="任务未完成，原始记录已保留，请重试",
                             finished_at=now())
            finally:
                self.queue.task_done()

    def _log_job_failure(self, job, status, error, *, reason=None):
        progress = job.get("progress") or {}
        stage = job.get("stage") or progress.get("stage") or "准备任务"
        counts = ""
        if stage == "课堂文本分析":
            counts = f" completed={progress['completed']}/{progress['total']}"
        if reason is None:
            frames = extract_tb(error.__traceback__)
            reason = "任务执行异常"
            if frames:
                frame = frames[-1]
                reason += f" ({Path(frame.filename).name}:{frame.lineno}, {frame.name})"
        logger.warning("%s job=%s id=%s status=%s stage=%s%s error=%s reason=%s",
                       replay_schedule.local_now().isoformat(), job["kind"], job["id"], status,
                       stage, counts, type(error).__name__, " ".join(reason.split())[:500])

    def _update(self, owner, job, **changes):
        job.update(changes)
        self.store.put(owner, "job", job["id"], job)

    def owned_course(self, owner, identifier):
        row = self.store.get(owner, "course", identifier)
        if not row:
            raise PortalError("未找到本人课程，请先同步本学期课程")
        return row

    def owned_lesson(self, owner, identifier):
        row = self.store.get(owner, "lesson", identifier)
        if not row:
            raise PortalError("未找到该课次，请先同步课程目录")
        self.owned_course(owner, row["course_id"])
        return row

    def _session(self, owner):
        session = self.auth.require()
        if session.owner != owner:
            raise LoginRequired("登录账号已改变，请在当前账号中重新发起任务")
        return session

    def sync_semester(self, owner):
        session = self._session(owner)
        terms = session.terms()
        if not terms or not terms[0].get("xnxq"):
            raise PortalError("未找到默认学期，请稍后重试")
        semester = terms[0]["xnxq"]
        for row in session.courses(semester):
            old = self.store.get(owner, "course", row["id"], {})
            self.store.put(owner, "course", row["id"], {**old, **row, "synced_at": now()})
        self.store.put(owner, "meta", "semester", {"id": semester, "synced_at": now()})
        self.sync_timetable(owner)

    def sync_course(self, owner, identifier):
        course = self.owned_course(owner, identifier)
        session = self._session(owner)
        try:
            updated, lessons = materials.sync_lessons(session, course)
        except PortalError as exc:
            course.update(sync_error=str(exc), checked_at=now())
            self.store.put(owner, "course", identifier, course)
            raise
        updated.update(checked_at=now(), sync_error="", lesson_count=len(lessons),
                       recording_count=sum(row["has_recording"] for row in lessons))
        self.store.put(owner, "course", identifier, updated)
        for lesson in lessons:
            old = self.store.get(owner, "lesson", lesson["id"], {})
            self.store.put(owner, "lesson", lesson["id"], {**old, **lesson})
        return lessons

    def sync_recordings(self, owner, progress):
        self._session(owner)
        semester = self.store.get(owner, "meta", "semester", {}).get("id")
        if not semester:
            raise PortalError("请先同步本学期课程")
        courses = [row for row in self.store.list(owner, "course")
                   if row.get("semester") == semester]
        failures = []
        added = 0
        for index, course in enumerate(courses):
            progress({"message": f"正在同步 {course.get('name', course['id'])}",
                      "progress": {"completed": index, "total": len(courses), "unit": "门"}})
            known = {row["id"] for row in self.store.list(owner, "lesson")
                     if row["course_id"] == course["id"] and row.get("has_recording")}
            try:
                lessons = self.sync_course(owner, course["id"])
            except LoginRequired:
                raise
            except PortalError:
                failures.append(course.get("name", course["id"]))
                continue
            added += sum(bool(row.get("has_recording")) and row["id"] not in known
                         for row in lessons)
        progress({"progress": {"completed": len(courses), "total": len(courses), "unit": "门"}})
        summary = f"已同步 {len(courses) - len(failures)} 门课程，新增 {added} 节回放。"
        if failures:
            raise PortalError(summary + "以下课程同步失败，请重试：" + "、".join(failures))
        return summary

    def fetch_materials(self, owner, identifier):
        lesson = self.owned_lesson(owner, identifier)
        if not lesson["has_recording"]:
            raise PortalError("这节课尚未生成回放")
        session = self._session(owner)
        # Refresh the signed cross-system session before authenticated material reads.
        session.establish_recording(self.owned_course(owner, lesson["course_id"]))
        data = materials.load_materials(session, lesson)
        if summary := data.pop("platform_summary", None):
            self.save_platform_summary(owner, identifier, summary)
        if "platform_chapters" not in data:
            previous = self.store.get(owner, "materials", identifier, {})
            if data.get("digest") and previous.get("digest") == data["digest"] and previous.get("platform_chapters"):
                data["platform_chapters"] = previous["platform_chapters"]
        self.store.put(owner, "materials", identifier, data)
        lesson.update(materials_at=now(), segment_count=len(data["segments"]),
                      slide_count=len(data["slides"]))
        self.store.put(owner, "lesson", identifier, lesson)
        if self.replay_database is not None:
            self.index_replay_materials(owner, lesson, data)
        return data

    def save_platform_summary(self, owner, lesson_id, data):
        with self.lock:
            cached = self.store.get(owner, "platform_summary", lesson_id, {})
            summary = {**cached, **{key: value for key, value in data.items() if value}}
            if summary != cached:
                self.store.put(owner, "platform_summary", lesson_id, summary)

    def course_platform_summaries(self, owner, course_id, lesson_ids):
        course = self.owned_course(owner, course_id)
        rows = [self.owned_lesson(owner, lesson_id) for lesson_id in lesson_ids]
        if any(row["course_id"] != course_id for row in rows):
            raise learning.LearningError("智能摘要须来自当前课程")
        result = {row["id"]: self.store.get(owner, "platform_summary", row["id"], {}) for row in rows}
        missing = [row for row in rows if row.get("has_recording") and not result[row["id"]].get("summary")]
        if not missing:
            return result, False
        try:
            session = self._session(owner)
            session.establish_recording(course)
        except LoginRequired:
            return result, True
        except PortalError:
            return result, False
        for row in missing:
            try:
                data = materials.load_platform_summary(session, row)
            except LoginRequired:
                return result, True
            except PortalError:
                continue
            if data:
                self.save_platform_summary(owner, row["id"], data)
                result[row["id"]] = self.store.get(owner, "platform_summary", row["id"], {})
        return result, False

    def index_replay_materials(self, owner, lesson, data):
        try:
            status = replay_index.index_cached_lesson(self.replay_database, owner, lesson, data)
        except (OSError, ValueError, KeyError, TypeError, sqlite3.Error) as exc:
            logger.warning("回放索引失败 lesson=%s error=%s", lesson["id"], type(exc).__name__)
            status = "failed"
        self.store.put(owner, "replay_index", lesson["id"], {"status": status, "material_digest": data.get("digest")})
        return status

    def decide_material_request(self, owner, identifier, approve):
        with self.lock:
            record = self.store.get(owner, "replay_question", identifier)
            card = (record or {}).get("material_request")
            if record and "material_receipt" in record:
                return record
            if not card:
                raise learning.LearningError("找不到待批准的资料请求")
            if card["status"] == "declined":
                return record
            job = self.store.get(owner, "job", card.get("job"), {})
            if job.get("status") in ("queued", "running", "completed"):
                return record
            if approve:
                self._session(owner)
                for row in card["lessons"]:
                    if self.owned_lesson(owner, row["id"])["course_id"] != card["course_id"]:
                        raise learning.LearningError("课次所属课程已变更，请重新提问")
                job = self.enqueue("assistant-materials", identifier, owner)
                card.update(status="fetching", job=job["id"])
            else:
                card["status"] = "declined"
                self.store.remove(owner, "replay_checkpoint", identifier)
            self.store.put(owner, "replay_question", identifier, record)
            return record

    def fetch_and_resume_question(self, owner, identifier, progress):
        from .replay_assistant import Question, answer_question

        with self.lock:
            record = self.store.get(owner, "replay_question", identifier) or {}
            card = record.get("material_request", {})
            if card.get("status") != "fetching":
                raise learning.LearningError("本次资料获取尚未获得批准")
        done = card.setdefault("fetched", [])
        for item in card["lessons"]:
            lesson_id = item["id"]
            if lesson_id in done:
                continue
            if self.owned_lesson(owner, lesson_id)["course_id"] != card["course_id"]:
                raise learning.LearningError("课次所属课程已变更，请重新提问")
            progress(f"正在获取{item['title']}的回放资料（{len(done) + 1}/{len(card['lessons'])}）")
            data = self.fetch_materials(owner, lesson_id)
            absent = [name for name, field in (("字幕", "segments"), ("PPT", "slides"))
                      if name in item["missing"] and not data.get(field)]
            if self.store.get(owner, "replay_index", lesson_id, {}).get("status") == "failed":
                raise learning.LearningError("资料已取回，建立问答索引失败，可重试")
            if absent:
                card.setdefault("unavailable", []).append(f"{item['title']}缺少{'、'.join(absent)}")
            done.append(lesson_id)
            self.store.put(owner, "replay_question", identifier, record)
        progress("资料获取完成，正在回答原问题")
        with self.model.lock:
            if not self.model.ready:
                raise learning.LearningError("请先在模型与设置中配置学习模型")
            configuration = (self.model.base_url, record["model"], self.model.key)
        body = Question(scope=record["scope"], question=record["question"], model=record["model"],
                        entry_lesson=record.get("entry_lesson"), conversation=record.get("conversation"),
                        replay_range=record.get("replay_range"),
                        retry_of=identifier, reuse_attachments_from=identifier if record.get("attachment_set") else None)
        checkpoint = self.store.get(owner, "replay_checkpoint", identifier)
        answer_question(self.store, owner, self.replay_database, configuration, body, resume_record=identifier,
                        checkpoint=checkpoint)
        self.store.remove(owner, "replay_checkpoint", identifier)
        return "已回答原问题"

    def enqueue_replay_backfill(self, owner):
        if not owner or self.replay_database is None:
            return
        if self.store.pending_replay_materials(owner, recheck_all=not self.replay_database.is_file()):
            self.enqueue("replay-index", owner=owner)

    def backfill_replays(self, owner, progress):
        lessons = self.store.pending_replay_materials(owner, recheck_all=not self.replay_database.is_file())
        checked = failed = 0
        for lesson_id in lessons:
            lesson = self.store.get(owner, "lesson", lesson_id)
            if not lesson or not self.store.get(owner, "course", lesson["course_id"]):
                continue
            status = self.index_replay_materials(owner, lesson, self.store.get(owner, "materials", lesson_id))
            checked += 1
            failed += status == "failed"
            progress({"progress": {"completed": checked, "total": len(lessons), "unit": "讲"}})
        suffix = f"，{failed} 讲索引失败，可刷新课堂材料后重试" if failed else ""
        return f"已检查 {checked} 讲本地课堂索引{suffix}。"

    def analyze_lesson(self, owner, identifier, progress):
        lesson = self.owned_lesson(owner, identifier)
        if not self.model.ready:
            raise learning.LearningError("请先在设置中配置模型服务")
        data = self.store.get(owner, "materials", identifier)
        if not data:
            progress({"message": "正在获取课堂文本和 PPT 索引", "stage": "获取课堂材料"})
            data = self.fetch_materials(owner, identifier)
        result = learning.analyze(self.model, lesson, data, progress)
        progress({"message": "正在保存学习笔记", "stage": "保存笔记"})
        self.store.put(owner, "analysis", identifier, result)
        previous = {row["id"]: row for row in self.store.list(owner, "task")}
        new_tasks = learning.task_records(result, previous)
        active = {row["id"] for row in new_tasks}
        # Keep removed/reworded tasks as superseded rather than silently retaining them as current.
        for row in previous.values():
            if row["lesson_id"] == identifier and row["id"] not in active:
                self.store.put(owner, "task", row["id"], {**row, "superseded": True})
        for row in new_tasks:
            self.store.put(owner, "task", row["id"], {**row, "superseded": False})
        lesson.update(analysis_at=now())
        self.store.put(owner, "lesson", identifier, lesson)

    def _execute(self, owner, job):
        kind, target = job["kind"], job["target"]
        def progress(text):
            update = text if isinstance(text, dict) else {"message": text}
            if "progress" in update and "stage" in update["progress"]:
                update = {**update, "stage": update["progress"]["stage"]}
            self._update(owner, job, **update)
        if kind == "sync":
            self.sync_semester(owner)
        elif kind == "recordings":
            return self.sync_recordings(owner, progress)
        elif kind == "schedule":
            self.sync_timetable(owner)
        elif kind == "timetable":
            self.sync_semester_timetable(owner, progress)
        elif kind == "course":
            self.sync_course(owner, target)
        elif kind == "materials":
            self.fetch_materials(owner, target)
            index_status = self.store.get(owner, "replay_index", target, {}).get("status")
            if index_status == "failed":
                return "课堂材料已保存，学习助手索引失败，可刷新材料重试。"
        elif kind == "assistant-materials":
            return self.fetch_and_resume_question(owner, target, progress)
        elif kind == "replay-index":
            return self.backfill_replays(owner, progress)
        elif kind == "analyze":
            self.analyze_lesson(owner, target, progress)
        elif kind == "slides-pdf":
            self.export_slides_pdf(owner, target, progress)
        elif kind == "automation":
            self.run_automation(owner, target, progress)
        else:
            raise PortalError("无法识别的任务")

    def slides_pdf_path(self, owner, lesson_id):
        account = hashlib.sha256(owner.encode()).hexdigest()[:24]
        identifier = hashlib.sha256(lesson_id.encode()).hexdigest()[:24]
        return self.store.directory / "exports" / account / f"slides-{identifier}.pdf"

    def slides_pdf_status(self, owner, lesson_id):
        record = self.store.get(owner, "slides_pdf", lesson_id)
        if not record or not self.slides_pdf_path(owner, lesson_id).is_file():
            return None
        material = self.store.get(owner, "materials", lesson_id, {})
        return {**record, "current": record["digest"] == slide_export.slides_digest(material)}

    def export_slides_pdf(self, owner, lesson_id, progress):
        lesson = self.owned_lesson(owner, lesson_id)
        material = self.store.get(owner, "materials", lesson_id, {})
        if not material.get("slides"):
            raise PortalError("这节课暂无 PPT 截图，请先获取或刷新课堂材料")
        path = self.slides_pdf_path(owner, lesson_id)
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        path.parent.chmod(0o700)
        progress("正在下载课堂截图并按画面内容去重")
        result = slide_export.export_slides(material, lesson, path, progress)
        self.store.put(owner, "slides_pdf", lesson_id, {**result, "created_at": now()})

    def sync_timetable(self, owner):
        session = self._session(owner)
        today = replay_schedule.local_now().date()
        # Fetch real dates rather than guessing recurring weekdays across term breaks.
        start, end = today - timedelta(days=7), today + timedelta(days=21)
        rows = session.schedule(start.isoformat(), end.isoformat())
        self.store.put(owner, "meta", "automation_schedule", {
            "rows": rows, "start": start.isoformat(), "end": end.isoformat(), "synced_at": now()})
        monday = today - timedelta(days=today.weekday())
        self.store.put(owner, "meta", "schedule", {"rows": [row for row in rows
            if monday.isoformat() <= (row.get("date") or "") <= (monday + timedelta(days=6)).isoformat()],
            "synced_at": now()})
        for rule in self.store.list(owner, "automation"):
            self._plan_automation(owner, rule["course_id"])

    def timetable(self, owner, semester):
        cached = self.store.get(owner, "meta", "semester_schedule", {})
        term = TEACHING_TERMS.get(semester)
        if cached.get("semester") == semester and "rows" in cached:
            return {**cached, "complete": True}
        recent = self.store.get(owner, "meta", "automation_schedule", {})
        weekly = self.store.get(owner, "meta", "schedule", {})
        return {"start": term[0].isoformat() if term else None,
                "weeks": term[1] if term else None,
                "rows": recent.get("rows", weekly.get("rows", [])), "complete": False,
                "synced_at": recent.get("synced_at") or weekly.get("synced_at")}

    def sync_semester_timetable(self, owner, progress):
        semester = self.store.get(owner, "meta", "semester", {}).get("id")
        if not semester:
            self.sync_semester(owner)
            semester = self.store.get(owner, "meta", "semester", {}).get("id")
            if semester not in TEACHING_TERMS:
                return  # sync_semester already refreshed the rolling cache.
        term = TEACHING_TERMS.get(semester)
        if not term:
            self.sync_timetable(owner)
            return
        session = self._session(owner)
        start, weeks = term
        days = weeks * 7
        rows = []
        for offset in range(0, days, 28):
            first = (start + timedelta(days=offset)).isoformat()
            last = (start + timedelta(days=min(offset + 27, days - 1))).isoformat()
            progress(f"正在同步第 {offset // 7 + 1}–{min(offset // 7 + 4, weeks)} 周课表")
            rows.extend(row for row in session.schedule(first, last)
                        if first <= (row.get("date") or "") <= last)
        self.store.put(owner, "meta", "semester_schedule", {
            "semester": semester, "start": start.isoformat(), "weeks": weeks,
            "rows": rows, "synced_at": now()})

    def _schedule_rows(self, owner):
        rolling = self.store.get(owner, "meta", "automation_schedule", {})
        weekly = self.store.get(owner, "meta", "schedule", {})
        return rolling.get("rows", weekly.get("rows", []))

    def _plan_automation(self, owner, course_id, **changes):
        with self.lock:
            fresh = self.store.get(owner, "automation", course_id)
            if not fresh:
                return None
            fresh.update(changes)
            fresh = replay_schedule.plan(fresh, self._schedule_rows(owner))
            self.store.put(owner, "automation", course_id, fresh)
            return fresh

    def configure_automation(self, owner, course_id, enabled, interval_minutes=120, auto_analyze=False):
        self.owned_course(owner, course_id)
        if enabled and auto_analyze and not self.model.ready:
            raise learning.LearningError("请先配置模型，再开启自动分析")
        with self.lock:
            old = self.store.get(owner, "automation", course_id, {})
            record = {**old, "course_id": course_id, "enabled": enabled,
                      "interval_minutes": 120, "auto_analyze": auto_analyze,
                      "known": old.get("known", []), "updated_at": now()}
            self.store.put(owner, "automation", course_id, record)
            return self._plan_automation(owner, course_id)

    def scheduler_tick(self):
        owner = self.auth.owner
        if not owner:
            return
        rules = [r for r in self.store.list(owner, "automation") if r.get("enabled")]
        if not rules:
            return
        current = replay_schedule.local_now()
        calendar = self.store.get(owner, "meta", "automation_schedule", {})
        synced = replay_schedule.parse_date(calendar.get("synced_at"))
        requested = replay_schedule.parse_date(calendar.get("requested_at"))
        if (getattr(self.auth, "session", None) and
                (not synced or synced.date() < current.date()) and
                (not requested or current - requested >= replay_schedule.CHECK_INTERVAL)):
            # Throttle failures too; keep the last successful timetable on errors.
            self.store.put(owner, "meta", "automation_schedule", {
                **calendar, "requested_at": current.isoformat()})
            self.enqueue("schedule", owner=owner)
        for rule in rules:
            rule = self._plan_automation(owner, rule["course_id"])
            if rule["next_run"] and replay_schedule.parse_date(rule["next_run"]) <= current:
                self.enqueue("automation", rule["course_id"], owner=owner)

    def _scheduler(self):
        while not self.stop.wait(10):
            try:
                self.scheduler_tick()
            except Exception:
                # One failed tick must not kill future scheduled work.
                continue

    def run_automation(self, owner, course_id, progress):
        config = self._plan_automation(owner, course_id)
        if not config or not config["enabled"]:
            return
        current = replay_schedule.local_now()
        due = {key: watch for key, watch in config["watches"].items()
               if watch["status"] == "waiting" and replay_schedule.parse_date(watch["due_at"]) <= current}
        if not due:
            progress("等待上课次日开始检查" if config["next_run"] else "等待同步该课程的后续课表")
            return
        # Persist the retry time before any request, including expired-login failures.
        watches = config["watches"]
        for watch in due.values():
            watch["next_check"] = (current + replay_schedule.CHECK_INTERVAL).isoformat()
        self._plan_automation(owner, course_id, watches=watches, last_run=now())
        lessons = self.sync_course(owner, course_id)
        known = set(config["known"])
        for key, watch in due.items():
            candidates = [row for row in lessons if replay_schedule.matches(watch, row)]
            for lesson in candidates:
                if not lesson["has_recording"] or lesson["id"] in known:
                    continue
                fresh = self.store.get(owner, "automation", course_id)
                if not fresh or not fresh["enabled"]:
                    return
                progress(f"发现新回放：{lesson['title']}")
                data = self.fetch_materials(owner, lesson["id"])
                if not data.get("segments") and not data.get("slides"):
                    progress(f"{lesson['title']} 的回放已生成，课堂材料仍在准备，2小时后重查")
                    continue
                if fresh["auto_analyze"]:
                    self.analyze_lesson(owner, lesson["id"], progress)
                known.add(lesson["id"])
                self._plan_automation(owner, course_id, known=sorted(known))
            if candidates and all(row["has_recording"] and row["id"] in known for row in candidates):
                # Use the fresh watch map; another job may have added future dates.
                fresh = self.store.get(owner, "automation", course_id)
                watches = fresh["watches"]
                watches[key].update(status="completed", completed_at=now())
                self._plan_automation(owner, course_id, watches=watches)
        remaining = self.store.get(owner, "automation", course_id)["pending_count"]
        progress(f"本次检查完成，{remaining} 个课次等待回放；未就绪的课次每2小时重查")
