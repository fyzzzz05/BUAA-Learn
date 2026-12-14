import os
import re
import secrets
import sys
from collections.abc import AsyncIterator
from contextlib import aclosing, asynccontextmanager
from pathlib import Path
from typing import Annotated
from urllib.parse import quote, urlparse

from fastapi import Depends, FastAPI, HTTPException, Query, Request
from fastapi import Path as ApiPath
from fastapi.responses import FileResponse, JSONResponse, Response
from fastapi.sse import EventSourceResponse
from pydantic import BaseModel, Field, SecretStr
from starlette.middleware.trustedhost import TrustedHostMiddleware

from .auth import Auth
from .learning import LearningError, Model
from .materials import time_label
from .portal import LoginRequired, PortalError
from .replay_assistant import (
    Question,
    answer_question,
    assistant_diagnostics,
    assistant_history,
    assistant_models,
    assistant_scopes,
    assistant_usage,
    replay_progress,
    reveal_practice_record,
    transcript_context,
)
from .replay_runs import ReplayRuns
from .service import Service
from .store import Store


class AutomationInput(BaseModel):
    enabled: bool
    interval_minutes: int = Field(default=120, ge=120, le=120)
    auto_analyze: bool = False


class ModelInput(BaseModel):
    base_url: str = Field(max_length=1000)
    model: str = Field(min_length=1, max_length=200)
    api_key: SecretStr | None = None
    assistant_models: list[str] | None = Field(default=None, max_length=20)


class MaterialDecision(BaseModel):
    approve: bool


class TaskInput(BaseModel):
    done: bool


def create_app(directory=None, *, desktop_token=None):
    directory = Path(directory or os.getenv("BUAA_DATA_DIR", "./data")).resolve()
    replay_database = Path(os.getenv("BUAA_REPLAY_DB") or directory / "replay-index.sqlite3")
    store = Store(directory)
    auth = Auth(store)
    protector = None
    if desktop_token and sys.platform == "win32":
        from . import windows_secrets

        protector = windows_secrets
    elif desktop_token and sys.platform == "darwin":
        from . import macos_secrets

        protector = macos_secrets
    model = Model(store, protector)
    service = Service(store, auth, model, replay_database)
    replay_runs = ReplayRuns(store, replay_database)

    def on_connected(account):
        service.enqueue("sync", owner=account)
        service.enqueue_replay_backfill(account)

    auth.on_connected = on_connected

    @asynccontextmanager
    async def lifespan(app):
        service.start()
        yield
        replay_runs.close()
        service.close()
        auth.logout()
        # Workers blocked on an external provider may still finish during process shutdown.
        # SQLite connections are released by process exit after daemon workers terminate.

    app = FastAPI(title="BUAA Learning Agent", version="0.2.4", lifespan=lifespan,
                  docs_url=None, redoc_url=None, openapi_url=None)
    app.state.store, app.state.auth, app.state.service, app.state.model = store, auth, service, model
    app.add_middleware(TrustedHostMiddleware, allowed_hosts=["127.0.0.1", "localhost", "[::1]"])

    @app.middleware("http")
    async def local_boundary(request: Request, call_next):
        if desktop_token and not secrets.compare_digest(
                request.headers.get("x-buaa-desktop", "").encode(), desktop_token.encode()):
            return JSONResponse({"detail": "请通过 BUAA Learn 桌面应用访问"}, status_code=403)
        if request.url.path.startswith("/api/") and request.method not in ("GET", "HEAD", "OPTIONS"):
            origin = request.headers.get("origin")
            if (request.headers.get("x-buaa-local") != "1" or
                    (origin and urlparse(origin).netloc != request.headers.get("host"))):
                return JSONResponse({"detail": "请通过本地学习页面发起操作"}, status_code=403)
        response = await call_next(request)
        response.headers["Cache-Control"] = "no-store"
        response.headers["X-Content-Type-Options"] = "nosniff"
        response.headers["Referrer-Policy"] = "no-referrer"
        response.headers["Content-Security-Policy"] = (
            "default-src 'self'; script-src 'self'; style-src 'self'; "
            "img-src 'self' https://resource.msa.buaa.edu.cn; "
            "media-src https://resource.msa.buaa.edu.cn; "
            "connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
        )
        return response

    if desktop_token:
        @app.get("/api/desktop/health")
        def desktop_health() -> dict:
            return {"status": "ready", "version": "0.2.4", "data_directory": str(store.directory)}

        @app.post("/api/desktop/quit")
        def desktop_quit() -> dict:
            shutdown = getattr(app.state, "desktop_shutdown", None)
            if shutdown:
                replay_runs.close()
                shutdown()
            return {"status": "stopping"}

    @app.exception_handler(PortalError)
    async def portal_error(request, exc):
        return JSONResponse({"detail": str(exc)}, status_code=401 if isinstance(exc, LoginRequired) else 502)

    @app.exception_handler(LearningError)
    async def model_error(request, exc):
        return JSONResponse({"detail": str(exc)}, status_code=400)

    @app.exception_handler(Exception)
    async def internal_error(request: Request, exc: Exception):
        if request.url.path.startswith("/api/"):
            return JSONResponse(
                {"detail": "本地服务处理请求时出错，请重试（HTTP 500）"},
                status_code=500,
                headers={"Cache-Control": "no-store"},
            )
        return Response(status_code=500)

    def owner():
        if not auth.owner:
            raise LoginRequired("请先登录北航统一身份认证")
        return auth.owner

    @app.get("/api/assistant")
    def assistant_context() -> dict:
        account = owner()
        return {
            "scopes": assistant_scopes(store, account, replay_database),
            "history": assistant_history(store, account),
            "models": assistant_models(model),
        }

    @app.post("/api/assistant/index", status_code=202)
    def assistant_reindex_cache() -> dict:
        return service.enqueue("replay-index", owner=owner())

    @app.get("/api/assistant/usage")
    def assistant_usage_view(
        scope: Annotated[str, Query(min_length=1, max_length=160)],
        conversation: Annotated[str | None, Query(pattern=r"^[a-f0-9-]{36}$")] = None,
    ) -> dict:
        return assistant_usage(store, owner(), scope, conversation)

    def assistant_configuration(selected: str | None):
        with model.lock:
            if not model.ready:
                raise LearningError("请先在模型与设置中配置学习模型")
            selected = selected or model.model
            if selected not in {item["id"] for item in assistant_models(model)}:
                raise LearningError("所选模型不在当前模型服务列表中，请重新选择")
            return model.base_url, selected, model.key

    @app.post("/api/assistant")
    def assistant_ask(body: Question) -> dict:
        return answer_question(store, owner(), replay_database, assistant_configuration(body.model), body)

    @app.get("/api/assistant/runs")
    def assistant_runs() -> dict:
        return {"runs": replay_runs.recent(owner())}

    @app.post("/api/assistant/runs", status_code=202)
    def start_assistant_run(body: Question) -> dict:
        return replay_runs.start(owner(), body, assistant_configuration(body.model))

    @app.get("/api/assistant/runs/{identifier}")
    def assistant_run(identifier: Annotated[str, ApiPath(pattern=r"^[a-f0-9]{32}$")],
                      account: Annotated[str, Depends(owner)]) -> dict:
        run = replay_runs.get(account, identifier)
        if not run:
            raise HTTPException(404, "找不到本次问答")
        return run

    @app.get("/api/assistant/runs/{identifier}/events", response_class=EventSourceResponse)
    async def assistant_run_events(account: Annotated[str, Depends(owner)],
                                   run: Annotated[dict, Depends(assistant_run)]) -> AsyncIterator[dict]:
        async with aclosing(replay_runs.updates(account, run["id"])) as updates:
            async for snapshot in updates:
                if auth.owner != account:
                    return
                yield snapshot

    @app.post("/api/assistant/runs/{identifier}/cancel")
    def cancel_assistant_run(identifier: Annotated[str, ApiPath(pattern=r"^[a-f0-9]{32}$")]) -> dict:
        run = replay_runs.cancel(owner(), identifier)
        if not run:
            raise HTTPException(404, "找不到本次问答")
        return run

    @app.post("/api/assistant/runs/{identifier}/resume", status_code=202)
    def resume_assistant_run(identifier: Annotated[str, ApiPath(pattern=r"^[a-f0-9]{32}$")]) -> dict:
        account = owner()
        run = replay_runs.get(account, identifier)
        if not run:
            raise HTTPException(404, "找不到本次问答")
        return replay_runs.resume(account, identifier, assistant_configuration(run["model"]))

    @app.post("/api/assistant/materials/{identifier}")
    def decide_materials(identifier: Annotated[str, ApiPath(pattern=r"^[a-f0-9]{32}$")], body: MaterialDecision) -> dict:
        return service.decide_material_request(owner(), identifier, body.approve)

    @app.get("/api/assistant/materials/{identifier}")
    def material_status(identifier: Annotated[str, ApiPath(pattern=r"^[a-f0-9]{32}$")]) -> dict:
        account = owner()
        record = store.get(account, "replay_question", identifier)
        if not record:
            raise HTTPException(404, "找不到本次问答")
        card = record.get("material_request", {})
        job = store.get(account, "job", card.get("job"), {})
        if card.get("status") == "fetching" and job:
            card.update(message=job["message"], status=job["status"])
        return record

    @app.get("/api/assistant/progress/{request_id}")
    def assistant_progress(request_id: Annotated[str, ApiPath(pattern=r"^[a-f0-9]{32}$")]) -> dict:
        trace = store.get(owner(), "replay_request", request_id)
        return replay_progress(trace) if trace and "target" in trace else {}

    @app.get("/api/assistant/diagnostics")
    def assistant_diagnostics_view() -> dict:
        return {"runs": assistant_diagnostics(store, owner())}

    @app.get("/api/assistant/transcript-context")
    def assistant_transcript_context(
        lesson_id: Annotated[str, Query(pattern=r"^[A-Za-z0-9_-]{1,64}$")],
        start: Annotated[float, Query(ge=0)],
        end: Annotated[float | None, Query(ge=0)] = None,
        pad: Annotated[float, Query(ge=5, le=90)] = 30.0,
    ) -> dict:
        account = owner()
        try:
            service.owned_lesson(account, lesson_id)
        except PortalError as exc:
            raise HTTPException(404, str(exc)) from exc
        return transcript_context(store, replay_database, account, lesson_id, start, end, pad)

    @app.post("/api/assistant/practice/{record_id}/reveal")
    def reveal_assistant_practice(
        record_id: Annotated[str, ApiPath(pattern=r"^[a-f0-9]{32}$")],
    ) -> dict:
        revealed = reveal_practice_record(store, owner(), record_id)
        if not revealed:
            raise HTTPException(404, "找不到该练习题的参考答案")
        return revealed

    @app.get("/api/state")
    def state() -> dict:
        account = auth.owner
        semester = store.get(account, "meta", "semester", {})
        courses = [row for row in store.list(account, "course") if row["semester"] == semester.get("id")]
        courses.sort(key=lambda row: (-row.get("recording_count", 0), str(row.get("code") or "")))
        notices = [{**point, "lesson_id": record["lesson_id"], "course_id": record["course_id"],
                    "course_name": record["course_name"], "lesson_title": record["lesson_title"]}
                   for record in store.list(account, "analysis") for point in record["notices"]]
        jobs = store.list(account, "job")
        active = [row for row in jobs if row["status"] in ("queued", "running")]
        recent = [row for row in jobs if row["status"] not in ("queued", "running")][:30]
        return {"auth": auth.status(), "semester": semester, "courses": courses,
                "schedule": store.get(account, "meta", "schedule", {"rows": []}),
                "timetable": service.timetable(account, semester.get("id")),
                "jobs": active + recent,
                "automations": store.list(account, "automation"),
                "tasks": [row for row in store.list(account, "task") if not row.get("superseded")],
                "notices": notices,
                "model": model.public()}

    @app.post("/api/auth/login", status_code=202)
    def login() -> dict:
        auth.start()
        return auth.status()

    @app.post("/api/auth/logout")
    def logout() -> dict:
        auth.logout()
        return auth.status()

    @app.post("/api/sync", status_code=202)
    def sync() -> dict:
        auth.require()
        return service.enqueue("sync")

    @app.post("/api/recordings/sync", status_code=202)
    def sync_recordings() -> dict:
        auth.require()
        return service.enqueue("recordings")

    @app.post("/api/schedule/sync", status_code=202)
    def sync_schedule() -> dict:
        auth.require()
        return service.enqueue("schedule")

    @app.post("/api/timetable/sync", status_code=202)
    def sync_timetable() -> dict:
        auth.require()
        return service.enqueue("timetable")

    @app.get("/api/courses/{course_id}")
    def course(course_id: str) -> dict:
        account = owner()
        row = service.owned_course(account, course_id)
        lessons = [lesson for lesson in store.list(account, "lesson") if lesson["course_id"] == course_id]
        lessons.sort(key=lambda lesson: lesson["date"], reverse=True)
        enriched = []
        for item in lessons:
            lesson_id = item["id"]
            analysis = store.get(account, "analysis", lesson_id) or {}
            material = store.get(account, "materials", lesson_id) or {}
            sections = [s for s in analysis.get("sections") or [] if s.get("kind") != "gap"]
            chapters = material.get("platform_chapters") or []
            psummary = material.get("platform_summary") or {}
            brief = ""
            if sections:
                titles = [str(s.get("title") or "").strip() for s in sections[:3] if s.get("title")]
                brief = " · ".join(titles)
            elif psummary.get("overview"):
                brief = str(psummary["overview"])[:80]
            elif chapters:
                titles = [str(c.get("title") or "").strip() for c in chapters[:3] if c.get("title")]
                brief = " · ".join(titles)
            keywords = (psummary.get("keywords") or [])[:4]
            enriched.append({
                **item,
                **({"brief": brief} if brief else {}),
                **({"keywords": keywords} if keywords else {}),
                "has_platform_summary": bool(chapters or psummary),
            })
        return {"course": row, "lessons": enriched,
                "automation": store.get(account, "automation", course_id)}

    @app.post("/api/courses/{course_id}/sync", status_code=202)
    def sync_course(course_id: str) -> dict:
        service.owned_course(owner(), course_id)
        auth.require()
        return service.enqueue("course", course_id)

    @app.put("/api/courses/{course_id}/automation")
    def automation(course_id: str, body: AutomationInput) -> dict:
        return service.configure_automation(owner(), course_id, **body.model_dump())

    @app.post("/api/courses/{course_id}/automation/run", status_code=202)
    def run_automation(course_id: str) -> dict:
        service.owned_course(owner(), course_id)
        if not store.get(owner(), "automation", course_id, {}).get("enabled"):
            raise HTTPException(400, "请先开启这门课的自动化")
        return service.enqueue("automation", course_id)

    @app.get("/api/lessons/{lesson_id}")
    def lesson(lesson_id: Annotated[str, ApiPath(pattern=r"^\d+$")]) -> dict:
        account = owner()
        return {"lesson": service.owned_lesson(account, lesson_id),
                "materials": store.get(account, "materials", lesson_id),
                "analysis": store.get(account, "analysis", lesson_id),
                "slides_pdf": service.slides_pdf_status(account, lesson_id)}

    @app.post("/api/lessons/{lesson_id}/slides/export", status_code=202)
    def export_slides_pdf(lesson_id: Annotated[str, ApiPath(pattern=r"^\d+$")]) -> dict:
        account = owner()
        service.owned_lesson(account, lesson_id)
        if not store.get(account, "materials", lesson_id, {}).get("slides"):
            raise HTTPException(400, "这节课暂无 PPT 截图，请先获取或刷新课堂材料")
        return service.enqueue("slides-pdf", lesson_id)

    @app.get("/api/lessons/{lesson_id}/slides/pdf")
    def download_slides_pdf(lesson_id: Annotated[str, ApiPath(pattern=r"^\d+$")]) -> FileResponse:
        account = owner()
        lesson = service.owned_lesson(account, lesson_id)
        if not service.slides_pdf_status(account, lesson_id):
            raise HTTPException(404, "尚未生成去重 PDF，请先导出")
        return FileResponse(service.slides_pdf_path(account, lesson_id), media_type="application/pdf",
                            filename=f"{lesson['course_name']}-{lesson['title']}-去重课件.pdf")

    @app.post("/api/lessons/{lesson_id}/materials", status_code=202)
    def fetch_lesson(lesson_id: str) -> dict:
        service.owned_lesson(owner(), lesson_id)
        auth.require()
        return service.enqueue("materials", lesson_id)

    @app.post("/api/lessons/{lesson_id}/analyze", status_code=202)
    def analyze_lesson(lesson_id: str) -> dict:
        service.owned_lesson(owner(), lesson_id)
        if not model.ready:
            raise LearningError("请先在设置中配置模型服务")
        return service.enqueue("analyze", lesson_id)

    @app.patch("/api/tasks/{task_id}")
    def task(task_id: str, body: TaskInput) -> dict:
        account = owner()
        row = store.get(account, "task", task_id)
        if not row:
            raise HTTPException(404, "未找到这项任务")
        row["done"] = body.done
        store.put(account, "task", task_id, row)
        return row

    @app.put("/api/model")
    def configure_model(body: ModelInput) -> dict:
        model.configure(body.base_url, body.model,
                        body.api_key.get_secret_value() if body.api_key is not None else None,
                        save=True, assistant_models=body.assistant_models)
        return model.public()

    @app.get("/api/lessons/{lesson_id}/transcript.txt", response_class=Response)
    def download_transcript(lesson_id: Annotated[str, ApiPath(pattern=r"^[0-9]+$")]) -> Response:
        account = owner()
        try:
            lesson = service.owned_lesson(account, lesson_id)
        except PortalError as exc:
            raise HTTPException(404, str(exc)) from exc
        material = store.get(account, "materials", lesson_id) or {}
        rows = material.get("segments") or []
        if not rows:
            raise HTTPException(404, "暂无课堂文本，请先获取材料")

        title = f"{lesson.get('course_name', '')}-{lesson['title']}"
        safe_title = re.sub(r'[<>:"/\\|?*\x00-\x1f]', "_", title).strip(" .")[:90]
        filename = f"{lesson_id}-{safe_title}-课堂文本.txt"
        lines = [
            f"[{time_label(row['start'])}–{time_label(row['end'])}] {row['text']}"
            for row in rows
        ]
        # A UTF-8 BOM also makes Chinese text readable in older Windows editors.
        content = ("\r\n".join(lines) + "\r\n").encode("utf-8-sig")
        return Response(content, media_type="text/plain; charset=utf-8", headers={
            "Content-Disposition": (
                f'attachment; filename="lesson-{lesson_id}-transcript.txt"; '
                f"filename*=UTF-8''{quote(filename, safe='')}"
            ),
            "Cache-Control": "no-store",
        })

    @app.get("/api/lessons/{lesson_id}/export")
    def export(lesson_id: str) -> Response:
        account = owner()
        lesson = service.owned_lesson(account, lesson_id)
        material = store.get(account, "materials", lesson_id)
        analysis = store.get(account, "analysis", lesson_id)
        lines = [f"# {lesson['course_name']} · {lesson['title']}", "", lesson["source_url"], "",
                 "自动识别与模型分析可能错误；作业和重要事项需核对原话。", ""]
        if analysis:
            if analysis.get("timeline_status") == "partial":
                lines += ["主题时间轴仍有待整理内容，已完成的学习内容保留。", ""]
                lines += [f"- {warning}" for warning in analysis.get("timeline_warnings", [])] + [""]
            for section in analysis["sections"]:
                title = " · " + section["title"] if section.get("title") else ""
                lines += [f"## {time_label(section['start'])}–{time_label(section['end'])}{title}",
                          "", section["summary"], ""]
                if section.get("knowledge_points"):
                    lines += ["本段知识点：", ""] + [f"- {row['text']}" for row in section["knowledge_points"]] + [""]
            if analysis.get("timeline_status") == "partial" and analysis.get("text_summaries"):
                lines += ["## 已完成的文本摘要", ""]
                for section in analysis["text_summaries"]:
                    lines += [f"### {time_label(section['start'])}–{time_label(section['end'])}",
                              "", section["summary"], ""]
            for key, title in [("knowledge_points", "知识点"), ("assignments", "作业（待核验）"), ("notices", "重要事项")]:
                lines += [f"## {title}", ""]
                for row in analysis[key]:
                    source_range = row.get("source_range")
                    refs = (f"{time_label(source_range['start'])}–{time_label(source_range['end'])}"
                            if source_range else ", ".join(time_label(analysis["evidence"][x]["start"])
                                                          for x in row["evidence_ids"]))
                    lines += [f"- {row['text']}（{refs}）"]
                    if "deadline" in row:
                        lines += [f"  截止：{row['deadline']}；对象：{row['audience']}；提交：{row['submission']}"]
                if not analysis[key]:
                    lines += ["本次材料未提取到此类内容；识别文本可能不完整。"]
                lines += [""]
            lines += ["## 建议复习（非老师布置）", ""] + [f"- {x}" for x in analysis["review_suggestions"]] + [""]
        if material:
            lines += ["## 原始识别文本", ""]
            lines += [f"[{time_label(row['start'])}–{time_label(row['end'])}] {row['text']}\n"
                      for row in material["segments"]]
        return Response("\n".join(lines), media_type="text/markdown; charset=utf-8",
                        headers={"Content-Disposition": f'attachment; filename="lesson-{lesson_id}.md"'})

    app.frontend("/", directory=Path(__file__).parent / "static")
    return app


app = create_app(desktop_token=os.getenv("BUAA_DESKTOP_TOKEN"))
