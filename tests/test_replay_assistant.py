import asyncio
import json
import re
from base64 import b64encode
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from io import BytesIO
from threading import Barrier, Event
from time import monotonic, sleep

import httpx2
import pytest
from fastapi.testclient import TestClient
from httpx2 import AsyncClient
from reportlab.pdfgen.canvas import Canvas

from buaa_agent import replay_assistant, replay_context, replay_runs
from buaa_agent.app import create_app
from buaa_agent.replay_attachments import AttachmentUpload, extract_attachments
from buaa_agent.replay_index import import_lesson, writable_index
from buaa_agent.replay_materials import Capture
from buaa_agent.replay_scope import lesson_selection
from buaa_agent.replay_time import ReplayTimeWindow, question_replay_window


def seeded_app(path, *, desktop_token=None):
    app = create_app(path, desktop_token=desktop_token)
    app.state.auth.profile = {"owner": "alice", "name": "样例"}
    store = app.state.store
    for owner, course, lesson in (("alice", "c1", "101"), ("bob", "c2", "102")):
        store.put(owner, "meta", "semester", {"id": "fixture"})
        store.put(owner, "course", course, {"id": course, "name": "交通工程", "semester": "fixture"})
        store.put(owner, "lesson", lesson, {
            "id": lesson, "title": "交通信号", "course_id": course,
        })
        import_lesson(path / "replay-index.sqlite3", lesson, [{
            "id": "s0", "start": 1, "end": 4, "text": "交通信号用于组织车流。 teacher@example.test",
        }], 15)
    store.put("alice", "materials", "101", {"videos": [
        {"type": "教师", "url": "https://resource.msa.buaa.edu.cn/example.mp4"},
    ]})
    with closing(writable_index(path / "replay-index.sqlite3")) as db, db:
        db.execute("INSERT INTO captures VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                   ("101", 6, "[0]", "", None, None, 0, "needs_review", 0))
        db.execute("UPDATE subtitle_windows SET capture=6 WHERE lesson='101'")
    app.state.model.configure("http://127.0.0.1:9998/v1", "example", "")
    return app


def fixture_course_route(context):
    question = context["question"].strip("。！？!?")
    if context.get("scope_reply") or question in {"按时间顺序概括整门课", "讲一下这门课的主要内容"}:
        return "course_topics"
    if question == "这节课主要讲了什么":
        return "single_lesson" if context["current_lesson"] else "course_topics"
    if context["current_lesson"] or question in {
        "能说说这节课老师怎么解释交通信号的吗", "这节课各段分别讲了什么",
        "我想知道这讲有哪些例子", "这节课提到什么", "再列一下这节课的提纲",
    } or question.startswith("请按讲授顺序概括这一讲"):
        return "single_lesson"
    return "question"


def install_model(
    monkeypatch, *, invalid=False, responses=False, quote=None, repeat=False, outline=False,
    observe=None, attachment=False, extra_searches=0, stall_after_evidence=False, ppt=False,
    answer_text=None, review=None, script=None, review_http_error=False, connection_error_at=None, http_error=None,
    script_reviews=False, route=None,
):
    requests = []
    answer_requests = 0
    total_requests = 0

    def complete(request):
        nonlocal answer_requests, total_requests
        body = json.loads(request.content)
        assert request.url.path == ("/v1/responses" if responses else "/v1/chat/completions")
        assert "teacher@example.test" not in request.content.decode()
        tool = body["tools"][-1]
        output_name = (tool if responses else tool["function"])["name"]
        routing = output_name == "route_course_question"
        total_requests += not routing
        reviewing = output_name == "review_evidence"
        # Tests that do not script the verifier track the answer-model requests separately.
        if not routing and (not reviewing or script_reviews):
            requests.append(body)
        if observe and not routing:
            observe(total_requests)
        if http_error and not routing and total_requests == http_error[0]:
            return httpx2.Response(http_error[1], json={"error": {"message": "fixture provider error"}})
        if reviewing and review_http_error:
            return httpx2.Response(503, json={"error": {"message": "fixture unavailable"}})
        if outline and not (reviewing or routing):
            assert len(body["tools"]) == 1
            assert "代表性字幕抽样" in request.content.decode()
            assert '"quotes"' not in json.dumps(tool)
        answer_requests += not (reviewing or routing)
        turn_number = answer_requests - extra_searches
        if routing:
            user = next(item["content"] for item in body.get("messages", body.get("input")) if item.get("role") == "user")
            if isinstance(user, list):
                user = user[0]["text"]
            context = json.loads(user)
            decision = route(context) if callable(route) else route or fixture_course_route(context)
            name, arguments = output_name, {"route": decision}
        elif script is not None and (not reviewing or script_reviews):
            name, arguments = script(len(requests), output_name, body)
        elif reviewing:
            name, arguments = output_name, review or {"unverified_sections": [], "missing": [], "notice_safe": True}
        elif ppt and turn_number == 1:
            name, arguments = "get_ppt_at", {"lesson_id": "101", "time": 1}
        elif turn_number <= 0:
            name, arguments = "search_lesson", {"query": f"补查{len(requests)}"}
        elif attachment and turn_number % 2:
            name, arguments = "read_attachment", {"attachment_id": "A1", "query": "报告"}
        elif turn_number == 1 and not outline and not attachment:
            name, arguments = "search_lesson", {"query": "交通信号"}
        elif not (attachment or ppt) and ((turn_number == 2 and not outline) or (repeat and turn_number == 3)):
            name, arguments = "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        else:
            name = output_name
            arguments = {"sections": [{
                "text": answer_text or ("报告记录了晚高峰的流量。" if attachment else "课堂字幕提到交通信号用于组织车流。"),
                "evidence_ids": ["E99" if invalid else "E1"],
            }], "insufficient": ""}
            if quote is not None:
                arguments["sections"][0]["quotes"] = [{"evidence_id": "E1", "text": quote}]
        call = "routing" if routing else f"call_{total_requests}"
        encoded = json.dumps(arguments, ensure_ascii=False)
        if responses:
            return httpx2.Response(200, json={
                "id": f"resp_{total_requests}", "created_at": 1, "object": "response",
                "status": "completed", "model": "deepseek-flash",
                "usage": {"input_tokens": 12, "output_tokens": 3, "total_tokens": 15},
                "output": [{
                    "id": f"fc_{total_requests}", "call_id": call, "type": "function_call",
                    "status": "completed", "name": name, "arguments": encoded,
                }],
            })
        return httpx2.Response(200, json={
            "id": "sample", "created": 1, "object": "chat.completion", "model": "example",
            "usage": {"prompt_tokens": 12, "completion_tokens": 3, "total_tokens": 15},
            "choices": [{"index": 0, "finish_reason": "tool_calls", "message": {
                "role": "assistant", "content": None, "tool_calls": [{
                    "id": call, "type": "function", "function": {"name": name, "arguments": encoded},
                }],
            }}],
        })

    async def handle_request(request):
        if '"route_course_question"' in request.content.decode():
            return complete(request)
        if len(requests) + 1 == connection_error_at:
            raise httpx2.ConnectError("fixture connection failed", request=request)
        if stall_after_evidence and len(requests) == 2:
            await asyncio.Future()
        return complete(request)

    class MockClient(AsyncClient):
        def __init__(self, **kwargs):
            super().__init__(transport=httpx2.MockTransport(handle_request), **kwargs)

    monkeypatch.setattr(httpx2, "AsyncClient", MockClient)
    return requests


def test_course_question_reads_and_reuses_local_attachment(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    requests = install_model(monkeypatch, attachment=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    content = "这份报告记录了晚高峰的流量。 teacher@example.test"
    data = b64encode(content.encode()).decode()
    body = {"scope": "course:c1", "question": "总结这份附件",
            "conversation": "4aa5c11b-b2ea-4583-8f38-1779e02316a8"}
    response = client.post("/api/assistant", json={
        **body, "attachments": [{"name": "报告.txt", "data": data}],
    })
    assert response.status_code == 200, response.text
    result = response.json()
    assert result["attachments"] == ["报告.txt"]
    assert result["citations"]["E1"] == {
        "id": "E1", "lesson_id": None, "type": "attachment", "filename": "报告.txt", "page": None,
        "text": "这份报告记录了晚高峰的流量。",
    }
    first, second = (json.dumps(request, ensure_ascii=False) for request in requests)
    assert "晚高峰" not in first and "晚高峰" in second
    assert data not in first + second + response.text
    audit = client.get("/api/assistant/diagnostics").text
    assert "晚高峰" not in audit and "报告.txt" not in audit

    retry = {**body, "reuse_attachments_from": result["id"]}
    second_response = client.post("/api/assistant", json=retry)
    assert second_response.status_code == 200, second_response.text
    assert second_response.json()["attachment_set"] == result["attachment_set"]
    assert client.post("/api/assistant", json={**retry, "conversation": None}).status_code == 400
    app.state.auth.profile = {"owner": "bob"}
    assert client.post("/api/assistant", json={**retry, "scope": "course:c2"}).status_code == 400
    assert len(requests) == 4


def test_unsupported_attachment_is_rejected_before_model_call(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    requests = install_model(monkeypatch)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={
        "scope": "course:c1", "question": "总结这份附件",
        "attachments": [{"name": "报告.exe", "data": "YWJj"}],
    })
    assert response.status_code == 400 and "附件支持" in response.json()["detail"]
    assert not requests


def test_attachment_followup_reopens_same_conversation_file_after_unrelated_turns(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    body = {"scope": "course:c1", "conversation": "4aa5c11b-b2ea-4583-8f38-1779e02316a8"}
    original = "报告记录了晚高峰的流量。"
    install_model(monkeypatch, attachment=True)
    first = client.post("/api/assistant", json={**body, "question": "总结附件", "attachments": [
        {"name": "报告.txt", "data": b64encode(original.encode()).decode()},
    ]}).json()
    for _ in range(4):
        install_model(monkeypatch)
        result = client.post("/api/assistant", json={**body, "question": "交通信号有什么作用？"})
        assert result.status_code == 200 and "attachment_set" not in result.json()

    def read_quote(step, name, request):
        if step == 1:
            assert original not in json.dumps(request, ensure_ascii=False)
            return "read_attachment", {"attachment_id": "A1"}
        return name, {"sections": [{"text": original, "evidence_ids": ["E1"]}], "insufficient": ""}

    install_model(monkeypatch, script=read_quote)
    followup = client.post("/api/assistant", json={**body, "question": "逐字引用刚才附件里的原话。"})
    assert followup.status_code == 200, followup.text
    record = followup.json()
    assert record["attachment_set"] == first["attachment_set"]
    assert record["citations"]["E1"]["text"] == original
    assert "attachments" not in record

    def unrelated(step, name, request):
        assert all(tool["function"]["name"] != "read_attachment" for tool in request["tools"])
        return name, {"sections": [], "insufficient": "当前对话没有附件。"}

    install_model(monkeypatch, script=unrelated)
    fresh = client.post("/api/assistant", json={**body, "conversation": "40a5c11b-b2ea-4583-8f38-1779e02316a8",
                                               "question": "逐字引用刚才附件里的原话。"})
    assert fresh.status_code == 200 and fresh.json()["citations"] == {}


def test_first_turn_reference_reopens_original_source_after_long_conversation(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    original = "交通信号用于组织车流。"
    context = {"scope": "lesson:101", "conversation": "4aa5c11b-b2ea-4583-8f38-1779e02316a8"}
    store = app.state.store
    for index in range(42):
        identifier = f"{index:032x}"
        store.put("alice", "replay_question", identifier, {
            **context, "id": identifier, "question": "交通信号有什么作用？" if index == 0 else f"无关问题{index}",
            "answer": {"sections": [], "insufficient": "现有资料不足。"},
            "citations": {"E1": {"lesson_id": "101", "type": "transcript", "start": 1}} if index == 0 else {},
        })

    def script(step, name, request):
        prompt = json.loads(next(message["content"] for message in request["messages"] if message["role"] == "user"))
        first, *recent = prompt["recent_turns"]
        assert first["earlier_reference"] and first["question"] == "交通信号有什么作用?"
        assert len(recent) == 3
        evidence, = prompt["starting_evidence"]["replay_evidence"]
        return name, {"sections": [{"text": original, "evidence_ids": [evidence["id"]]}], "insufficient": ""}

    install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={**context, "question": "你最开始提到的交通信号原话是什么？"})
    assert response.status_code == 200, response.text
    assert response.json()["citations"]["E1"]["text"] == original


def test_pdf_attachment_preserves_actual_page_numbers(tmp_path):
    document = BytesIO()
    pdf = Canvas(document)
    pdf.showPage()
    pdf.drawString(70, 700, "Sample traffic report")
    pdf.save()
    attachments = extract_attachments([AttachmentUpload(
        name="traffic.pdf", data=b64encode(document.getvalue()).decode(),
    )])
    turn = replay_assistant.ReplayTurn(tmp_path, {}, attachments=attachments)
    source, = turn.read_attachment("A1", "traffic")["replay_evidence"]
    assert source["page"] == 2 and source["text"] == "Sample traffic report"


def test_assistant_tool_calls_citations_history_and_account_scope(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    def observe(request_number):
        run, = replay_assistant.assistant_diagnostics(app.state.store, "alice")
        assert run["status"] == "running"
        assert len(run["requests"]) == request_number
        assert run["model_requests"][-1]["http_status"] is None

    requests = install_model(monkeypatch, observe=observe)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    headers = {"X-BUAA-Local": "1"}
    assert [item["id"] for item in client.get("/api/assistant").json()["scopes"]] == [
        "course:c1", "lesson:101",
    ]
    wrong = client.post("/api/assistant", headers=headers,
                        json={"scope": "lesson:102", "question": "交通信号"})
    assert wrong.status_code == 400 and not requests
    result = client.post("/api/assistant", headers=headers,
                         json={"scope": "lesson:101", "question": "信号是什么？"})
    assert result.status_code == 200, result.text
    answer = result.json()
    assert len(requests) == 3
    assert [step["tool"] for step in answer["steps"]] == ["search", "transcript"]
    assert answer["citations"]["E1"]["start"] == 1
    assert answer["citations"]["E1"]["screenshot_page"] == 6
    assert answer["citations"]["E1"].get("slide") is None
    assert answer["citations"]["E1"]["video"].endswith("example.mp4")
    characters = len("交通信号用于组织车流。")
    assert answer["characters"] == 2 * characters
    assert "teacher@example.test" not in result.text
    audit = app.state.store.get("alice", "replay_request", answer["id"])
    assert audit["requests"][-1] == [{"id": "E1", "characters": characters}]
    assert "交通信号用于组织车流" not in json.dumps(audit, ensure_ascii=False)
    runs = client.get("/api/assistant/diagnostics").json()["runs"]
    assert len(runs) == 1 and runs[0]["id"] == answer["id"]
    assert runs[0]["status"] == "completed" and runs[0]["elapsed_ms"] >= 0
    assert runs[0]["steps"] == answer["steps"]
    assert [row["http_status"] for row in runs[0]["model_requests"]] == [200] * 4
    assert runs[0]["model_requests"][-1]["phase"] == "review"
    assert runs[0]["evidence_reviews"][-1]["status"] == "verified"
    assert runs[0]["model_requests"][-1]["input_tokens"] == 12
    assert runs[0]["model_requests"][-1]["output_tokens"] == 3
    assert "交通信号用于组织车流" not in json.dumps(runs, ensure_ascii=False)
    assert "信号是什么" not in json.dumps(runs, ensure_ascii=False)
    assert client.get("/api/assistant").json()["history"] == [answer]
    app.state.auth.profile = {"owner": "bob"}
    assert client.get("/api/assistant").json()["history"] == []
    assert client.get("/api/assistant/diagnostics").json()["runs"] == []


def test_saved_subtitle_citation_previews_the_matching_ppt(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    install_model(monkeypatch)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号是什么？"})
    assert response.status_code == 200, response.text
    source = response.json()["citations"]["E1"]
    assert source["screenshot_time"] == 0
    assert source["image"] is None and source["ppt_video"] is None

    cdn = "https://resource.msa.buaa.edu.cn"
    app.state.store.put("alice", "materials", "101", {"slides": [
        {"start": 0.6, "url": f"{cdn}/correct.png"},
        {"start": 1.2, "url": f"{cdn}/different.png"},
    ], "videos": [
        {"type": "教师", "url": f"{cdn}/example.mp4"},
        {"type": "PPT", "url": f"{cdn}/slides.mp4"},
    ]})
    history, = client.get("/api/assistant").json()["history"]
    preview = history["citations"]["E1"]
    assert preview["image"] == f"{cdn}/correct.png"
    assert preview["ppt_video"] == f"{cdn}/slides.mp4"
    assert preview["video"] == f"{cdn}/example.mp4"


def test_followup_gets_recent_context_without_carrying_old_citation_ids(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    scope = {"scope": "course:c1", "conversation": "749dbc14-fd36-4709-9d03-00bc2f30041a"}
    install_model(monkeypatch)
    first = client.post("/api/assistant", json={**scope, "question": "能讲讲交通信号吗？"}).json()

    def latest_prompt(requests):
        user, = [message for message in requests[0]["messages"] if message["role"] == "user"]
        return json.loads(user["content"])

    requests = install_model(monkeypatch)
    second = client.post("/api/assistant", json={**scope, "question": "刚才那段的原话呢？"})
    assert second.status_code == 200
    entry, = latest_prompt(requests)["recent_turns"]
    assert entry["question"] == first["question"]
    assert "交通信号" in entry["answer_summary"]
    assert entry["references"] == [{"lesson_id": "101", "start": 1, "screenshot_page": 6}]
    assert second.json()["citations"]["E1"]["start"] == 1

    requests = install_model(monkeypatch)
    retried = client.post("/api/assistant", json={**scope, "question": first["question"], "retry_of": first["id"]})
    assert retried.status_code == 200 and "recent_turns" not in latest_prompt(requests)
    requests = install_model(monkeypatch)
    fresh = client.post("/api/assistant", json={**scope, "question": "刚才那段的原话呢？",
                        "conversation": "e222ccac-a029-4ee8-b5a5-3a7741ff4c50"})
    assert fresh.status_code == 200 and "recent_turns" not in latest_prompt(requests)


@pytest.mark.parametrize("responses", [False, True])
def test_followup_from_course_view_reloads_updated_quote_on_lesson_view(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    database = tmp_path / "replay-index.sqlite3"
    old = "课堂字幕的初版用语。"
    corrected = "课堂字幕的核对后用语。"

    def reindex(text):
        import_lesson(database, "101", [
            {"id": "s1", "start": 50, "end": 54, "text": "较早且无关的字幕。"},
            {"id": "s2", "start": 80, "end": 85, "text": text},
        ], 150)

    def respond(name, source_id, text):
        return name, {"sections": [{"text": text, "evidence_ids": [source_id],
                                    "quotes": [{"evidence_id": source_id, "text": text}]}],
                      "insufficient": ""}

    def first_script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 79, "end": 87}
        return respond(name, "E1", old)

    reindex(old)
    install_model(monkeypatch, script=first_script, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    session = {"conversation": "749dbc14-fd36-4709-9d03-00bc2f30041a"}
    first = client.post("/api/assistant", json={
        **session, "scope": "course:c1", "question": "第七周对这个说法是怎么解释的？",
    })
    assert first.status_code == 200 and first.json()["focus_lesson"] == "101"

    reindex(corrected)

    def follow_script(step, name, request):
        messages = request.get("input", request.get("messages"))
        prompt, = [json.loads(item["content"]) for item in messages if item.get("role") == "user"]
        seed = prompt["starting_evidence"]
        assert seed["recent_reference"] and prompt["replay_window"]["target"] == 80
        assert old not in json.dumps(prompt, ensure_ascii=False)
        source, = seed["replay_evidence"]
        assert source["text"] == corrected and source["lesson_id"] == "101"
        return respond(name, source["id"], corrected)

    requests = install_model(monkeypatch, script=follow_script, responses=responses)
    follow = client.post("/api/assistant", json={
        **session, "scope": "lesson:101", "question": "刚才那段的原话呢？",
    })
    assert follow.status_code == 200, follow.text
    record = follow.json()
    assert len(requests) == 1 and record["citations"]["E1"]["text"] == corrected
    audit = app.state.store.get("alice", "replay_request", record["id"])
    assert audit["follows_replay_reference"] and audit["characters"] == 2 * len(corrected)


def test_lesson_history_excludes_cross_lesson_and_attachment_course_answers(tmp_path):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    scope = next(row for row in replay_assistant.assistant_scopes(
        app.state.store, "alice", tmp_path / "replay-index.sqlite3",
    ) if row["id"] == "lesson:101")
    session = "749dbc14-fd36-4709-9d03-00bc2f30041a"
    for index, (requirements, attachments) in enumerate([(["101", "103"], []), ([], ["课件.txt"])], 1):
        record = {"scope": "course:c1", "focus_lesson": "101", "question": "用课程材料回答。",
                  "conversation": session, "required_lessons": requirements, "attachments": attachments,
                  "citations": {"E1": {"lesson_id": "101", "start": 1}},
                  "answer": {"sections": [{"text": "需要按原范围核对的回答。"}], "insufficient": ""}}
        app.state.store.put("alice", "replay_question", str(index), record)
    body = replay_assistant.Question(scope="lesson:101", question="刚才那段呢？", conversation=session)
    assert replay_assistant.conversation_context(app.state.store, "alice", scope, body) == []


def test_bare_quote_after_cross_lesson_answer_asks_then_reads_chosen_lesson(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    body = {"scope": "course:c1", "conversation": "749dbc14-fd36-4709-9d03-00bc2f30041a"}
    # The selected lecture is beyond the eight references sent with recent history.
    citations = {f"E{i}": {"lesson_id": "101", "start": i} for i in range(1, 9)}
    citations["E9"] = {"lesson_id": "103", "start": 2}
    app.state.store.put("alice", "replay_question", "cross", {
        **body, "question": "第七周和第八周有什么区别？", "citations": citations,
        "required_lessons": [{"id": "101"}, {"id": "103"}],
        "answer": {"sections": [{"text": "第七周讨论信号，第八周讨论路口规划。"}], "insufficient": ""},
    })
    question = "刚才那段的原话呢?"
    quote = "路口规划要求预留行人过街的空间。"

    def reply(_step, name, _request):
        return name, {"sections": [{
            "text": quote, "evidence_ids": ["E1"],
            "quotes": [{"evidence_id": "E1", "text": quote}],
        }], "insufficient": ""}

    requests = install_model(monkeypatch, script=reply)
    result = client.post("/api/assistant", json={**body, "question": question})
    assert result.status_code == 200, result.text
    clarification = result.json()
    assert clarification["needs_lesson"] and not requests
    message = clarification["answer"]["insufficient"]
    assert "第7周" in message and "第8周" in message and "第9周" not in message

    result = client.post("/api/assistant", json={**body, "question": "第八周。"})
    prompt = json.loads(requests[0]["messages"][-1]["content"])
    assert prompt["question"] == question
    assert [row["id"] for row in prompt["scope"]] == ["103"]
    assert prompt["starting_evidence"]["recent_reference"]
    assert all("references_by_lesson" not in entry for entry in prompt["recent_turns"])
    assert result.status_code == 200, result.text
    resolved = result.json()
    assert resolved["resolved_question"] == question and resolved["focus_lesson"] == "103"
    source, = resolved["citations"].values()
    assert source["lesson_id"] == "103" and source["start"] == 2 and source["text"] == quote
    assert len(requests) == 1


def test_course_tool_pages_its_directory_and_matches_across_lessons(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    lessons = [{"id": str(i), "title": f"第{i}讲", "date": f"2026-11-{i:02d}", "duration": 10}
               for i in range(1, 12)]
    for row in lessons:
        import_lesson(database, row["id"], [{"id": "s", "start": 1, "end": 4, "text": "交通信号"}], 10)
    turn = replay_assistant.ReplayTurn(database, {"lessons": lessons})
    target = {"id": "11", "title": "第11讲", "date": "2026-11-11", "duration_seconds": 10}
    assert turn.list_lessons(query="2026-11-11")["lessons"] == [target]
    assert turn.list_lessons()["next_offset"] == 10
    assert turn.list_lessons(offset=10)["lessons"] == [target]
    page = turn.search_lesson("交通信号")
    last = turn.search_lesson("交通信号", offset=page["next_offset"])
    assert page["searched_lessons"] == page["matched_lessons"] == 11
    assert len(page["matches"]) == 8 and len(last["matches"]) == 3
    assert {hit["lesson_id"] for hit in page["matches"] + last["matches"]} == {row["id"] for row in lessons}
    assert last["next_offset"] is None and "error" in turn.search_lesson("交通信号", lesson_id="99")


@pytest.mark.parametrize("question", ["按时间顺序概括整门课。", "这节课主要讲了什么？"])
def test_course_overview_pages_chronologically_and_reports_missing_lessons(tmp_path, monkeypatch, question):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    for index, title in enumerate(("控制例题", "车道讨论", "复习示例"), 1):
        lesson_id = str(104 + index)
        app.state.store.put("alice", "lesson", lesson_id, {
            "id": lesson_id, "title": title, "date": f"2026-11-{3 + index:02d}", "course_id": "c1",
        })
        import_lesson(database, lesson_id, [{"id": "cue", "start": 2, "end": 6, "text": f"讲解{title}。"}], 15)

    request_id = "418d49fa18b24a32b5c5594f26ff2661"
    path = f"/api/assistant/progress/{request_id}"

    def script(step, name, request):
        messages = request["messages"]
        active = client.get(path).json()
        assert active["status"] == "running"
        assert active["phase"] == ("review" if name == "review_evidence" else "answer")
        assert active["target"] == {"label": "交通工程", "mode": "course", "indexed": 5, "missing": 1}
        if name == "review_evidence":
            assert step == 3
            review = json.loads(messages[-1]["content"])
            assert len(review["sections"]) == 5
            return name, {}
        user, = [json.loads(item["content"]) for item in messages if item["role"] == "user"]
        first = user["starting_evidence"]
        assert [row["id"] for row in first["lessons"]] == ["101", "103", "105", "106"]
        assert first["next_offset"] == 4 and first["total"] == 5 and first["unindexed_lessons"] == 1
        if step == 1:
            return "get_course_outline", {"offset": 4}
        second, = [json.loads(item["content"]) for item in messages if item["role"] == "tool"]
        assert [row["id"] for row in second["lessons"]] == ["107"] and second["next_offset"] is None
        first_sources = [*first["replay_evidence"], *replay_context.unpack_evidence(first.get("packed_evidence", []))]
        return name, {"sections": [
            {"text": row["text"], "evidence_ids": [row["id"]]}
            for row in [*first_sources, *second["replay_evidence"]]
        ], "insufficient": ""}

    requests = install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    body = {"scope": "course:c1", "question": question, "request_id": request_id}
    response = client.post("/api/assistant", json=body)
    assert response.status_code == 200, response.text
    answer = response.json()
    assert answer["course_overview"] and answer["course_route"] == "course_topics" and not answer.get("needs_lesson")
    assert [row["lesson_id"] for row in answer["citations"].values()] == ["101", "103", "105", "106", "107"]
    assert "共有 6 个课次，目前可读取5 讲" in answer["coverage_notice"] and len(requests) == 3
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["status"] == "partial"
    assert [step["tool"] for step in run["steps"]] == ["course_outline", "course_outline"]
    progress = client.get(path).json()
    assert answer["progress"] == progress
    assert progress["review_requests"] == 1 and progress["model_requests"] == 4
    assert [step["offset"] for step in progress["steps"]] == [0, 4]
    assert client.post("/api/assistant", json=body).status_code == 400 and len(requests) == 3
    app.state.auth.profile = {"owner": "bob", "name": "另一个账号"}
    assert client.get(path).json() == {}


@pytest.mark.parametrize("add_second_lesson", [False, True])
def test_model_routed_lesson_by_lesson_overview_checks_coverage(tmp_path, monkeypatch, add_second_lesson):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)

    def script(step, name, request):
        if name == "review_evidence":
            prompt = json.loads(request["messages"][-1]["content"])
            assert prompt["outline"] is True
            expected = 2 if step == 4 and add_second_lesson else 1
            assert len(prompt["sections"]) == expected
            return name, {}
        prompt, = [json.loads(item["content"]) for item in request["messages"] if item["role"] == "user"]
        first, second = prompt["starting_evidence"]["replay_evidence"]
        assert (first["lesson_id"], second["lesson_id"]) == ("101", "103")
        if step == 3:
            assert "第8周 路口规划" in json.dumps(request, ensure_ascii=False)
        source = second if step == 3 and add_second_lesson else first
        return name, {"sections": [{"text": source["text"], "evidence_ids": [source["id"]]}], "insufficient": ""}

    question = "能按上课顺序一堂一堂介绍吗？"

    def route(context):
        assert context["question"] == replay_assistant.clean_text(question)
        assert context["scope"] == {"course": "交通工程", "lesson_count": 3}
        return "course_lessons"

    requests = install_model(monkeypatch, script=script, script_reviews=True, route=route)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "course:c1", "question": question})
    assert response.status_code == 200, response.text
    record = response.json()
    assert record["course_route"] == "course_lessons"
    expected = {"101", "103"} if add_second_lesson else {"101"}
    assert {row["lesson_id"] for row in record["citations"].values()} == expected
    assert ("已有资料，本次提纲中仍缺少可核对的概括" in record["answer"]["insufficient"]) is not add_second_lesson
    assert "没有读到可用资料" not in record["answer"]["insufficient"]
    assert len(requests) == 4
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["evidence_reviews"][0]["missing_lessons"] == ["103"]
    assert run["evidence_reviews"][1]["missing_lessons"] == ([] if add_second_lesson else ["103"])


@pytest.mark.parametrize("review_offline", [False, True])
def test_general_course_overview_returns_themes_without_requiring_each_lesson(tmp_path, monkeypatch, review_offline):
    app = seeded_app(tmp_path)
    store = app.state.store
    database = tmp_path / "replay-index.sqlite3"
    for index in range(1, 16):
        lesson_id = str(200 + index)
        store.put("alice", "lesson", lesson_id, {
            "id": lesson_id, "title": f"第{index}讲", "date": f"2026-11-{index:02d}",
            "course_id": "c1", "has_recording": True,
        })
        if index < 15:
            import_lesson(database, lesson_id, [
                {"id": "cue", "start": 1, "end": 4, "text": "课堂用信号控制组织交叉口车流。"},
            ], 15)

    def script(step, name, request):
        assert "request_course_materials" not in [tool["function"]["name"] for tool in request["tools"]]
        if step < 4:
            return "get_course_outline", {"offset": step * 4}
        assert step == 4
        return name, {"sections": [{
            "text": "这门课讲如何用信号控制组织交叉口车流。", "evidence_ids": ["E1"],
        }], "insufficient": ""}

    requests = install_model(monkeypatch, script=script, review_http_error=review_offline, route="course_topics")
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "course:c1", "question": "讲一下这门课的主要内容，不用逐讲列。"})
    assert result.status_code == 200, result.text
    record = result.json()
    assert len(requests) == 4
    assert not record.get("material_request") and record["course_route"] == "course_topics"
    assert [step["parameters"]["offset"] for step in record["steps"]] == [0, 4, 8, 12]
    assert "共有 16 个课次" in record["coverage_notice"]
    if review_offline:
        assert not record["answer"]["sections"] and not record["citations"]
        assert "未能完成出处核对" in record["answer"]["insufficient"]
    else:
        assert record["answer"]["sections"][0]["text"] == "这门课讲如何用信号控制组织交叉口车流。"
        assert not record["answer"]["insufficient"]


def test_invalid_course_route_uses_normal_question_tools(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)

    def route(context):
        assert context["current_lesson"] is None
        return "invalid_route"

    requests = install_model(monkeypatch, route=route)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "course:c1", "question": "交通信号有什么作用？"})
    assert result.status_code == 200, result.text
    assert requests and result.json()["answer"]["sections"]
    assert not result.json().get("course_overview")


@pytest.mark.parametrize("responses", [False, True])
def test_practice_questions_require_reviewed_answers_and_citable_scope(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    item = {"question": "交通信号的作用是什么？", "answer": "组织车流。", "evidence_ids": ["E1"]}
    bad = {"question": "绿灯固定持续多少秒？", "answer": "固定持续 30 秒。", "evidence_ids": ["E1"]}

    def script(step, name, request):
        messages = request.get("input", request.get("messages"))
        prompt, = [json.loads(message["content"]) for message in messages if message.get("role") == "user"]
        if step == 1:
            assert name == "practice_answer" and [row["id"] for row in prompt["scope"]] == ["101"]
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2:
            return name, {"sections": [item, bad], "insufficient": ""}
        if step in (3, 5):
            assert name == "review_evidence" and prompt["practice"]
            assert "参考答案：组织车流。" in prompt["sections"][0]["text"]
            if step == 3:
                return name, {"unverified_sections": [{"section": 2, "reason": "课堂出处没有给出固定秒数"}]}
            return name, {"remaining_gap": "目前的字幕只支持一道题。"}
        assert step == 4 and name == "practice_answer"
        return name, {"sections": [], "insufficient": "目前的字幕只支持一道题。"}

    requests = install_model(monkeypatch, script=script, script_reviews=True, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "course:c1", "question": "请按第七周给我出两道题。"})
    assert response.status_code == 200, response.text
    record = response.json()
    assert [section["text"] for section in record["answer"]["sections"]] == [
        "交通信号的作用是什么？\n参考答案：组织车流。",
    ]
    assert record["answer"]["insufficient"] == "目前的字幕只支持一道题。"
    assert record["progress"]["status"] == "partial"
    assert record["citations"]["E1"]["lesson_id"] == "101"
    assert "固定持续 30 秒" not in response.text and len(requests) == 5


def test_practice_answers_stay_local_until_requested_in_same_conversation(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    conversation = "749dbc14-fd36-4709-9d03-00bc2f30041a"
    body = {"scope": "lesson:101", "conversation": conversation}
    secret_answer = "组织车流。"
    item = {"question": "交通信号的作用是什么？", "answer": secret_answer, "evidence_ids": ["E1"]}

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2:
            return name, {"sections": [item], "insufficient": ""}
        assert step == 3 and name == "review_evidence"
        prompt = json.loads(request["messages"][-1]["content"])
        assert prompt["hide_practice_answers"] is True and secret_answer in prompt["sections"][0]["text"]
        return name, {}

    requests = install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={**body, "question": "给我出一道练习题，先不要给答案。"})
    assert result.status_code == 200, result.text
    hidden = result.json()
    assert hidden["practice_answers_hidden"] and hidden["citations"] == {}
    assert hidden["answer"]["sections"] == [{"text": item["question"], "evidence_ids": [], "quotes": []}]
    assert secret_answer not in result.text and secret_answer not in client.get("/api/assistant").text
    assert len(requests) == 3

    shown = client.post("/api/assistant", json={**body, "question": "现在显示参考答案。"})
    assert shown.status_code == 200, shown.text
    assert secret_answer in shown.json()["answer"]["sections"][0]["text"]
    assert shown.json()["citations"]["E1"]["lesson_id"] == "101" and len(requests) == 3

    def new_conversation(step, name, request):
        assert step == 1 and secret_answer not in json.dumps(request, ensure_ascii=False)
        return name, {"sections": [], "insufficient": "当前对话没有小测。"}

    fresh = install_model(monkeypatch, script=new_conversation)
    other = client.post("/api/assistant", json={
        **body, "conversation": "e222ccac-a029-4ee8-b5a5-3a7741ff4c50", "question": "现在显示参考答案。",
    })
    assert other.status_code == 200 and secret_answer not in other.text and len(fresh) == 1


def test_agent_can_cite_ppt_ocr_without_teacher_pdf(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    with closing(writable_index(database)) as db, db:
        db.execute("UPDATE captures SET ocr='交通信号用于组织车流。' WHERE lesson='101'")
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    requests = install_model(monkeypatch, ppt=True, quote="交通信号用于组织车流。")
    response = client.post("/api/assistant", json={"scope": "lesson:101",
                           "question": "这节课主要讲了什么？对照 PPT 核对交通信号"})
    assert response.status_code == 200, response.text
    assert len(requests) == 2
    assert response.json()["progress"]["review_requests"] == 1
    source = response.json()["citations"]["E1"]
    assert source["type"] == "ppt_ocr" and source["screenshot_page"] == 6 and source["start"] == 0
    assert source["text"] == "交通信号用于组织车流。"


def test_responses_protocol_replays_function_results(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    requests = install_model(monkeypatch, responses=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    result = client.post("/api/assistant", headers={"X-BUAA-Local": "1"},
                         json={"scope": "lesson:101", "question": "交通信号"})
    assert result.status_code == 200, result.text
    assert len(requests) == 3 and len(result.json()["citations"]) == 1
    assert all(item["parallel_tool_calls"] is False for item in requests)
    assert any(item.get("type") == "function_call_output" for item in requests[-1]["input"])
    diagnostics = client.get("/api/assistant/diagnostics")
    assert diagnostics.json()["runs"][0]["model_requests"][-1]["input_tokens"] == 12
    assert "fixture-key" not in diagnostics.text


def test_slide_reader_separates_ocr_and_uses_only_matched_capture(tmp_path):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    store = app.state.store
    scope = replay_assistant.assistant_scopes(store, "alice", database)[1]
    turn = replay_assistant.ReplayTurn(database, scope)
    with closing(writable_index(database)) as db, db:
        db.execute("INSERT INTO courseware_pages VALUES (?, ?, ?, ?, ?, ?, ?)",
                   ("101", 1, 3, 3, "信号相位", 1, "相位图标注"))
        db.execute("INSERT INTO captures VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                   ("101", 1, "[0]", "", 1, 3, 0.5, "needs_review", 0))
        db.execute("UPDATE subtitle_windows SET capture=1 WHERE lesson='101'")
    entries = turn.get_slide("101", 1, 3)["replay_evidence"]
    assert [source["type"] for source in entries] == ["courseware", "diagram_ocr"]
    assert all(source["start"] is None for source in entries)
    with closing(writable_index(database)) as db, db:
        db.execute("UPDATE captures SET status='matched' WHERE lesson='101'")
    assert turn.get_slide("101", 1, 3)["replay_evidence"][0]["start"] == 0
    assert turn.get_slide("102", 1, 3) == {"error": "课次超出当前范围"}


def test_assistant_records_failures_and_rejects_invalid_citations(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    requests = install_model(monkeypatch, invalid=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    headers = {"X-BUAA-Local": "1"}
    question = {"scope": "lesson:101", "question": "交通信号"}
    rejected = client.post("/api/assistant", headers=headers, json=question)
    assert rejected.status_code == 400 and len(requests) == 4
    failure, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert failure["status"] == "failed" and failure["error_type"]
    assert len(failure["model_requests"]) == 4
    assert "E99" not in json.dumps(failure, ensure_ascii=False)
    assert client.get("/api/assistant").json()["history"] == []


def test_search_narrows_long_hits_to_the_subtitle_match(tmp_path):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": "s0", "start": 1, "end": 4, "text": "开场准备。"},
        {"id": "s1", "start": 140, "end": 143, "text": "信号配时用于安排放行。"},
    ], 240)
    scope = replay_assistant.assistant_scopes(app.state.store, "alice", database)[1]
    turn = replay_assistant.ReplayTurn(database, scope)
    hit, = turn.search_lesson("信号配时")["matches"]
    assert (hit["start"], hit["end"]) == (0, 180)
    assert hit["transcript_window"] == {"start": 128, "end": 173}
    evidence, = turn.get_transcript("101", **hit["transcript_window"])["replay_evidence"]
    assert (evidence["start"], evidence["end"]) == (140, 143)


def test_assistant_checks_verbatim_quotes(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    headers = {"X-BUAA-Local": "1"}
    question = {"scope": "lesson:101", "question": "字幕原话是什么？"}

    requests = install_model(monkeypatch, quote="交通信号用于增加车流。")
    rejected = client.post("/api/assistant", headers=headers, json=question)
    assert rejected.status_code == 400 and len(requests) == 4

    install_model(monkeypatch, quote="交通信号用于组织车流。")
    accepted = client.post("/api/assistant", headers=headers, json=question)
    assert accepted.status_code == 200
    assert accepted.json()["answer"]["sections"][0]["quotes"] == [
        {"evidence_id": "E1", "text": "交通信号用于组织车流。"},
    ]

    install_model(monkeypatch, quote="交通信号用于组织车流。", answer_text="老师的原话如下。")
    quoted = client.post("/api/assistant", headers=headers, json=question)
    assert quoted.status_code == 200
    assert quoted.json()["answer"]["sections"][0]["text"] == "老师的原话如下。\n“交通信号用于组织车流。”"


@pytest.mark.parametrize("mode", ["exact", "retry", "missing", "summary"])
def test_asked_for_verbatim_requires_an_actual_quote(tmp_path, monkeypatch, mode):
    app = seeded_app(tmp_path)
    original = "交通信号用于组织车流。"
    paraphrase = "交通信号的功能是安排车辆通行。"
    question = "逐字引用老师解释交通信号作用的原话。"
    if mode == "summary":
        question = "老师那句原话是什么意思？"

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        section = {"text": original if mode == "exact" else paraphrase, "evidence_ids": ["E1"]}
        if step == 3:
            assert "用户明确要原话" in json.dumps(request, ensure_ascii=False)
            if mode == "retry":
                section["quotes"] = [{"evidence_id": "E1", "text": original}]
        return name, {"sections": [section], "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": question})
    assert result.status_code == 200, result.text
    answer = result.json()["answer"]
    section, = answer["sections"]
    assert len(requests) == (3 if mode in {"retry", "missing"} else 2)
    if mode in {"exact", "retry"}:
        assert section["quotes"] == [{"evidence_id": "E1", "text": original}] and original in section["text"]
    elif mode == "missing":
        assert "未能确认问题所要求的引句" in answer["insufficient"]
        assert section["text"] == original and not section["quotes"]
    else:
        assert section["text"] == paraphrase and not section["quotes"] and not answer["insufficient"]


@pytest.mark.parametrize("mode", ["matching", "conversion", "unsupported"])
def test_single_section_with_unmatched_measurement_gets_reviewed(tmp_path, monkeypatch, mode):
    app = seeded_app(tmp_path)
    source = {
        "matching": "本例绿灯持续30.0秒钟。",
        "conversion": "本例绿灯持续半分钟。",
        "unsupported": "考试安排另行通知，平时作业占8%。",
    }[mode]
    proposed = "本例绿灯持续 30 秒。" if mode != "unsupported" else "期末考核占80%。"
    question = "这个例子的绿灯持续多久？" if mode != "unsupported" else "期末考核占多少？"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "cue", "start": 1, "end": 4, "text": source},
    ], 15)

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2:
            return name, {"sections": [{"text": proposed, "evidence_ids": ["E1"]}], "insufficient": ""}
        if step == 3:
            assert name == "review_evidence"
            payload = json.loads(request["messages"][-1]["content"])
            if mode == "matching":
                assert "numbers_to_check" not in payload
            else:
                assert payload["numbers_to_check"] == {"1": ["30秒" if mode == "conversion" else "80%"]}
            if mode == "unsupported":
                return name, {"unverified_sections": [{"section": 1, "reason": "原文只提到平时作业的比例"}]}
            return name, {}
        if step == 4:
            return name, {"sections": [], "insufficient": "课堂资料未说明期末考核比例。"}
        assert step == 5 and mode == "unsupported" and name == "review_evidence"
        return name, {"notice_safe": True, "remaining_gap": "课堂资料未说明期末考核比例。"}

    requests = install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": question})
    assert response.status_code == 200, response.text
    answer = response.json()["answer"]
    if mode == "unsupported":
        assert not answer["sections"] and "80%" not in response.text and len(requests) == 5
    else:
        assert answer["sections"][0]["text"] == proposed
        assert len(requests) == 3


@pytest.mark.parametrize("in_notice", [False, True])
def test_short_answer_cannot_publish_an_unverified_claim(tmp_path, monkeypatch, in_notice):
    app = seeded_app(tmp_path)
    false_claim = "交通信号只用来管理行人通行。"

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2 and not in_notice:
            return name, {"sections": [{"text": false_claim, "evidence_ids": ["E1"]}], "insufficient": ""}
        if name != "review_evidence":
            return name, {"sections": [], "insufficient": false_claim}
        draft = json.loads(request["messages"][-1]["content"])
        if draft["sections"]:
            return name, {"unverified_sections": [{"section": 1, "reason": "字幕说的是车流"}]}
        assert draft["insufficient"] == false_claim
        return name, {"notice_safe": False, **({"remaining_gap": None} if step == 5 else {})}

    install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号有什么作用？"})
    assert result.status_code == 200, result.text
    assert false_claim not in result.text
    assert result.json()["progress"]["status"] == "partial"
    assert result.json()["progress"]["review_requests"] == (1 if in_notice else 2)


def test_verification_does_not_require_unspecified_additional_cases(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    source = "转向灯打开时，这套车道偏离预警暂时停用。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "cue", "start": 1, "end": 4, "text": source},
    ], 15)

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2:
            return name, {"sections": [{"text": source, "evidence_ids": ["E1"]}], "insufficient": ""}
        assert step == 3 and name == "review_evidence"
        return name, {"missing": ["除打转向灯外，是否还有其他暂时停用条件"]}

    install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "这套提醒什么时候会暂时停掉？"})
    assert response.status_code == 200, response.text
    assert response.json()["progress"]["status"] == "completed"
    assert response.json()["answer"]["insufficient"] == ""


def test_verification_respects_the_users_explicitly_narrow_question(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    source = "开环评测只回放其他车辆原来的轨迹。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "cue", "start": 1, "end": 4, "text": source},
    ], 15)

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2:
            return name, {"sections": [{"text": source, "evidence_ids": ["E1"]}], "insufficient": ""}
        assert step == 3 and name == "review_evidence"
        return name, {"missing": ["回放轨迹如何生成", "旁车是否完全不受自车影响"]}

    install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "只说开环评测怎么处理旁边的车。"})
    assert response.status_code == 200, response.text
    assert response.json()["progress"]["status"] == "completed"
    assert response.json()["answer"]["insufficient"] == ""


def test_verification_keeps_a_complete_answer_and_removes_an_unneeded_claim(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    correct = "交通信号用于组织车流。"
    extra = "交通信号只用来管理行人通行。"

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2:
            return name, {"sections": [{"text": text, "evidence_ids": ["E1"]} for text in (correct, extra)],
                          "insufficient": ""}
        assert step == 3 and name == "review_evidence"
        return name, {"answer_complete": True, "unverified_sections": [{"section": 2, "reason": "字幕未提到行人"}]}

    install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号有什么作用？"})
    assert response.status_code == 200, response.text
    assert response.json()["progress"]["status"] == "completed"
    assert [section["text"] for section in response.json()["answer"]["sections"]] == [correct]


def test_verified_abstention_finishes_without_inventing_a_repair(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    notice = "现有资料没有给出期末考核比例。"

    def script(step, name, request):
        if step == 1:
            return "search_lesson", {"query": "期末考核"}
        if step == 2:
            return name, {"sections": [], "insufficient": notice}
        assert step == 3 and name == "review_evidence"
        return name, {"notice_safe": True, "missing": ["期末考核比例"]}

    install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "期末考核占比多少？"})
    assert response.status_code == 200, response.text
    assert response.json()["progress"]["status"] == "completed"
    assert response.json()["answer"] == {"sections": [], "insufficient": notice}


@pytest.mark.parametrize("repair", [True, False])
def test_requested_paraphrase_omits_the_source_code_even_if_the_model_repeats_it(tmp_path, monkeypatch, repair):
    app = seeded_app(tmp_path)
    source = "测试板给出的口令是 CODE-783，只用于演示。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "cue", "start": 1, "end": 4, "text": source},
    ], 15)

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 3:
            assert "改用自己的话解释" in json.dumps(request, ensure_ascii=False)
        text = "这是测试板的演示内容。" if repair and step == 3 else "板上的演示口令是 CODE-783。"
        return name, {"sections": [{"text": text, "evidence_ids": ["E1"], "quotes": [
            {"text": source, "evidence_id": "E1"},
        ]}], "insufficient": ""}

    install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "板上是什么材料？不要复述口令。"})
    assert response.status_code == 200, response.text
    answer = response.json()["answer"]
    assert "CODE-783" not in json.dumps(answer, ensure_ascii=False)
    assert bool(answer["sections"]) is repair
    if repair:
        assert answer["sections"][0]["quotes"] == []


def test_assistant_counts_resent_history_without_duplicating_tool_evidence(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    requests = install_model(monkeypatch, repeat=True)
    characters = len("交通信号用于组织车流。")
    monkeypatch.setenv("BUAA_REPLAY_CHAR_LIMIT", str(characters * 2))
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    result = client.post("/api/assistant", headers={"X-BUAA-Local": "1"},
                         json={"scope": "lesson:101", "question": "信号是什么？"})
    assert result.status_code == 200 and len(requests) == 4
    audit, = app.state.store.list("alice", "replay_request")
    assert audit["characters"] == characters * 3
    assert audit["requests"] == [
        [], [], [{"id": "E1", "characters": characters}],
        [{"id": "E1", "characters": characters}],
        [{"id": "E1", "characters": characters}],
    ]
    assert audit["status"] == "completed"
    assert not audit.get("stop_reason")
    assert len(requests[-1]["tools"]) > 1
    assert "刚才的检索重复了" in json.dumps(requests[-1], ensure_ascii=False)
    tool_results = [json.loads(message["content"]) for message in requests[-1]["messages"]
                    if message["role"] == "tool"]
    assert tool_results[-1]["previously_read"] == ["E1"]
    assert tool_results[-1]["replay_evidence"] == []


@pytest.mark.parametrize("responses", [False, True])
@pytest.mark.parametrize("restore", ["explicit", "on_citation"])
def test_assistant_compacts_history_and_recovers_original_citations(tmp_path, monkeypatch, responses, restore):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    database = tmp_path / "replay-index.sqlite3"
    first = "交通信号用于组织车流。"
    second = "第二段解释行人过街需要绿灯。"
    import_lesson(database, "101", [
        {"id": "s1", "start": 2, "end": 5, "text": first},
        {"id": "s2", "start": 42, "end": 45, "text": second},
    ], 60)
    monkeypatch.setattr(replay_context, "RECENT_EVIDENCE_CHARS", 1)

    def script(step, name, request):
        if step == 1:
            assert first in json.dumps(request, ensure_ascii=False)
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 6}
        if step == 2:
            return "get_transcript", {"lesson_id": "101", "start": 40, "end": 46}
        encoded = json.dumps(request, ensure_ascii=False)
        if step == 3:
            assert first not in encoded and second in encoded
            assert "archived_evidence" in encoded and "E1" in encoded
            if restore == "explicit":
                return "read_evidence", {"evidence_ids": ["E1"]}
        else:
            assert step == 4 and first in encoded
        return name, {"sections": [{
            "text": "课堂提到交通信号组织车流。", "evidence_ids": ["E1"],
            "quotes": [{"evidence_id": "E1", "text": first}],
        }], "insufficient": ""}

    requests = install_model(monkeypatch, script=script, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号的原话是什么？"})
    assert result.status_code == 200, result.text
    record = result.json()
    assert len(requests) == 4 and record["citations"]["E1"]["text"] == first
    audit = app.state.store.get("alice", "replay_request", record["id"])
    assert audit["model_requests"][2]["archived_evidence"] == 1
    assert [row["id"] for row in audit["requests"][2]] == ["E2"]
    assert sum(row["id"] == "E1" for row in audit["requests"][3]) == 1
    assert first not in json.dumps(audit, ensure_ascii=False)


def test_read_evidence_requires_this_turn_to_have_sent_source(tmp_path):
    turn = replay_assistant.ReplayTurn(tmp_path, {})
    source = turn.add_evidence("101", "transcript", "课堂字幕")
    assert "error" in turn.read_evidence([source["id"]])
    turn.sent.add(source["id"])
    turn.visible = set()
    assert turn.read_evidence([source["id"], source["id"]])["replay_evidence"] == [source]
    assert turn.retained == {source["id"]}


@pytest.mark.parametrize("responses, recover_early", [(False, False), (True, False), (False, True)])
def test_recovered_evidence_stays_available_after_more_searches(tmp_path, monkeypatch, responses, recover_early):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    sources = {2: "交通信号用于组织车流。", 42: "这里说明行人过街信号。", 62: "最后举了混合交通的例子。"}
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": str(time), "start": time, "end": time + 2, "text": text} for time, text in sources.items()
    ], 80)
    monkeypatch.setattr(replay_context, "RECENT_EVIDENCE_CHARS", 1)

    def transcript(start):
        return "get_transcript", {"lesson_id": "101", "start": start, "end": start + 5}

    def restore():
        return "read_evidence", {"evidence_ids": ["E1"]}

    def script(step, name, request):
        if step == 1:
            return transcript(0)
        if step == 2:
            return restore() if recover_early else transcript(40)
        if step == 3:
            return transcript(40) if recover_early else restore()
        if step == 4:
            return transcript(60)
        assert step == 5
        encoded = json.dumps(request, ensure_ascii=False)
        assert sources[2] in encoded and sources[42] not in encoded and sources[62] in encoded
        return name, {"sections": [{"text": sources[2], "evidence_ids": ["E1"],
                                    "quotes": [{"evidence_id": "E1", "text": sources[2]}]}], "insufficient": ""}

    requests = install_model(monkeypatch, script=script, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号的原话是什么？"})
    assert result.status_code == 200, result.text
    record = result.json()
    assert len(requests) == 5 and record["citations"]["E1"]["text"] == sources[2]
    audit = app.state.store.get("alice", "replay_request", record["id"])
    assert {entry["id"] for entry in audit["requests"][-2]} == {"E1", "E3"}
    assert {entry["id"] for entry in audit["requests"][-1]} == {"E1"}
    assert audit["model_requests"][-2]["archived_evidence"] == 1


def test_packed_evidence_preserves_cue_order_across_optional_fields():
    sources = [
        {"id": "E1", "text": "第一句"},
        {"id": "E2", "text": "第二句", "screenshot_page": 5},
        {"id": "E3", "text": "第三句"},
    ]
    assert list(replay_context.unpack_evidence(replay_context.pack_evidence(sources))) == sources


@pytest.mark.parametrize("responses", [False, True])
def test_packed_history_keeps_exact_text_and_audit(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    original = "课堂提到交通信号用于组织车流。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        *({"id": f"s{i}", "start": i + 1, "end": i + 2, "text": f"{original}{i}"}
          for i in range(8)),
        {"id": "other", "start": 30, "end": 31, "text": "第二段讲解绿灯。"},
    ], 45)
    retained_text = f"{original}0"

    def script(step, name, request):
        if step <= 2:
            return "get_transcript", {"lesson_id": "101", "start": 0 if step == 1 else 29,
                                      "end": 9 if step == 1 else 35}
        outputs = [json.loads(item["output"]) if responses else json.loads(item["content"])
                   for item in request.get("input", request.get("messages"))
                   if item.get("type") == "function_call_output" or item.get("role") == "tool"]
        assert outputs[0]["replay_evidence"] == [] and "packed_evidence" in outputs[0]
        sources = list(replay_context.unpack_evidence(outputs[0]["packed_evidence"]))
        assert [source["text"] for source in sources] == [f"{original}{i}" for i in range(8)]
        return name, {"sections": [{"text": "组织车流。", "evidence_ids": ["E1"],
                                    "quotes": [{"evidence_id": "E1", "text": retained_text}]}],
                      "insufficient": ""}

    requests = install_model(monkeypatch, script=script, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "信号原话是什么？"})
    assert result.status_code == 200 and len(requests) == 3
    record = result.json()
    assert record["citations"]["E1"]["text"] == retained_text
    audit = app.state.store.get("alice", "replay_request", record["id"])
    assert len(audit["requests"][-2]) == 9
    assert audit["model_requests"][-2]["packed_evidence"] == 8
    assert audit["requests"][-1][0] == {"id": "E1", "characters": len(retained_text)}
    assert retained_text not in json.dumps(audit, ensure_ascii=False)


def test_search_reads_compact_evidence_and_expands_only_unread_subtitle_ranges(tmp_path, monkeypatch):
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": "s0", "start": 1, "end": 3, "text": "交通信号用于组织车流。"},
        {"id": "s1", "start": 12, "end": 14, "text": "例子是东西向车辆交替通行。"},
    ], 20)
    turn = replay_assistant.ReplayTurn(database, {"lessons": [{"id": "101", "title": "信号", "duration": 20}]})
    original = replay_assistant.TranscriptReads.read_gap
    gaps = []

    def observe(reads, db, lesson, start, end):
        gaps.append((start, end))
        original(reads, db, lesson, start, end)

    monkeypatch.setattr(replay_assistant.TranscriptReads, "read_gap", observe)
    found = turn.search_lesson("交通信号", read_matches=True)
    source, = found["replay_evidence"]
    assert found["matches"][0]["evidence_ids"] == [source["id"]]
    assert source["start"] == 1
    turn.sent.add(source["id"])
    extended = turn.get_transcript("101", 0, 17)
    assert gaps == [(0, 11), (11, 17)]
    assert extended["previously_read"] == [source["id"]]
    assert [entry["start"] for entry in extended["replay_evidence"]] == [12]
    assert turn.get_transcript("101", 0, 17) == extended
    assert len(gaps) == 2


def test_cached_adjacent_ranges_keep_zero_duration_cues_between_them(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [{"id": "s", "start": 2, "end": 2, "text": "转入下一节"}], 10)
    turn = replay_assistant.ReplayTurn(database, {"lessons": [{"id": "101", "title": "信号", "duration": 10}]})
    assert turn.get_transcript("101", 0, 2)["replay_evidence"] == []
    assert turn.get_transcript("101", 2, 4)["replay_evidence"] == []
    source, = turn.get_transcript("101", 0, 4)["replay_evidence"]
    assert source["text"] == "转入下一节" and source["start"] == source["end"] == 2


def test_assistant_finishes_after_more_than_six_distinct_calls(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": str(i), "start": i * 10 + 1, "end": i * 10 + 4, "text": f"交通信号示例{i}。"}
        for i in range(8)
    ], 80)

    def script(step, name, request):
        if step <= 8:
            start = (step - 1) * 10
            return "get_transcript", {"lesson_id": "101", "start": start, "end": start + 5}
        return name, {"sections": [{"text": "交通信号示例0。", "evidence_ids": ["E1"]}], "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "信号是什么？"})
    assert response.status_code == 200, response.text
    assert len(requests) == 9 and len(response.json()["steps"]) == 8
    assert response.json()["citations"]["E1"]["start"] == 1


def test_assistant_stops_distinct_queries_when_none_find_new_sources(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)

    def script(step, name, request):
        if any(tool["function"]["name"] == "search_lesson" for tool in request["tools"]):
            return "search_lesson", {"query": f"不存在词汇{step}", "related": False}
        return name, {"sections": [], "insufficient": "没有找到相关原文。"}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "老师提到过哪些应急措施？"})
    assert response.status_code == 200, response.text
    record = response.json()
    assert record["progress"]["status"] == "partial"
    assert len(requests) == replay_assistant.MAX_STALLED_BATCHES + 1
    assert all(step["count"] == 0 for step in record["steps"])
    assert app.state.store.get("alice", "replay_request", record["id"])["stop_reason"] == "no_new_evidence"


def test_assistant_reserves_answer_requests_when_retrieval_keeps_finding_sources(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": str(i), "start": i * 10 + 1, "end": i * 10 + 4, "text": f"示例{i}提供了一个路口的交通资料。"}
        for i in range(20)
    ], 200)

    def script(step, name, request):
        if any(tool["function"]["name"] == "get_transcript" for tool in request["tools"]):
            start = (step - 1) * 10
            return "get_transcript", {"lesson_id": "101", "start": start, "end": start + 5}
        return name, {"sections": [{"text": "示例提供了路口的交通资料。", "evidence_ids": ["E1"]}], "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "老师有什么例子？"})
    assert response.status_code == 200, response.text
    record = response.json()
    audit = app.state.store.get("alice", "replay_request", record["id"])
    assert audit["stop_reason"] == "request_budget"
    assert len(requests) == len(record["steps"]) + 1
    assert len(record["steps"]) >= 8 and record["progress"]["review_requests"] == 1
    assert record["answer"]["sections"] and record["progress"]["model_requests"] <= 16


def wait_for_assistant_run(client, path, predicate):
    deadline = monotonic() + 6
    while monotonic() < deadline:
        response = client.get(path)
        assert response.status_code == 200, response.text
        run = response.json()
        if predicate(run):
            return run
        sleep(0.025)
    pytest.fail(f"问答停留在 {run['status']}")


def test_background_question_survives_reopen_and_stops_provider_call(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    install_model(monkeypatch, stall_after_evidence=True)
    body = {"scope": "lesson:101", "question": "交通信号有什么作用？", "request_id": "a" * 32}
    base_url = "http://127.0.0.1:8765"
    headers = {"X-BUAA-Local": "1"}
    path = "/api/assistant/runs/" + body["request_id"]
    with TestClient(app, base_url=base_url, headers=headers) as client:
        assert client.post("/api/assistant/runs", json=body).status_code == 202
        wait_for_assistant_run(client, path, lambda run: run.get("progress", {}).get("model_requests") == 3)
        assert client.post("/api/assistant/runs", json=body).json()["id"] == body["request_id"]
        assert client.post("/api/assistant/runs", json={**body, "question": "另一条消息"}).status_code == 400
        reopened = TestClient(app, base_url=base_url, headers=headers)
        assert reopened.get("/api/assistant/runs").json()["runs"][0]["id"] == body["request_id"]
        assert reopened.get(path).json()["progress"]["steps"][-1]["tool"] == "transcript"
        app.state.auth.profile = {"owner": "bob"}
        assert reopened.get(path).status_code == 404
        assert reopened.post(path + "/cancel").status_code == 404
        app.state.auth.profile = {"owner": "alice"}
        assert reopened.post(path + "/cancel").json()["status"] == "cancelling"
        cancelled = wait_for_assistant_run(reopened, path, lambda run: run["status"] == "cancelled")
        assert "result" not in cancelled
        assert app.state.store.get("alice", "replay_request", body["request_id"])["status"] == "cancelled"


def test_overlapping_background_submissions_only_start_one_question(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    requests = install_model(monkeypatch, outline=True)
    both_reading = Barrier(2, timeout=5)
    extract = replay_runs.extract_attachments

    def extract_at_same_time(attachments):
        both_reading.wait()
        return extract(attachments)

    monkeypatch.setattr(replay_runs, "extract_attachments", extract_at_same_time)
    body = {"scope": "lesson:101", "question": "这节课讲了什么？", "request_id": "e" * 32}
    path = "/api/assistant/runs"
    headers = {"X-BUAA-Local": "1"}
    with TestClient(app, base_url="http://127.0.0.1:8765", headers=headers) as client:
        with ThreadPoolExecutor(max_workers=2) as pool:
            submissions = [pool.submit(client.post, path, json=body) for _ in range(2)]
            responses = [submission.result(timeout=6) for submission in submissions]
        assert all(response.status_code == 202 for response in responses)
        assert {response.json()["id"] for response in responses} == {body["request_id"]}
        run = wait_for_assistant_run(client, path + "/" + body["request_id"], lambda row: row["status"] == "completed")
        assert run["result"]["id"] == body["request_id"]
        assert len(requests) == 1
        assert len(client.get(path).json()["runs"]) == 1


@pytest.mark.parametrize("shutdown", [False, True])
def test_background_run_stream_sends_current_state_and_closes_on_stop(tmp_path, monkeypatch, shutdown):
    app = seeded_app(tmp_path, desktop_token="test-desktop")
    install_model(monkeypatch, stall_after_evidence=True)
    path = "/api/assistant/runs/" + "c" * 32
    body = {"scope": "lesson:101", "question": "交通信号有什么作用？", "request_id": "c" * 32}
    first_snapshot = Event()
    desktop_stopped = Event()
    app.state.desktop_shutdown = desktop_stopped.set
    updates = replay_runs.ReplayRuns.updates

    async def observe_updates(self, owner, identifier):
        async with asyncio.timeout(6):
            async for snapshot in updates(self, owner, identifier):
                first_snapshot.set()
                yield snapshot

    monkeypatch.setattr(replay_runs.ReplayRuns, "updates", observe_updates)
    headers = {"X-BUAA-Local": "1", "X-BUAA-Desktop": "test-desktop"}
    with TestClient(app, base_url="http://127.0.0.1:8765", headers=headers) as client:
        assert client.post("/api/assistant/runs", json=body).status_code == 202
        wait_for_assistant_run(client, path, lambda run: run.get("progress", {}).get("model_requests") == 3)
        app.state.auth.profile = {"owner": "bob"}
        assert client.get(path + "/events").status_code == 404
        app.state.auth.profile = {"owner": "alice"}
        with ThreadPoolExecutor(max_workers=1) as executor:
            response = executor.submit(client.get, path + "/events")
            try:
                assert first_snapshot.wait(5)
            finally:
                endpoint = "/api/desktop/quit" if shutdown else path + "/cancel"
                assert client.post(endpoint).status_code == 200
            stream = response.result(timeout=5)
        assert stream.status_code == 200
        assert stream.headers["content-type"].startswith("text/event-stream")
        snapshots = [json.loads(line[6:]) for line in stream.text.splitlines() if line.startswith("data: ")]
        assert snapshots[0]["status"] == "running"
        assert snapshots[0]["progress"]["steps"][-1]["tool"] == "transcript"
        assert "result" not in snapshots[-1]
        if shutdown:
            assert desktop_stopped.is_set()
            wait_for_assistant_run(client, path, lambda run: run["status"] == "interrupted")
        else:
            assert snapshots[-1]["status"] == "cancelled"
        assert client.get(path + "/events").text.count("data: ") == 1


@pytest.mark.parametrize("reindexed", [False, True])
def test_interrupted_background_question_resumes_with_evidence_after_restart(tmp_path, monkeypatch, reindexed):
    app = seeded_app(tmp_path)
    install_model(monkeypatch, stall_after_evidence=True)
    headers = {"X-BUAA-Local": "1"}
    base_url = "http://127.0.0.1:8765"
    body = {"scope": "lesson:101", "question": "交通信号有什么作用？", "request_id": "b" * 32}
    path = "/api/assistant/runs/" + body["request_id"]
    with TestClient(app, base_url=base_url, headers=headers) as client:
        assert client.post("/api/assistant/runs", json=body).status_code == 202
        wait_for_assistant_run(client, path, lambda run: run.get("progress", {}).get("model_requests") == 3)
    old_client = TestClient(app, base_url=base_url, headers=headers)
    wait_for_assistant_run(old_client, path, lambda run: run["status"] == "interrupted")
    assert app.state.store.get("alice", "replay_request", body["request_id"])["status"] == "interrupted"

    restarted = create_app(tmp_path)
    restarted.state.auth.profile = {"owner": "alice"}
    restarted.state.model.configure("http://127.0.0.1:9998/v1", "example", "")
    original = "交通信号用于组织车流。"
    updated = "交通信号用于分配路口通行权。"
    if reindexed:
        import_lesson(tmp_path / "replay-index.sqlite3", "101", [
            {"id": "reindexed", "start": 1, "end": 4, "text": updated},
        ], 15)

    def script(step, name, request):
        prompt = json.loads(next(message["content"] for message in request["messages"] if message["role"] == "user"))
        if reindexed and step == 1:
            assert "resumed_evidence" not in prompt
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if not reindexed:
            assert step == 1 and prompt["resumed_evidence"][0]["text"] == original
        return name, {"sections": [{"text": updated if reindexed else original, "evidence_ids": ["E1"]}],
                      "insufficient": ""}

    install_model(monkeypatch, script=script)
    with TestClient(restarted, base_url=base_url, headers=headers) as client:
        assert client.get(path).json()["status"] == "interrupted"
        assert client.post(path + "/resume").status_code == 202
        run = wait_for_assistant_run(client, path, lambda row: row["status"] in {"completed", "failed"})
        assert run["status"] == "completed", run
        assert run["result"]["id"] == body["request_id"]
        assert run["result"]["citations"]["E1"]["start"] == 1
        assert run["result"]["citations"]["E1"]["text"] == (updated if reindexed else original)
        assert run["progress"]["model_requests"] == (6 if reindexed else 5)
        assert restarted.state.store.get("alice", "replay_checkpoint", body["request_id"]) is None


def test_assistant_finishes_when_two_tool_calls_repeat_in_a_cycle(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)

    def script(step, output_name, request):
        if step in (1, 3):
            return "search_lesson", {"query": "交通信号", "read_matches": True}
        if step in (2, 4):
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 5:
            assert len(request["tools"]) > 1 and "刚才的检索重复了" in json.dumps(request, ensure_ascii=False)
            return "search_lesson", {"query": "交通信号", "read_matches": True}
        assert step == 6 and len(request["tools"]) == 1
        return output_name, {"sections": [{"text": "交通信号用于组织车流。", "evidence_ids": ["E1"]}],
                             "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号是什么？"})
    assert result.status_code == 200 and len(requests) == 6
    audit = app.state.store.get("alice", "replay_request", result.json()["id"])
    assert audit["stop_reason"] == "repeated_tools"


@pytest.mark.parametrize("search_cycle", [False, True])
def test_agent_detects_same_retrieval_with_different_arguments(tmp_path, monkeypatch, search_cycle):
    app = seeded_app(tmp_path)
    if search_cycle:
        question = "交通信号是什么？"
        first = ("search_lesson", {"query": "交通信号", "read_matches": True})
        repeated = ("search_lesson", {"query": " 交通信号 ", "read_matches": True,
                                      "lesson_id": "101", "offset": 0, "related": True})
    else:
        question = "请在 00:00 到 00:06 之间说明交通信号的作用。"
        first = ("get_transcript", {"lesson_id": "101", "start": 0, "end": 9})
        repeated = ("get_transcript", {"lesson_id": "101", "start": 0, "end": 6, "offset": 0})

    def script(step, output_name, request):
        if step == 1:
            return first
        if step == 2:
            return repeated
        if step == 3:
            assert len(request["tools"]) > 1 and "刚才的检索重复了" in json.dumps(request, ensure_ascii=False)
            return first
        assert step == 4 and len(request["tools"]) == 1
        return output_name, {"sections": [
            {"text": "交通信号用于组织车流。", "evidence_ids": ["E1"]},
        ], "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": question})
    assert response.status_code == 200, response.text
    assert len(requests) == 4 and response.json()["citations"]["E1"]["start"] == 1
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["status"] == "completed" and run["stop_reason"] == "repeated_tools"


@pytest.mark.parametrize("responses", [False, True])
def test_agent_changes_strategy_after_repeated_empty_search(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")

    def script(step, output_name, request):
        if step in (1, 2):
            return "search_lesson", {"query": "无此术语"}
        guidance = "刚才的检索重复了"
        encoded = json.dumps(request, ensure_ascii=False)
        if step == 3:
            assert guidance in encoded and len(request["tools"]) > 1
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        assert step == 4 and guidance not in encoded
        assert "交通信号用于组织车流。" in encoded
        return output_name, {"sections": [{"text": "交通信号用于组织车流。", "evidence_ids": ["E1"]}],
                             "insufficient": ""}

    install_model(monkeypatch, responses=responses, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号是什么？"})
    assert result.status_code == 200, result.text
    assert result.json()["citations"]["E1"]["start"] == 1
    audit = app.state.store.get("alice", "replay_request", result.json()["id"])
    assert audit["status"] == "completed" and not audit.get("stop_reason")


def test_retrieval_key_distinguishes_pagination_and_requesting_source_text(tmp_path):
    turn = replay_assistant.ReplayTurn(tmp_path, {"lessons": [{"id": "a"}, {"id": "b"}]})
    base = {"query": "交通信号"}
    keys = [turn.retrieval_call_key("search_lesson", {**base, **variant}) for variant in (
        {}, {"read_matches": True}, {"offset": 8}, {"lesson_id": "a"}, {"related": False},
    )]
    assert all(key not in keys[:i] for i, key in enumerate(keys))


def test_retrieval_key_recognizes_same_strict_search_window(tmp_path):
    turn = replay_assistant.ReplayTurn(tmp_path, {"lessons": [{"id": "a"}]},
                                      replay_window=ReplayTimeWindow(10, 20, True))
    broad = {"query": "交通信号", "start": 0, "end": 30}
    contained = {"query": "交通信号", "lesson_id": "a", "start": 10, "end": 20}
    key = turn.retrieval_call_key("search_lesson", broad)
    assert key == turn.retrieval_call_key("search_lesson", contained)
    assert key != turn.retrieval_call_key("search_lesson", {**contained, "start": 11})
    assert key != turn.retrieval_call_key("search_lesson", {**contained, "start": -1})


@pytest.mark.parametrize("responses", [False, True])
def test_single_lesson_reads_two_distinct_short_terms_before_model_request(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "poles", "start": 3, "end": 7, "text": "开环极点是根轨迹的起点。"},
        {"id": "zeros", "start": 75, "end": 79, "text": "开环零点是根轨迹的终点。"},
    ], 90)

    def script(step, name, request):
        assert step == 1
        messages = request.get("input", request.get("messages"))
        prompt = json.loads(next(message["content"] for message in messages if message.get("role") == "user"))
        starting = prompt["starting_evidence"]
        assert starting["query"] == "开环极点"
        assert starting["supplement"]["query"] == "开环零点"
        assert "replay_evidence" not in starting["supplement"]
        poles, zeros = starting["replay_evidence"]
        assert (poles["start"], zeros["start"]) == (3, 75)
        return name, {"sections": [
            {"text": "根轨迹从开环极点出发。", "evidence_ids": [poles["id"]]},
            {"text": "根轨迹终止于开环零点。", "evidence_ids": [zeros["id"]]},
        ], "insufficient": ""}

    requests = install_model(monkeypatch, script=script, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={
        "scope": "lesson:101", "question": "开环极点、开环零点各有什么作用？",
    })
    assert result.status_code == 200, result.text
    run = result.json()
    assert len(requests) == 1
    assert run["progress"]["model_requests"] == 2
    assert run["progress"]["review_requests"] == 1
    assert [citation["start"] for citation in run["citations"].values()] == [3, 75]


@pytest.mark.parametrize("responses", [False, True])
def test_agent_searches_multiple_terms_and_cites_deduplicated_sources(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "s1", "start": 3, "end": 5, "text": "图像处理用于识别物体。"},
        {"id": "s2", "start": 5, "end": 7, "text": "图像处理也用于检测目标。"},
        {"id": "s3", "start": 15, "end": 18, "text": "下一个例子讲检测。"},
    ], 25, maximum=10)

    def script(step, name, request):
        if step == 1:
            return "search_terms", {"queries": ["识别", "检测"], "related": False}
        messages = request.get("input", request.get("messages"))
        output, = [json.loads(item["output"] if responses else item["content"])
                   for item in messages
                   if item.get("type") == "function_call_output" or item.get("role") == "tool"]
        assert [row["query"] for row in output["results"]] == ["识别", "检测"]
        first, second = output["replay_evidence"]
        assert (first["start"], second["start"]) == (3, 5)
        assert all(set(hit["evidence_ids"]) == {first["id"], second["id"]}
                   for row in output["results"] for hit in row["matches"])
        return name, {"sections": [{"text": "这段讲了识别和检测。", "evidence_ids": [first["id"], second["id"]]}],
                      "insufficient": ""}

    requests = install_model(monkeypatch, script=script, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    # A PPT check skips subtitle prefetch, so this request starts with the batch tool.
    response = client.post("/api/assistant", json={
        "scope": "lesson:101", "question": "从 00:00 到 00:12 的讲解里，PPT 上的两项处理怎么理解？",
    })
    assert response.status_code == 200, response.text
    assert len(requests) == 2 and len(response.json()["citations"]) == 2
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert [entry["id"] for entry in run["requests"][-1]] == ["E1", "E2"]


def test_assistant_keeps_local_evidence_if_model_times_out(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    install_model(monkeypatch, stall_after_evidence=True)
    monkeypatch.setattr(replay_assistant, "RUN_TIMEOUT", 1)
    monkeypatch.setattr(replay_assistant, "FINAL_RESPONSE_RESERVE", 0.1)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号是什么？"})
    assert response.status_code == 200, response.text
    result = response.json()
    assert "超时" in result["answer"]["insufficient"]
    section, = result["answer"]["sections"]
    assert section["text"] == result["citations"]["E1"]["text"] == "交通信号用于组织车流。"
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["status"] == "partial" and run["stop_reason"] == "timeout"


@pytest.mark.parametrize("connection_error_at", [1, 3])
def test_agent_distinguishes_network_error_and_keeps_retrieved_sources(tmp_path, monkeypatch, connection_error_at):
    app = seeded_app(tmp_path)
    install_model(monkeypatch, connection_error_at=connection_error_at)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "信号是什么？"})
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["stop_reason"] == "connection_lost"
    if connection_error_at == 1:
        assert response.status_code == 400 and "无法连接模型服务" in response.text
        assert run["status"] == "failed"
    else:
        assert response.status_code == 200 and "模型连接中断" in response.text
        assert response.json()["citations"]["E1"]["start"] == 1
        assert run["status"] == "partial"


@pytest.mark.parametrize("responses", [False, True])
@pytest.mark.parametrize("request_number, code, stop, message", [
    (1, 429, "provider_rate_limited", "模型服务暂时限流"),
    (3, 429, "provider_rate_limited", "模型服务暂时限流"),
    (3, 503, "provider_unavailable", "模型服务暂时不可用"),
    (3, 408, "timeout", "本次问答超时"),
    (1, 401, None, "模型服务拒绝访问"),
])
def test_provider_http_failure_preserves_evidence_and_reports_specific_reason(
    tmp_path, monkeypatch, request_number, code, stop, message, responses,
):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    requests = install_model(monkeypatch, http_error=(request_number, code), responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "信号是什么？"})
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["model_requests"][-1]["http_status"] == code
    assert len(requests) == request_number and run["stop_reason"] == stop
    assert message in response.text and "fixture provider error" not in response.text
    if request_number == 1:
        assert response.status_code == 400 and run["status"] == "failed"
    else:
        assert response.status_code == 200 and run["status"] == "partial"
        record = response.json()
        assert record["answer"]["sections"][0]["text"] == record["citations"]["E1"]["text"]


def test_provider_failure_during_revision_keeps_verified_answer_section(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    verified = "第七周的交通信号用于组织车流。"
    rejected = "第八周要求拆除所有斑马线。"

    def script(step, name, _request):
        if step in (1, 2):
            return "get_transcript", {"lesson_id": "101" if step == 1 else "103", "start": 0, "end": 8}
        if step == 3:
            return name, {"sections": [
                {"text": verified, "evidence_ids": ["E1"]}, {"text": rejected, "evidence_ids": ["E2"]},
            ], "insufficient": ""}
        assert step == 4 and name == "review_evidence"
        return name, {"unverified_sections": [{"section": 2, "reason": "原文未提及拆除斑马线"}]}

    requests = install_model(monkeypatch, script=script, script_reviews=True, http_error=(5, 503))
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={
        "scope": "course:c1", "question": "第七、八周分别讲了什么？",
    })
    assert response.status_code == 200, response.text
    record = response.json()
    assert [section["text"] for section in record["answer"]["sections"]] == [verified]
    assert "模型服务暂时不可用" in record["answer"]["insufficient"]
    assert rejected not in response.text and len(requests) == 5
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["status"] == "partial" and run["stop_reason"] == "provider_unavailable"
    assert {row["id"]: row["has_supported_section"] for row in run["lesson_coverage"]} == {
        "101": True, "103": False,
    }


@pytest.mark.parametrize("question", ["列出这节课每一节的大概内容", "查看学校的段落总结"])
def test_school_chapters_show_all_sections_without_a_model_request(tmp_path, monkeypatch, question):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [{"id": "cue", "start": 1, "end": 4, "text": "课堂原始字幕。"}], 6000)
    store = app.state.store
    materials = store.get("alice", "materials", "101")
    materials["platform_chapters"] = [
        {"start": 141 + 150 * i, "end": 219 + 150 * i, "title": f"主题 {i + 1}", "summary": f"学校摘要 {i + 1}。"}
        for i in range(28)
    ]
    store.put("alice", "materials", "101", materials)
    requests = install_model(monkeypatch)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "course:c1", "entry_lesson": "101", "question": question})
    assert response.status_code == 200, response.text
    record = response.json()
    assert not requests
    assert record["progress"]["status"] == "completed"
    assert len(record["lesson_sections"]) == len(record["answer"]["sections"]) == 28
    assert record["lesson_sections"][0] == {"part": 1, "start": 141, "end": 219, "section_index": 0}
    assert record["answer"]["sections"][-1]["text"] == "主题 28\n学校摘要 28。"
    assert record["coverage_notice"] == "来源：智学北航智能摘要"
    assert record["citations"]["E1"]["type"] == "platform_chapter"
    assert record["citations"]["E1"]["video"].endswith("/example.mp4")
    assert client.get("/api/assistant").json()["history"][0]["lesson_sections"] == record["lesson_sections"]


@pytest.mark.parametrize("responses", [False, True])
def test_lesson_sections_use_matching_evidence_and_render_in_time_order(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": "s1", "start": 1, "end": 5, "text": "交通信号用于组织车流。"},
        {"id": "s2", "start": 61, "end": 68, "text": "交叉口先放行主干道车辆。"},
        {"id": "s3", "start": 121, "end": 125, "text": "现在请大家先看一看。"},
    ], 140)
    scope = replay_assistant.assistant_scopes(app.state.store, "alice", database)[1]
    turn = replay_assistant.ReplayTurn(database, scope)
    assert turn.list_lesson_sections("102") == {"error": "课次超出当前范围"}
    turn.replay_window = ReplayTimeWindow(0, 10, strict=True)
    assert "error" in turn.list_lesson_sections("101")

    def script(number, name, body):
        assert name == "submit_lesson_sections"
        if number == 2:
            assert "只能引用 outline 中属于这个 part" in json.dumps(body, ensure_ascii=False)
        return name, {"sections": [
            {"part": 2, "title": "交叉口放行", "summary": "说明主干道车辆优先通行。",
             "evidence_ids": ["E1" if number == 1 else "E2"]},
            {"part": 1, "title": "交通信号", "summary": "介绍用信号组织车流。", "evidence_ids": ["E1"]},
        ], "insufficient": "最后一段未提供足够的讲授内容。"}

    requests = install_model(monkeypatch, responses=responses, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    result = client.post("/api/assistant", headers={"X-BUAA-Local": "1"}, json={
        "scope": "course:c1", "entry_lesson": "101", "question": "列出这节课每一节的大概内容",
    })
    assert result.status_code == 200, result.text
    record = result.json()
    assert len(requests) == 2
    assert [(step["tool"], step["count"]) for step in record["steps"]] == [("lesson_sections", 3)]
    assert record["lesson_sections"] == [
        {"part": 1, "start": 1, "end": 5, "section_index": 0},
        {"part": 2, "start": 61, "end": 68, "section_index": 1},
        {"part": 3, "start": 121, "end": 125, "section_index": None},
    ]
    assert [section["evidence_ids"] for section in record["answer"]["sections"]] == [["E1"], ["E2"]]
    assert record["citations"]["E2"]["video"].endswith("/example.mp4")
    assert record in client.get("/api/assistant").json()["history"]


def test_lesson_sections_ask_which_lecture_if_course_has_multiple(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    app.state.store.put("alice", "lesson", "103", {"id": "103", "title": "交通调查", "course_id": "c1"})
    import_lesson(tmp_path / "replay-index.sqlite3", "103", [
        {"id": "s1", "start": 1, "end": 5, "text": "介绍机动车出行调查。"},
    ], 15)
    requests = install_model(monkeypatch)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    result = client.post("/api/assistant", headers={"X-BUAA-Local": "1"}, json={
        "scope": "course:c1", "question": "这节课各段分别讲了什么？",
    })
    assert result.status_code == 200, result.text
    record = result.json()
    assert "交通调查" in record["answer"]["insufficient"]
    assert "交通信号" in record["answer"]["insufficient"]
    assert "lesson_sections" not in record
    assert not requests


@pytest.mark.parametrize("responses", [False, True])
def test_lesson_outline_returns_time_ordered_citations_and_is_available_to_agent(
    tmp_path, monkeypatch, responses,
):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": f"s{i}", "start": i * 60 + 1, "end": i * 60 + 5,
         "text": f"第{i + 1}个练习说明交通信号用于组织车流。 instructor@example.test"}
        for i in range(6)
    ], 360)
    scope = replay_assistant.assistant_scopes(app.state.store, "alice", database)[1]
    turn = replay_assistant.ReplayTurn(database, scope)
    outline = turn.get_lesson_outline("101")
    assert outline["coverage"] == "代表性字幕抽样"
    assert [part["part"] for part in outline["parts"]] == list(range(1, 7))
    assert [row["start"] for row in outline["replay_evidence"]] == [1, 61, 121, 181, 241, 301]
    assert "example.test" not in json.dumps(outline)
    assert turn.get_lesson_outline("102") == {"error": "课次超出当前范围"}
    with closing(writable_index(database)) as db, db:
        db.execute("DROP TABLE lesson_outlines")
    assert replay_assistant.ReplayTurn(database, scope).get_lesson_outline("101") == outline

    requests = install_model(monkeypatch, outline=True, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    result = client.post("/api/assistant", headers={"X-BUAA-Local": "1"},
                         json={"scope": "lesson:101", "question": "这节课主要讲了什么？给我列一个提纲"})
    assert result.status_code == 200, result.text
    answer = result.json()
    assert "lesson_sections" not in answer
    step, = answer["steps"]
    assert (step["tool"], step["count"], step["lesson_id"]) == ("outline", 6, "101")
    assert step["elapsed_ms"] >= 0
    assert answer["citations"]["E1"]["start"] == 1 and len(requests) == 1
    assert answer["characters"] == sum(len(row["text"]) for row in outline["replay_evidence"]) + len(answer["citations"]["E1"]["text"])

    requests.clear()
    monkeypatch.setenv("BUAA_REPLAY_CHAR_LIMIT", "4")
    repeated = client.post("/api/assistant", headers={"X-BUAA-Local": "1"},
                           json={"scope": "lesson:101", "question": "这讲主要讲了什么？"})
    assert repeated.status_code == 200 and len(requests) == 1
    assert repeated.json()["characters"] > 4


def test_diagnostics_reads_legacy_and_interrupted_records(tmp_path):
    app = seeded_app(tmp_path)
    store = app.state.store
    store.put("alice", "replay_request", "complete", {
        "scope": "lesson:101", "requests": [[{"id": "E1", "characters": 15}]],
        "characters": 15, "completed": True,
    })
    store.put("alice", "replay_request", "old-process", {
        "scope": "lesson:101", "status": "running", "instance": "old-process",
    })
    store.put("alice", "replay_request", "active", {
        "scope": "lesson:101", "status": "running", "instance": replay_assistant.TRACE_INSTANCE,
    })
    runs = {row["id"]: row for row in replay_assistant.assistant_diagnostics(store, "alice")}
    assert runs["complete"]["status"] == "completed" and runs["complete"]["started_at"]
    assert runs["old-process"]["status"] == "interrupted"
    assert runs["active"]["status"] == "running"


def test_model_selection_and_usage_stay_with_the_selected_course(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    headers = {"X-BUAA-Local": "1"}
    result = client.put("/api/model", headers=headers, json={
        "base_url": "https://api.deepseek.com/v1", "model": "deepseek-flash",
        "assistant_models": ["custom-model", "custom-model"], "api_key": "test-key",
    })
    assert result.status_code == 200
    assert app.state.store.setting("model")["assistant_models"] == ["custom-model"]
    models = client.get("/api/assistant").json()["models"]
    assert {item["id"] for item in models} >= {"deepseek-flash", "deepseek-v4-pro", "custom-model"}
    requests = install_model(monkeypatch, responses=True)
    question = {"scope": "lesson:101", "question": "交通信号是什么？", "model": "unknown-model"}
    assert client.post("/api/assistant", headers=headers, json=question).status_code == 400
    assert not requests
    question["model"] = "deepseek-v4-pro"
    answer = client.post("/api/assistant", headers=headers, json=question)
    assert answer.status_code == 200
    assert {request["model"] for request in requests} == {"deepseek-v4-pro"}
    assert app.state.model.model == "deepseek-flash"
    usage = client.get("/api/assistant/usage", params={"scope": "lesson:101"}).json()
    assert usage["context_tokens"] == 12
    assert usage["context_window"] == 1_048_576
    assert usage["context_model"] == "deepseek-v4-pro"
    assert (usage["input_tokens"], usage["output_tokens"], usage["total_tokens"]) == (48, 12, 60)
    assert usage["requests"] == usage["measured_requests"] == 4
    assert client.get("/api/assistant/usage", params={"scope": "course:c1"}).json()["total_tokens"] == 0
    app.state.auth.profile = {"owner": "bob"}
    assert not client.get("/api/assistant/usage", params={"scope": "lesson:101"}).json()["available"]


def test_new_conversation_has_separate_usage_and_keeps_legacy_history(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    client = TestClient(app, base_url="http://127.0.0.1:8765")
    headers = {"X-BUAA-Local": "1"}
    scope = {"scope": "lesson:101"}
    conversation = "749dbc14-fd36-4709-9d03-00bc2f30041a"
    install_model(monkeypatch, outline=True)
    legacy = client.post("/api/assistant", headers=headers, json={
        **scope, "question": "这讲讲了什么？",
    }).json()
    assert "conversation" not in legacy
    params = {**scope, "conversation": conversation}
    assert client.get("/api/assistant/usage", params=params).json()["total_tokens"] == 0
    for lesson_scope in (scope["scope"], "course:c1"):
        install_model(monkeypatch, outline=True)
        result = client.post("/api/assistant", headers=headers, json={
            **params, "scope": lesson_scope, "question": "这讲讲了什么？",
        })
        assert result.status_code == 200 and result.json()["conversation"] == conversation
    assert client.get("/api/assistant/usage", params=params).json()["total_tokens"] == 75
    assert client.get("/api/assistant/usage", params=scope).json()["total_tokens"] == 30
    assert legacy in client.get("/api/assistant").json()["history"]


@pytest.mark.parametrize(("question", "uses_outline"), [
    ("这节课主要讲了什么？ 给我列一个提纲", True),
    ("总结一下本节课", True),
    ("本讲讲了哪些内容？", True),
    ("给我列一个简短提纲", True),
    ("给出整讲的简短复习提纲", True),
    ("给我一个复习提纲", True),
    ("用提纲讲解本课次中的制动原理", False),
    ("请帮我把自动驾驶的技术路线分点讲清", False),
    ("这节课什么时候提到自动驾驶？", False),
])
def test_whole_lesson_outline_question_variants(question, uses_outline):
    assert bool(replay_assistant.OUTLINE_QUESTION.search(re.sub(r"\s+", "", question))) is uses_outline


def seed_other_lessons(app, path):
    store = app.state.store
    for lesson, title, date in (("101", "第7周 交通信号", "2026-10-20"), ("103", "第8周 路口规划", "2026-10-27"),
                                ("104", "第9周 交通仿真", "2026-11-03")):
        store.put("alice", "lesson", lesson, {"id": lesson, "title": title, "date": date, "course_id": "c1"})
    import_lesson(path / "replay-index.sqlite3", "103", [
        {"id": "s1", "start": 2, "end": 5, "text": "路口规划要求预留行人过街的空间。"},
    ], 15)


@pytest.mark.parametrize("needs_fallback", [True, False])
def test_cross_lesson_mention_question_prefetches_positive_matches(tmp_path, monkeypatch, needs_fallback):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    import_lesson(tmp_path / "replay-index.sqlite3", "104", [
        {"id": "s1", "start": 2, "end": 5, "text": "交通信号在仿真中同步变化。"},
    ], 15)

    def script(step, name, request):
        prompt = json.loads(next(message["content"] for message in request["messages"] if message["role"] == "user"))
        assert {row["id"] for row in prompt["matched_lectures"]} == {"101", "104"}
        if step == 1:
            return name, {"sections": [{"text": source["text"], "evidence_ids": [source["id"]]}
                          for source in prompt["starting_evidence"]["replay_evidence"]], "insufficient": ""}
        assert step == 2 and name == "review_evidence"
        return name, ({"unverified_sections": [{"section": 1, "reason": "课次表述不完整"}],
                      "missing": ["没有命中的课次是否也讲过"]} if needs_fallback else {})

    install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "course:c1", "question": "哪几讲提到交通信号？分别讲了什么？"})
    assert response.status_code == 200, response.text
    assert {source["lesson_id"] for source in response.json()["citations"].values()} == {"101", "104"}
    assert response.json()["progress"]["status"] == "completed"


def test_explicitly_requested_teacher_reply_in_cited_transcript_is_kept(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    source = "学生问：可以去掉安全线吗？老师回答：现场测试必须保留安全线。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "cue", "start": 1, "end": 4, "text": source},
    ], 15)

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2:
            return name, {"sections": [{"text": "去掉安全线是学生的提问。", "evidence_ids": ["E1"]}],
                          "insufficient": ""}
        assert step == 3 and name == "review_evidence"
        assert "现场测试必须保留安全线。" in json.loads(request["messages"][-1]["content"])["sections"][0]["text"]
        return name, {}

    install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "去掉安全线是谁提出的？老师最后怎么回答？"})
    assert response.status_code == 200, response.text
    section, = response.json()["answer"]["sections"]
    assert "现场测试必须保留安全线。" in section["text"]
    assert section["quotes"] == [{"evidence_id": "E1", "text": "现场测试必须保留安全线。"}]


def test_course_clarification_resumes_original_question_and_keeps_lesson_focus(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    requests = install_model(monkeypatch, outline=True)
    body = {"scope": "course:c1", "conversation": "749dbc14-fd36-4709-9d03-00bc2f30041a"}
    initial = "请按讲授顺序概括这一讲。"
    clarification = client.post("/api/assistant", json={**body, "question": initial}).json()
    assert clarification["needs_lesson"] and not requests
    assert "哪一讲" in clarification["answer"]["insufficient"]
    resolved = client.post("/api/assistant", json={**body, "question": "是第七周。"}).json()
    assert resolved["question"] == "是第七周。" and resolved["focus_lesson"] == "101"
    assert resolved["resolved_question"] == initial
    prompt = json.loads(requests[0]["messages"][-1]["content"])
    assert prompt["question"] == initial and [row["id"] for row in prompt["scope"]] == ["101"]
    follow = client.post("/api/assistant", json={**body, "question": "再列一下这节课的提纲。"}).json()
    assert follow["focus_lesson"] == "101"


def test_course_question_uses_lesson_reference_in_middle_of_sentence(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    conversation = "749dbc14-fd36-4709-9d03-00bc2f30041a"
    body = {"scope": "course:c1", "conversation": conversation}
    question = "能说说这节课老师怎么解释交通信号的吗？"
    requests = install_model(monkeypatch)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})

    result = client.post("/api/assistant", json={**body, "question": question})
    assert result.status_code == 200 and result.json()["needs_lesson"] and not requests
    selected = client.post("/api/assistant", json={**body, "question": "第七周。"})
    assert selected.status_code == 200, selected.text
    assert selected.json()["resolved_question"] == replay_assistant.clean_text(question)
    first_prompt = json.loads(requests[0]["messages"][-1]["content"])
    assert [row["id"] for row in first_prompt["scope"]] == ["101"]

    requests = install_model(monkeypatch)
    focused = client.post("/api/assistant", json={**body, "question": "我想知道这讲有哪些例子。"})
    assert focused.status_code == 200 and focused.json()["focus_lesson"] == "101"
    followup_prompt = json.loads(requests[0]["messages"][-1]["content"])
    assert [row["id"] for row in followup_prompt["scope"]] == ["101"]

    requests = install_model(monkeypatch)
    overall = client.post("/api/assistant", json={**body, "question": "整门课还有哪些例子提到这节课的交通信号？"})
    assert overall.status_code == 200 and not overall.json().get("needs_lesson")
    overall_prompt = json.loads(requests[0]["messages"][-1]["content"])
    assert {row["id"] for row in overall_prompt["scope"]} == {"101", "103"}


def test_long_pending_question_survives_lesson_clarification(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    requests = install_model(monkeypatch, outline=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    scope = {"scope": "course:c1", "conversation": "749dbc14-fd36-4709-9d03-00bc2f30041a"}
    question = "请按讲授顺序概括这一讲。" + "请补充必要的课程背景。" * 45 + "尾部要求需保留。"
    first = client.post("/api/assistant", json={**scope, "question": question})
    assert first.status_code == 200 and first.json()["needs_lesson"] and not requests
    resumed = client.post("/api/assistant", json={**scope, "question": "第七周。"})
    assert resumed.status_code == 200 and resumed.json()["resolved_question"] == question
    prompt = json.loads(requests[0]["messages"][-1]["content"])
    assert prompt["question"] == question and "pending_question" not in prompt["recent_turns"][-1]


def test_all_lessons_reply_resumes_an_old_ambiguous_course_overview(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    conversation = "749dbc14-fd36-4709-9d03-00bc2f30041a"
    scope = {"scope": "course:c1", "conversation": conversation}
    question = "这节课主要讲了什么？"
    app.state.store.put("alice", "replay_question", "old", {
        **scope, "id": "old", "question": question,
        "needs_lesson": True, "citations": {}, "answer": {"sections": [], "insufficient": "你指哪一讲？"},
    })

    def script(_step, name, request):
        if name == "review_evidence":
            return name, {}
        prompt = json.loads(request["messages"][-1]["content"])
        assert prompt["question"] == replay_assistant.clean_text(question)
        sources = prompt["starting_evidence"]["replay_evidence"]
        return name, {"sections": [{"text": row["text"], "evidence_ids": [row["id"]]} for row in sources],
                      "insufficient": ""}

    requests = install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    identity = client.post("/api/assistant", json={**scope, "question": "你是什么模型"}).json()
    assert identity["answer"]["insufficient"] == "当前使用 example。" and not requests
    response = client.post("/api/assistant", json={**scope, "question": "所有"})
    assert response.status_code == 200, response.text
    result = response.json()
    assert result["resolved_question"] == replay_assistant.clean_text(question) and result["course_overview"]
    assert {row["lesson_id"] for row in result["citations"].values()} == {"101", "103"}


def test_course_with_single_indexed_lesson_still_asks_and_reports_missing_material(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    app.state.store.put("alice", "lesson", "103", {
        "id": "103", "title": "第8周 路口规划", "date": "2026-10-27", "course_id": "c1",
    })
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    requests = install_model(monkeypatch)
    body = {"scope": "course:c1", "conversation": "749dbc14-fd36-4709-9d03-00bc2f30041a"}
    answer = client.post("/api/assistant", json={**body, "question": "这节课提到什么？"}).json()
    assert answer["needs_lesson"] and "第8周 路口规划" in answer["answer"]["insufficient"]
    answer = client.post("/api/assistant", json={**body, "question": "10月27日"}).json()
    assert "缺少第8周 路口规划" in answer["answer"]["insufficient"]
    assert not requests and not answer["answer"]["sections"]


def test_week_range_includes_middle_week_and_specific_date_resolves_week():
    catalog = [
        {"id": "a", "title": "第7周星期1", "date": "2026-10-19"},
        {"id": "b", "title": "第8周星期1", "date": "2026-10-26"},
        {"id": "c", "title": "第8周星期3", "date": "2026-10-28"},
        {"id": "d", "title": "第9周星期1", "date": "2026-11-02"},
    ]
    selection = lesson_selection("第七到九周的每堂课分别讲了什么？", catalog, [], asks_for_one=False)
    assert [row["id"] for row in selection.lessons] == ["a", "b", "c", "d"]
    selection = lesson_selection("第八周10月28日这讲讲了什么？", catalog, [], asks_for_one=True)
    assert [row["id"] for row in selection.lessons] == ["c"]
    assert lesson_selection("第八周。", catalog, [], asks_for_one=False).clarification


def test_shared_evidence_requires_a_term_present_in_all_selected_replays(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    lessons = [{"id": key, "title": key, "duration": 15} for key in ["l1", "l2"]]
    for lesson, text in [("l1", "路径规划用于寻找最短路线。"), ("l2", "这一讲解释了交通信号。")]:
        import_lesson(database, lesson, [{"id": "s", "start": 2, "end": 4, "text": text}], 15)
    turn = replay_assistant.ReplayTurn(database, {"lessons": lessons}, required_lessons=lessons)
    assert turn.prefetch_shared_evidence("两讲分别怎么解释路径规划？") is None
    assert turn.prefetch_shared_evidence("这两讲的相同点是什么？") is None
    assert not turn.evidence and not turn.steps


@pytest.mark.parametrize("responses", [True, False])
def test_cross_lesson_shared_term_is_read_and_audited_before_first_request(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    database = tmp_path / "replay-index.sqlite3"
    texts = {"101": "交通信号用于组织车流。", "103": "交通信号要留出行人过街时间。"}
    for lesson, text in texts.items():
        import_lesson(database, lesson, [{"id": "s", "start": 2, "end": 4, "text": text}], 15)

    def script(step, output_name, request):
        if step == 1:
            messages = request.get("input", request.get("messages"))
            prompt, = [json.loads(item["content"]) for item in messages if item.get("role") == "user"]
            starter = prompt["starting_evidence"]
            assert starter["query"] == "交通信号"
            assert {item["lesson_id"]: item["text"] for item in starter["replay_evidence"]} == texts
            return output_name, {"sections": [{"text": item["text"], "evidence_ids": [item["id"]]}
                                             for item in starter["replay_evidence"]], "insufficient": ""}
        assert step == 2 and output_name == "review_evidence"
        return output_name, {"unverified_sections": [], "missing": []}

    requests = install_model(monkeypatch, script=script, script_reviews=True, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={
        "scope": "course:c1", "question": "第七周和第八周分别怎么解释交通信号？",
    })
    assert result.status_code == 200, result.text
    record = result.json()
    assert len(requests) == 2 and len(record["citations"]) == 2
    assert record["steps"][0]["tool"] == "search"
    audit = app.state.store.get("alice", "replay_request", record["id"])
    assert audit["requests"][0] == [] and len(audit["requests"][1]) == 2
    assert audit["characters"] == 2 * sum(map(len, texts.values()))
    assert [(row["id"], row["sources_sent"], row["has_supported_section"])
            for row in audit["lesson_coverage"]] == [("103", 1, True), ("101", 1, True)]
    assert not any(text in json.dumps(audit, ensure_ascii=False) for text in texts.values())


@pytest.mark.parametrize("keep_second", [True, False])
@pytest.mark.parametrize("responses", [True, False])
def test_cross_lesson_review_retries_and_keeps_supported_section(tmp_path, monkeypatch, keep_second, responses):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    verified = {"text": "第七周提到交通信号用于组织车流。", "evidence_ids": ["E1"]}
    weak = {"text": "第八周提到要拆除所有斑马线。", "evidence_ids": ["E2"]}
    corrected = {"text": "第八周提到要预留行人过街的空间。", "evidence_ids": ["E2"]}
    excerpt = "预留行人过街的空间"
    rejection = {"unverified_sections": [{
        "section": 2, "reason": "字幕未说拆除斑马线", "relevant_quotes": [
            {"evidence_id": "E2", "text": excerpt},
            {"evidence_id": "E2", "text": "编造的引文"},
            {"evidence_id": "E1", "text": "交通信号用于组织车流。"},
        ],
    }], "missing": []}

    def script(step, output_name, request):
        if step in (1, 2):
            return "get_transcript", {"lesson_id": "101" if step == 1 else "103", "start": 0, "end": 8}
        if step == 3:
            return output_name, {"sections": [verified, weak], "insufficient": ""}
        if step == 4:
            serialized = json.dumps(request, ensure_ascii=False)
            assert output_name == "review_evidence" and "预留行人过街" in serialized
            assert "teacher@example.test" not in serialized
            return output_name, rejection
        if step == 5:
            assert "字幕未说拆除斑马线" in json.dumps(request, ensure_ascii=False)
            return output_name, {"sections": [verified, corrected] if keep_second else [weak], "insufficient": ""}
        return output_name, {} if keep_second else {
            "unverified_sections": [{"section": 2, "reason": "字幕未说拆除斑马线"}],
        }

    requests = install_model(monkeypatch, script=script, script_reviews=True, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={
        "scope": "course:c1", "question": "第七、八周分别讲了什么？",
    })
    assert result.status_code == 200, result.text
    record = result.json()
    assert [section["text"] for section in record["answer"]["sections"]] == (
        [verified["text"], corrected["text"]] if keep_second else [verified["text"], f"“{excerpt}”"]
    )
    assert "拆除" not in result.text and "编造的引文" not in result.text and len(requests) == 6
    assert bool(record["answer"]["insufficient"]) is not keep_second
    audit = app.state.store.get("alice", "replay_request", record["id"])
    assert [request["phase"] for request in audit["model_requests"]] == [
        "routing", "answer", "answer", "answer", "review", "answer", "review",
    ]
    assert audit["status"] == ("completed" if keep_second else "partial")
    expected = ["needs_revision", "verified" if keep_second else "needs_revision"]
    assert [item["status"] for item in audit["evidence_reviews"]] == expected
    assert audit["evidence_reviews"][0]["verified_excerpts"] == 1
    assert {row["id"]: row["has_supported_section"] for row in audit["lesson_coverage"]} == {
        "101": True, "103": keep_second,
    }


@pytest.mark.parametrize("repair", ["corrected", "excerpt", "invalid", "reevaluated"])
def test_repair_preserves_reviewed_sections_from_same_lesson(tmp_path, monkeypatch, repair):
    app = seeded_app(tmp_path)
    first = "绿灯允许该方向通行。"
    second = "红灯要求该方向停车。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "green", "start": 2, "end": 4, "text": first},
        {"id": "red", "start": 5, "end": 7, "text": second},
    ], 20)
    verified = {"text": first, "evidence_ids": ["E1"]}
    corrected = {"text": second, "evidence_ids": ["E2"]}
    wrong = {"text": "红灯允许该方向通行。", "evidence_ids": ["E2"]}
    rejection = {"unverified_sections": [{
        "section": 2, "reason": "红灯要求停车",
        "relevant_quotes": [{"evidence_id": "E2", "text": second}],
    }]}

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 10}
        if step == 2:
            return name, {"sections": [verified, wrong], "insufficient": ""}
        if step == 3:
            return name, rejection
        if step == 4:
            assert "只提交补充或改写后的段落" in json.dumps(request, ensure_ascii=False)
            section = {"corrected": corrected, "excerpt": wrong,
                       "invalid": {"text": second, "evidence_ids": ["E99"]}, "reevaluated": corrected}[repair]
            return name, {"sections": [section], "insufficient": "两段都已改写。" if repair == "corrected" else ""}
        assert step == 5 and name == "review_evidence"
        prompt = json.loads(request["messages"][-1]["content"])
        expected = wrong["text"] if repair == "excerpt" else second
        assert [section["text"] for section in prompt["sections"]] == [first, expected]
        if repair == "reevaluated":
            return name, {"unverified_sections": [{"section": 1, "reason": "第一条结论待核对"}]}
        return name, {"remaining_gap": None} if repair == "corrected" else rejection

    requests = install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "红灯和绿灯分别有什么作用？"})
    assert result.status_code == 200, result.text
    answer = result.json()["answer"]
    expected = [first, second] if repair == "corrected" else [first, f"“{second}”"]
    assert [section["text"] for section in answer["sections"]] == ([second] if repair == "reevaluated" else expected)
    assert len(requests) == (4 if repair == "invalid" else 5)
    assert bool(answer["insufficient"]) is (repair != "corrected")
    if repair == "corrected":
        assert result.json()["progress"]["status"] == "completed"


@pytest.mark.parametrize("recover", [True, False])
def test_cross_lesson_abstention_checks_read_sources_once_and_records_coverage(tmp_path, monkeypatch, recover):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    missing = "暂未找到第8周 路口规划里能回答问题的出处。"

    def script(step, output_name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2 or (step == 3 and not recover):
            return output_name, {"sections": [], "insufficient": "暂未找到资料。"}
        if step == 3:
            return output_name, {"sections": [
                {"text": "第七周提到交通信号用于组织车流。", "evidence_ids": ["E1"]},
            ], "insufficient": missing}
        assert step == 4 and output_name == "review_evidence"
        return output_name, {"notice_safe": True}

    requests = install_model(monkeypatch, script=script, script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={
        "scope": "course:c1", "question": "第七、八周分别给了哪个例子？",
    })
    assert result.status_code == 200, result.text
    assert len(requests) == 4
    assert "已读取这些课次的候选出处" in json.dumps(requests[2], ensure_ascii=False)
    record = result.json()
    assert bool(record["answer"]["sections"]) is recover
    if recover:
        assert record["answer"]["insufficient"] == missing
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["status"] == "partial"
    coverage = {row["id"]: (row["sources_sent"], row["has_supported_section"]) for row in run["lesson_coverage"]}
    assert coverage == {"101": (1, recover), "103": (0, False)}


def test_transcript_pagination_and_late_keyword_search(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": f"s{second}", "start": second, "end": second + 0.5,
         "text": "回顾无穷远" if second in (3, 64) else f"课堂内容 {second:02d}"}
        for second in range(80)
    ], 85)
    turn = replay_assistant.ReplayTurn(database, {"lessons": [{"id": "101", "title": "根轨迹", "duration": 85}]})
    page = turn.get_transcript("101", 0, 80)
    assert page["next_offset"] == 36
    second = turn.get_transcript("101", 0, 80, offset=page["next_offset"])
    assert second["replay_evidence"][0]["start"] == 36
    assert second["next_offset"] == 72
    filtered = turn.search_lesson("无穷远", start=60, end=78, read_matches=True)
    match, = [hit for hit in filtered["matches"] if hit["match_time"] is not None]
    assert match["match_time"] == 64
    assert all(60 <= item["start"] < 78 for item in filtered["replay_evidence"])


def test_search_reads_both_original_subtitles_for_split_term(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": "before", "start": 76, "end": 78, "text": "更早的内容。"},
        {"id": "left", "start": 78, "end": 80, "text": "我们讲的是轨迹"},
        {"id": "right", "start": 80.2, "end": 83, "text": "预测，它用到了地图。"},
        {"id": "after", "start": 83, "end": 84, "text": "后面的内容。"},
        {"id": "late", "start": 87, "end": 89, "text": "再重复一次，轨迹预测。"},
    ], 100, maximum=10)
    scope = {"lessons": [{"id": "101", "title": "路口规划", "duration": 100}]}
    turn = replay_assistant.ReplayTurn(
        database, scope, replay_window=replay_assistant.ReplayTimeWindow(79, 82, True),
    )
    result = turn.search_lesson("轨迹预测", read_matches=True, related=False)
    match, = result["matches"]
    assert match["match"] == "literal" and match["split_subtitle"]
    assert match["match_time"] == 79 and match["transcript_window"] == {"start": 79, "end": 82}
    assert "subtitle_ids" not in match
    evidence = result["replay_evidence"]
    assert match["evidence_ids"] == [source["id"] for source in evidence]
    assert [(source["start"], source["end"], source["text"]) for source in evidence] == [
        (78, 80, "我们讲的是轨迹"), (80.2, 83, "预测,它用到了地图。"),
    ]


@pytest.mark.parametrize("responses, needs_more", [(False, False), (True, False), (False, True)])
def test_model_can_answer_from_prefetched_timestamp_or_read_more(tmp_path, monkeypatch, responses, needs_more):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    near = "信号相位把不同方向的交通流分开。"
    far = "同一相位内兼容的交通流可以同时通行。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "before", "start": 10, "end": 14, "text": "这一段讲的是其他内容。"},
        {"id": "near", "start": 120, "end": 124, "text": near},
        {"id": "far", "start": 148, "end": 152, "text": far},
    ], 200)

    def script(step, name, request):
        messages = request.get("input", request.get("messages"))
        prompt, = [json.loads(item["content"]) for item in messages if item.get("role") == "user"]
        first = prompt["starting_evidence"]
        assert first["replay_excerpt"] and (first["start"], first["end"]) == (100, 140)
        assert prompt["replay_window"] == {"start": 60, "end": 180, "strict": False, "target": 120}
        source, = first["replay_evidence"]
        assert source["text"] == near
        if step == 1 and needs_more:
            return "get_transcript", {"lesson_id": "101", "start": 140, "end": 160}
        if needs_more:
            output, = [json.loads(item["content"]) for item in messages if item.get("role") == "tool"]
            source, = output["replay_evidence"]
            assert source["text"] == far
        return name, {"sections": [{"text": source["text"], "evidence_ids": [source["id"]]}], "insufficient": ""}

    requests = install_model(monkeypatch, script=script, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={
        "scope": "lesson:101", "question": "约 02:00 的讲解里，怎样理解信号相位？",
    })
    assert result.status_code == 200, result.text
    assert len(requests) == (2 if needs_more else 1)
    record = result.json()
    source, = record["citations"].values()
    assert source["start"] == (148 if needs_more else 120)
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["requests"][0] == [{"id": "E1", "characters": len(near)}]
    assert all(step["tool"] == "transcript" for step in run["steps"])


@pytest.mark.parametrize("responses", [False, True])
def test_explicit_replay_range_scopes_wire_evidence_and_quotes(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    earlier = "这段在开头说曲线终止于无穷远。"
    requested = "根轨迹终止于零点。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "before", "start": 651, "end": 658, "text": earlier},
        {"id": "at", "start": 659, "end": 662, "text": requested},
        {"id": "later", "start": 780, "end": 785, "text": "其它位置的零点。"},
    ], 900)

    def script(step, name, request):
        messages = request.get("input", request.get("messages"))
        prompt, = [json.loads(item["content"]) for item in messages if item.get("role") == "user"]
        assert prompt["replay_window"] == {"start": 660, "end": 780, "strict": True}
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 600, "end": 659}
        outputs = [json.loads(item["output"]) if responses else json.loads(item["content"]) for item in messages
                   if item.get("type") == "function_call_output" or item.get("role") == "tool"]
        if step == 2:
            assert "没有交集" in outputs[0]["error"]
            return "search_lesson", {"query": "零点", "read_matches": True}
        assert earlier not in json.dumps(outputs, ensure_ascii=False)
        assert outputs[-1]["searched_window"] == {"start": 660, "end": 780}
        source, = outputs[-1]["replay_evidence"]
        assert source["text"] == requested
        return name, {"sections": [{"text": requested, "evidence_ids": [source["id"]],
                                    "quotes": [{"evidence_id": source["id"], "text": requested}]}],
                      "insufficient": ""}

    requests = install_model(monkeypatch, script=script, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={
        "scope": "lesson:101", "question": "请在 11 到 13 分钟之间逐字引用根轨迹的原话。",
    })
    assert result.status_code == 200, result.text
    assert len(requests) == 3
    source, = result.json()["citations"].values()
    assert source["start"] == 659 and source["end"] == 662
    run, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert run["replay_window"] == {"start": 660, "end": 780, "strict": True}
    search, = result.json()["steps"]
    assert search["parameters"]["query"] == "零点"
    assert search["parameters"]["start"] is None and search["start"] == 660


@pytest.mark.parametrize("with_attachment", [False, True])
def test_selected_replay_range_is_persisted_and_filters_background_run_evidence(tmp_path, monkeypatch, with_attachment):
    app = seeded_app(tmp_path)
    before = "问答范围外的课堂片段。"
    inside = "信号的放行次序用于组织车流。"
    attached = "复习笔记也提到了放行次序。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "early", "start": 20, "end": 24, "text": before},
        {"id": "inside", "start": 148, "end": 156, "text": inside},
    ], 240)
    replay_range = {"start": 141.125, "end": 170.75}

    def script(step, name, request):
        messages = request["messages"]
        prompt, = [json.loads(item["content"]) for item in messages if item.get("role") == "user"]
        assert prompt["replay_window"] == {**replay_range, "strict": True}
        if with_attachment and step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 180}
        if with_attachment and step == 2:
            return "read_attachment", {"attachment_id": "A1"}
        cursor = json.dumps(messages, ensure_ascii=False)
        assert inside in cursor and before not in cursor
        if with_attachment:
            assert attached in cursor
        return name, {"sections": [
            {"text": "课堂讲到了用放行次序组织车流。", "evidence_ids": ["E1", "E2"] if with_attachment else ["E1"]},
        ], "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    body = {"scope": "lesson:101", "entry_lesson": "101", "question": "这段怎么解释放行次序？",
            "replay_range": replay_range, "request_id": "d" * 32}
    if with_attachment:
        body["attachments"] = [{"name": "笔记.txt", "data": b64encode(attached.encode()).decode()}]
    path = "/api/assistant/runs/" + body["request_id"]
    headers = {"X-BUAA-Local": "1"}
    with TestClient(app, base_url="http://127.0.0.1:8765", headers=headers) as client:
        started = client.post("/api/assistant/runs", json=body)
        assert started.status_code == 202 and started.json()["replay_range"] == replay_range
        run = wait_for_assistant_run(client, path, lambda row: row["status"] in {"completed", "failed"})
        assert run["status"] == "completed", run
        assert run["result"]["replay_range"] == replay_range
        assert run["result"]["question"] == body["question"].replace("？", "?")
        assert run["result"]["citations"]["E1"]["text"] == inside
        assert len(requests) == (3 if with_attachment else 1)
        assert client.post("/api/assistant/runs", json=body).json()["id"] == run["id"]


def test_selected_replay_range_rejects_unscoped_or_invalid_input(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    requests = install_model(monkeypatch)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    body = {"scope": "lesson:101", "question": "这段讲了什么？", "replay_range": {"start": 1, "end": 4}}
    for invalid in ({"scope": "course:c1"}, {"entry_lesson": "102"}, {"replay_range": {"start": 4, "end": 1}}):
        assert client.post("/api/assistant/runs", json={**body, **invalid}).status_code == 422
    assert client.post("/api/assistant", json={**body, "scope": "lesson:102"}).status_code == 400
    assert not requests


def test_ambiguous_and_out_of_range_time_are_handled_without_request(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    requests = install_model(monkeypatch)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    question = "请在 11 到 13 分钟之间引用原话。"
    ambiguous = client.post("/api/assistant", json={"scope": "course:c1", "question": question}).json()
    assert "哪一讲" in ambiguous["answer"]["insufficient"]
    outside = client.post("/api/assistant", json={"scope": "lesson:101", "question": question}).json()
    assert "没有交集" in outside["answer"]["insufficient"]
    assert not requests


def test_preferred_end_search_uses_late_cue_and_falls_back_for_early_only_term(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": "initial", "start": 10, "end": 12, "text": "开场介绍极点与零点，也提到例题。"},
        {"id": "closing", "start": 87, "end": 89, "text": "最后回顾极点和零点的关系。"},
    ], 100)
    timing = question_replay_window("老师最后说极点和零点有什么关系？", 100)
    turn = replay_assistant.ReplayTurn(database, {"lessons": [{"id": "101", "title": "根轨迹", "duration": 100}]},
                                       replay_window=timing)
    focused = turn.search_lesson("零点", read_matches=True)
    assert focused["searched_window"] == {"start": 80, "end": 100}
    assert [source["start"] for source in focused["replay_evidence"]] == [87]
    fallback = turn.search_lesson("例题", read_matches=True)
    assert "searched_window" not in fallback and fallback["replay_evidence"][0]["start"] == 10


def test_strict_time_reads_only_shown_ppt_and_preserves_original_screenshot_time(tmp_path):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    scope = replay_assistant.assistant_scopes(app.state.store, "alice", database)[1]
    with closing(writable_index(database)) as db, db:
        db.execute("UPDATE captures SET ocr='信号相位',chapter=1,slide=2,status='matched' WHERE lesson='101'")
        db.execute("INSERT INTO courseware_pages VALUES ('101',1,2,2,'信号相位',0,NULL)")
    turn = replay_assistant.ReplayTurn(database, scope, replay_window=ReplayTimeWindow(5, 8, True))
    assert "error" in turn.get_ppt_at("101", 1)
    source, = turn.get_ppt_at("101", 6)["replay_evidence"]
    assert source["start"] == 5 and source["screenshot_time"] == 0
    slide, = turn.get_slide("101", 1, 2)["replay_evidence"]
    assert slide["start"] == 5
    assert "error" in turn.get_lesson_outline("101")


def test_timed_ppt_selection_distinguishes_exact_and_comparison_screenshots(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [{"id": "s1", "start": 30, "end": 33, "text": "这是下一张幻灯片。"}],
                  55, cached_captures=(
                      Capture(1, (10,), "第一张课件的文字"),
                      Capture(2, (30,), "第二张课件的文字"),
                      Capture(3, (40,), "同秒截图之一"),
                      Capture(4, (40,), "同秒截图之二"),
                  ))
    scope = {"lessons": [{"id": "101", "title": "课件", "duration": 55}]}
    turn = replay_assistant.ReplayTurn(database, scope, replay_window=ReplayTimeWindow(15, 45, True))
    exact, = turn.get_ppt_at("101", 30)["replay_evidence"]
    assert (exact["screenshot_page"], exact["screenshot_time"], exact["end"], exact["nearby"]) == (2, 30, 40, False)

    current, previous = turn.get_ppt_at("101", 31, include_previous=True)["replay_evidence"]
    assert current == exact
    assert (previous["start"], previous["screenshot_time"], previous["end"], previous["nearby"]) == (15, 10, 30, True)
    assert turn.get_ppt_at("101", 41) == {"error": "指定时间暂无可读取的 PPT 截图文字"}

    untimed = replay_assistant.ReplayTurn(database, scope)
    assert [item["screenshot_page"] for item in untimed.get_ppt_at("101", 31)["replay_evidence"]] == [2, 1]
    assert [item["screenshot_page"] for item in
            untimed.get_ppt_at("101", 31, include_previous=False)["replay_evidence"]] == [2]


def test_specific_lesson_term_can_be_cited_in_first_model_response(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    source = "课上用图像环境感知流程来举例。"
    import_lesson(tmp_path / "replay-index.sqlite3", "101", [
        {"id": "s1", "start": 2, "end": 6, "text": source},
    ], 15)

    def script(step, name, request):
        assert step == 1
        prompt = json.loads(request["messages"][-1]["content"])
        starting = prompt["starting_evidence"]
        assert starting["query"] == "图像环境感知流程"
        evidence, = starting["replay_evidence"]
        assert evidence["text"] == source
        return name, {"sections": [{"text": source, "evidence_ids": [evidence["id"]]}], "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "图像环境感知流程是什么？"})
    assert result.status_code == 200, result.text
    assert len(requests) == 1 and result.json()["citations"]["E1"]["start"] == 2
    trace, = client.get("/api/assistant/diagnostics").json()["runs"]
    assert trace["requests"][0] == [{"id": "E1", "characters": len(source)}]


def test_paraphrase_returns_nearby_original_evidence_through_agent_api(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": "s1", "start": 2, "end": 6, "text": "车辆探测器采用埋在路里的感应线圈。"},
    ], 15)

    def script(step, name, request):
        user, = [json.loads(message["content"]) for message in request["messages"] if message["role"] == "user"]
        source, = user["starting_evidence"]["replay_evidence"]
        if step == 1:
            return "search_lesson", {"query": "埋在路里的车辆探测器", "read_matches": True}
        tool_result, = [json.loads(message["content"]) for message in request["messages"]
                        if message["role"] == "tool"]
        match, = tool_result["matches"]
        assert match["match"] == "related" and match["match_time"] == 2
        assert tool_result["replay_evidence"] == [] and tool_result["previously_read"] == [source["id"]]
        assert match["evidence_ids"] == [source["id"]] and source["text"].endswith("感应线圈。")
        return name, {"sections": [{"text": "课上讲的是感应线圈。", "evidence_ids": [source["id"]]}],
                      "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "埋在路里的车辆探测器是什么？"})
    assert result.status_code == 200, result.text
    assert len(requests) == 2 and result.json()["citations"]["E1"]["start"] == 2


def test_cross_lesson_search_distinguishes_related_from_full_matches(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    scope = {"lessons": [{"id": key, "title": key, "duration": 20} for key in ["a", "b"]]}
    for lesson, original in [("a", "车辆探测器采用埋在路里的感应线圈。"),
                             ("b", "埋在路里的车辆探测器需要保养。")]:
        import_lesson(database, lesson, [{"id": "s1", "start": 2, "end": 6, "text": original}], 20)
    turn = replay_assistant.ReplayTurn(database, scope)
    result = turn.search_lesson("埋在路里的车辆探测器", read_matches=True)
    assert [(hit["lesson_id"], hit["match"]) for hit in result["matches"]] == [
        ("b", "literal"), ("a", "related"),
    ]
    assert result["matched_lessons"] == 1 and result["related_lessons"] == 1
    assert {source["lesson_id"] for source in result["replay_evidence"]} == {"a", "b"}


def test_related_queries_reuse_chunk_terms_only_within_the_same_turn(tmp_path, monkeypatch):
    database = tmp_path / "replay-index.sqlite3"
    original = "车辆探测器采用埋在路里的感应线圈"
    import_lesson(database, "101", [{"id": "s1", "start": 2, "end": 6, "text": original}], 20)
    scope = {"lessons": [{"id": "101", "title": "交通信号", "duration": 20}]}
    queries = ["埋在路里的车辆探测器", "感应线圈检测车辆"]
    uncached = [replay_assistant.ReplayTurn(database, scope).search_lesson(query) for query in queries]
    compute = replay_assistant.search_grams
    processed = []

    def record_chunk(text):
        processed.append(text)
        return compute(text)

    monkeypatch.setattr(replay_assistant, "search_grams", record_chunk)
    turn = replay_assistant.ReplayTurn(database, scope)
    assert [turn.search_lesson(query) for query in queries] == uncached
    assert all(result["matches"][0]["match"] == "related" for result in uncached)
    assert len(processed) == 1 and original in processed[0]
    assert replay_assistant.ReplayTurn(database, scope).search_lesson(queries[1]) == uncached[1]
    assert len(processed) == 2


def test_related_match_reads_nearby_definition_within_requested_time(tmp_path):
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": "outside", "start": 32, "end": 33, "text": "之前讲的是其他方法。"},
        {"id": "term", "start": 41, "end": 42, "text": "接下来介绍绿波带。"},
        {"id": "related", "start": 49, "end": 51, "text": "沿路通过多个绿灯。"},
        {"id": "later", "start": 54, "end": 55, "text": "然后讲了一个街区的例子。"},
    ], 100)
    scope = {"lessons": [{"id": "101", "title": "交通信号", "duration": 100}]}
    turn = replay_assistant.ReplayTurn(database, scope, replay_window=ReplayTimeWindow(36, 53, True))
    result = turn.search_lesson("沿路连续通过绿灯", read_matches=True)
    hit, = result["matches"]
    assert hit["match"] == "related" and hit["match_time"] == 49
    sources = result["replay_evidence"]
    assert [item["text"] for item in sources] == ["接下来介绍绿波带。", "沿路通过多个绿灯。"]
    assert hit["evidence_ids"] == [item["id"] for item in sources]


def test_review_falls_back_to_relevant_excerpts_when_provider_fails(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)

    def script(step, output_name, request):
        if step <= 2:
            return "get_transcript", {"lesson_id": "101" if step == 1 else "103", "start": 0, "end": 8}
        return output_name, {"sections": [{"text": "有待核对的断言。", "evidence_ids": ["E2"]}], "insufficient": ""}

    install_model(monkeypatch, script=script, review_http_error=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "course:c1", "question": "对比第七周和第八周讲的内容。"})
    assert result.status_code == 200, result.text
    record = result.json()
    assert "未能完成出处核对" in record["answer"]["insufficient"]
    first = record["answer"]["sections"][0]
    assert first["text"] == record["citations"]["E2"]["text"]
    assert "有待核对的断言" not in result.text
    trace = app.state.store.get("alice", "replay_request", record["id"])
    assert trace["status"] == "partial"
    assert trace["model_requests"][-1]["phase"] == "review"
    assert trace["evidence_reviews"][-1]["status"] == "unavailable"
    assert trace["evidence_reviews"][-1]["http_status"] == 503


def test_detail_entry_overview_and_unindexed_lesson(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    requests = install_model(monkeypatch, outline=True)
    body = {"scope": "course:c1", "entry_lesson": "101", "question": "这节课主要讲了什么？"}
    result = client.post("/api/assistant", json=body).json()
    assert result["focus_lesson"] == result["entry_lesson"] == "101"
    assert [s["tool"] for s in result["steps"]] == ["outline"]
    assert client.post("/api/assistant", json={**body, "entry_lesson": "102"}).status_code == 400
    app.state.store.put("alice", "lesson", "missing", {"id": "missing", "course_id": "c1", "title": "待导入的一讲"})
    missing = client.post("/api/assistant", json={**body, "entry_lesson": "missing"}).json()
    assert "待导入的一讲" in missing["answer"]["insufficient"] and len(requests) == 1


def test_relative_lesson_uses_schedule_and_focus():
    from datetime import datetime

    catalog = [{"id": str(i), "date": date, "title": title} for i, (date, title) in enumerate([
        ("2026-11-28", "上周课"), ("2026-12-01T08:00:00+08:00", "早课"),
        ("2026-12-01T10:00:00+08:00", "晚课"), ("2026-12-03", "未来课")])]
    def resolve(question, **kw):
        return lesson_selection(question, catalog, [], asks_for_one=False,
                                current=datetime.fromisoformat("2026-12-01T09:00:00+08:00"), **kw)
    assert resolve("上节课讲了什么").lessons == (catalog[1],)
    assert resolve("上节课讲了什么", entry_lesson="1").lessons == (catalog[0],)
    assert "早课" in resolve("今天的课讲了什么").clarification
    assert resolve("今天的课全部讲了什么").lessons == tuple(catalog[1:3])
    assert resolve("昨天的课讲了什么").missing == ("昨天的课",)


def test_outline_includes_aligned_page_and_subtitle(tmp_path):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    with closing(writable_index(database)) as db, db:
        db.execute("UPDATE subtitles SET capture=6 WHERE lesson='101'")
        db.execute("UPDATE captures SET status='matched', chapter=1, slide=4 WHERE lesson='101' AND page=6")
        db.execute("INSERT INTO courseware_pages VALUES('101',1,4,4,?,0,NULL)", ("交叉口信号控制\n配时方法",))
        db.execute("DELETE FROM lesson_outlines WHERE lesson='101'")
    scope = replay_assistant.assistant_scopes(app.state.store, "alice", database)[1]
    outline = replay_assistant.ReplayTurn(database, scope).get_lesson_outline("101")
    assert outline["parts"][0]["page_heading"] == "交叉口信号控制"
    assert [(r["type"], r.get("slide")) for r in outline["replay_evidence"]] == [
        ("transcript", None), ("courseware", 4)]


def test_asr_short_term_uses_attested_vocabulary_without_changing_quote(tmp_path):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [
        {"id": str(i), "start": start, "end": start + 2, "text": text}
        for i, (start, text) in enumerate([(1, "画根轨迹"), (45, "根轨迹的规则"), (323, "为什么要画根轨柱")])
    ], 330)
    scope = replay_assistant.assistant_scopes(app.state.store, "alice", database)[1]
    turn = replay_assistant.ReplayTurn(database, scope)
    hit = turn.search_lesson("根轨迹", "101", read_matches=True, start=323, end=326)
    assert hit["matches"][0]["match"] == "related" and hit["matches"][0]["match_time"] == 323
    assert [r["text"] for r in hit["replay_evidence"]] == ["为什么要画根轨柱"]
    assert turn.search_lesson("根轨云", "101", start=323, end=326)["matches"] == []


@pytest.mark.parametrize("responses", [False, True])
@pytest.mark.parametrize("recover", [False, True])
def test_review_format_retry_uses_field_feedback(tmp_path, monkeypatch, responses, recover):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")
    invalid = {"unverified_sections": [{"section": "坏编号", "reason": "示例"}]}
    source = {"text": "交通信号用于组织车流。", "evidence_ids": ["E1"]}

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        if step == 2:
            return name, {"sections": [source], "insufficient": ""}
        assert name == "review_evidence"
        messages = request.get("input", request.get("messages"))
        prompt = json.loads(next(m["content"] for m in messages if m.get("role") == "user"))
        if step == 3:
            assert "format_feedback" not in prompt
            return name, invalid
        assert step == 4
        errors = prompt["format_feedback"]["errors"]
        assert any(e["field"].endswith("unverified_sections.0.section") for e in errors)
        return name, {} if recover else invalid

    requests = install_model(monkeypatch, script=script, script_reviews=True, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    result = client.post("/api/assistant", json={"scope": "lesson:101", "question": "请分别说明交通信号的用途。"})
    assert result.status_code == 200, result.text
    trace = app.state.store.get("alice", "replay_request", result.json()["id"])
    assert len(requests) == 4 and trace["status"] == ("completed" if recover else "partial")
    reviews = trace["evidence_reviews"]
    assert reviews[0]["status"] == "retrying" and "坏编号" not in json.dumps(reviews, ensure_ascii=False)
    assert reviews[-1]["status"] == ("verified" if recover else "unavailable")
    if not recover:
        assert reviews[-2]["status"] == "invalid_output" and reviews[-2]["attempt"] == 2
        assert "未能完成出处核对" in result.json()["answer"]["insufficient"]


def add_recorded_lesson(app, lesson_id="201", course="c1"):
    lesson = {"id": lesson_id, "course_id": course, "title": "第九周 · 根轨迹",
              "course_name": "自动控制原理", "has_recording": True}
    app.state.store.put("alice", "lesson", lesson_id, lesson)
    return lesson


def test_missing_materials_approval_resumes_original_question(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    store = app.state.store
    store.put("alice", "course", "c3", {"id": "c3", "name": "自动控制原理"})
    lesson = add_recorded_lesson(app, course="c3")
    service = app.state.service
    fetched = []
    requests = install_model(monkeypatch, outline=True)

    def fetch(owner, identifier):
        fetched.append((owner, identifier))
        data = {"duration": 12, "segments": [{"id": "s1", "start": 1, "end": 4, "text": "交通信号用于组织车流。"}],
                "slides": [{"start": 1}]}
        service.index_replay_materials(owner, lesson, data)
        return data

    monkeypatch.setattr(service, "fetch_materials", fetch)
    monkeypatch.setattr(service, "_session", lambda owner: object())
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    question = {"scope": "course:c3", "question": "讲一下这门课的主要内容"}
    record = client.post("/api/assistant", json=question).json()
    assert record["course_overview"] and record["material_request"]["lessons"] == [
        {"id": "201", "title": lesson["title"], "missing": ["字幕", "PPT"]}]
    path = "/api/assistant/materials/" + record["id"]
    assert not requests and not fetched and not store.list("alice", "job")
    assert client.get(path).json()["material_request"]["status"] == "pending"
    app.state.auth.profile = {"owner": "bob"}
    assert client.get(path).status_code == 404
    assert client.post(path, json={"approve": True}).status_code == 400
    app.state.auth.profile = {"owner": "alice"}
    for _ in range(2):
        assert client.post(path, json={"approve": True}).json()["material_request"]["status"] == "fetching"
    job, = store.list("alice", "job")
    assert client.get(path).json()["material_request"]["status"] == "queued"
    service._execute("alice", job)
    saved = client.get(path).json()
    assert saved["id"] == record["id"] and saved["question"] == question["question"]
    assert "material_request" not in saved and saved["citations"] and saved["answer"]["sections"]
    assert fetched == [("alice", "201")] and len(store.list("alice", "replay_question")) == 1
    assert client.post(path, json={"approve": True}).json() == saved


def test_approval_continues_with_course_evidence_read_before_waiting(tmp_path, monkeypatch):
    app = seeded_app(tmp_path)
    lesson = add_recorded_lesson(app)
    store, service = app.state.store, app.state.service

    def before_approval(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        return "request_course_materials", {"lesson_ids": ["201"]}

    def fetch(owner, identifier):
        assert identifier == lesson["id"]
        data = {"duration": 15, "segments": [
            {"id": "s1", "start": 1, "end": 4, "text": "根轨迹用于描述增益变化时闭环极点的移动。"},
        ], "slides": [{"start": 1}]}
        service.index_replay_materials(owner, lesson, data)
        return data

    install_model(monkeypatch, script=before_approval)
    monkeypatch.setattr(service, "fetch_materials", fetch)
    monkeypatch.setattr(service, "_session", lambda owner: object())
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "course:c1", "question": "为什么要画根轨迹？"})
    assert response.status_code == 200, response.text
    identifier = response.json()["id"]
    assert store.get("alice", "replay_checkpoint", identifier)["evidence"][0]["lesson_id"] == "101"
    path = "/api/assistant/materials/" + identifier
    assert client.post(path, json={"approve": True}).status_code == 200

    def after_approval(step, name, request):
        if step == 1:
            prompt = json.loads(next(item["content"] for item in request["messages"] if item["role"] == "user"))
            assert prompt["resumed_evidence"][0]["lesson_id"] == "101"
            return "get_transcript", {"lesson_id": "201", "start": 0, "end": 5}
        return name, {"sections": [{"text": "根轨迹描述增益变化时闭环极点的移动。", "evidence_ids": ["E2"]}],
                      "insufficient": ""}

    install_model(monkeypatch, script=after_approval)
    job, = store.list("alice", "job")
    service._execute("alice", job)
    result = client.get(path).json()
    assert result["id"] == identifier and result["citations"]["E2"]["lesson_id"] == "201"
    assert store.get("alice", "replay_checkpoint", identifier) is None


@pytest.mark.parametrize("responses", [False, True])
def test_model_can_request_scoped_materials_and_user_can_decline(tmp_path, monkeypatch, responses):
    app = seeded_app(tmp_path)
    add_recorded_lesson(app)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")

    def script(step, output_name, request):
        assert "request_course_materials" in json.dumps(request["tools"])
        return "request_course_materials", {"lesson_ids": ["102" if step == 1 else "201"]}

    requests = install_model(monkeypatch, responses=responses, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "course:c1", "question": "为什么要画根轨迹？"})
    assert response.status_code == 200, response.text
    record = response.json()
    assert len(requests) == 2 and record["material_request"]["lessons"][0]["id"] == "201"
    path = "/api/assistant/materials/" + record["id"]
    assert client.post(path, json={"approve": False}).json()["material_request"]["status"] == "declined"
    assert client.post(path, json={"approve": True}).json()["material_request"]["status"] == "declined"
    assert not app.state.store.list("alice", "job")


@pytest.fixture
def enable_pi(monkeypatch):
    import shutil
    from pathlib import Path

    runtime = Path(__file__).resolve().parents[1] / "pi-runtime"
    if not shutil.which("node") or not (runtime / "node_modules/@earendil-works/pi-agent-core").exists():
        pytest.skip("Run npm ci --prefix pi-runtime to enable the Pi integration test")
    monkeypatch.setenv("BUAA_ASSISTANT_ENGINE", "pi")
    monkeypatch.delenv("BUAA_PI_NODE", raising=False)
    monkeypatch.delenv("BUAA_PI_NODE_MODE", raising=False)
    monkeypatch.delenv("BUAA_PI_WORKER", raising=False)


@pytest.mark.parametrize("responses,course_entry,review", [(False, False, False), (True, False, True), (False, True, False)])
def test_pi_validates_citations_and_reviews_when_requested(tmp_path, monkeypatch, enable_pi, responses, course_entry, review):
    app = seeded_app(tmp_path)
    if responses:
        app.state.model.configure("https://api.deepseek.com/v1", "deepseek-flash", "fixture-key")

    def script(step, name, request):
        messages = request.get("input", request.get("messages"))
        if course_entry and step == 1:
            return "use_detailed_sources", {}
        step -= int(course_entry)
        if step == 1:
            assert name == "submit_answer"
            return "search_lesson", {"query": "交通信号", "read_matches": True}
        if step == 2:
            return name, {"sections": [{"text": "不应公开的回答", "evidence_ids": ["E99"]}], "insufficient": ""}
        if step == 3:
            assert "只能引用本轮" in json.dumps(messages, ensure_ascii=False)
            return name, {
                "sections": [{"text": "交通信号用于组织车流。", "evidence_ids": ["E1"]}],
                "insufficient": "", "review_evidence": review,
            }
        if step == 4 and review:
            assert name == "review_evidence"
            assert "交通信号用于组织车流。" in json.dumps(messages, ensure_ascii=False)
            assert "不应公开的回答" not in json.dumps(messages, ensure_ascii=False)
            return name, {"unverified_sections": [{"section": 1, "reason": "请明确说明根据字幕。"}]}
        if step == 5 and review:
            assert "出处核对未通过" in json.dumps(messages, ensure_ascii=False)
            return name, {
                "sections": [{"text": "字幕提到交通信号用于组织车流。", "evidence_ids": ["E1"]}],
                "insufficient": "",
            }
        assert step == 6 and review and name == "review_evidence"
        return name, {"answer_complete": True}

    requests = install_model(monkeypatch, script=script, script_reviews=True, responses=responses)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    body = {"scope": "course:c1", "entry_lesson": "101"} if course_entry else {"scope": "lesson:101"}
    question = "交通信号起什么作用？请核对出处。" if review else "交通信号起什么作用？"
    response = client.post("/api/assistant", json={**body, "question": question})
    assert response.status_code == 200, response.text
    record = response.json()
    expected = "字幕提到交通信号用于组织车流。" if review else "交通信号用于组织车流。"
    assert record["answer"]["sections"][0]["text"] == expected
    assert "review_evidence" not in record["answer"]
    assert list(record["citations"]) == ["E1"]
    assert record["citations"]["E1"]["lesson_id"] == "101"
    assert record["steps"][0]["parameters"]["query"] == "交通信号"
    trace = app.state.store.get("alice", "replay_request", record["id"])
    assert trace["engine"] == "pi"
    phases = ["answer"] * (3 + int(course_entry)) + (["review", "answer", "review"] if review else [])
    assert [item["phase"] for item in trace["model_requests"]] == phases
    assert len(requests) == len(phases)


def test_pi_course_scope_keeps_the_entry_as_a_hint_for_cross_lesson_followup(tmp_path, monkeypatch, enable_pi):
    app = seeded_app(tmp_path)
    seed_other_lessons(app, tmp_path)
    app.state.store.put("alice", "platform_summary", "101", {"summary": "交通信号组织车流。"})
    app.state.store.put("alice", "platform_summary", "103", {"summary": "路口规划考虑行人过街。"})
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    body = {"scope": "course:c1", "entry_lesson": "101", "conversation": "a" * 36}
    def first_turn(step, name, request):
        if step == 1:
            return "use_detailed_sources", {}
        if step == 2:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        return name, {"sections": [{"text": "交通信号组织车流。", "evidence_ids": ["E1"]}], "insufficient": ""}

    install_model(monkeypatch, script=first_turn)
    first_question = "交通信号起什么作用？"
    initial = client.post("/api/assistant", json={**body, "question": first_question})
    assert initial.status_code == 200, initial.text
    followup = "别只看课末，概括整门课，再补充 00:12 的例子。"

    def script(step, name, request):
        messages = request["messages"]
        prompt, = [json.loads(item["content"]) for item in messages if item.get("role") == "user"]
        assert prompt["scope"]["type"] == "course" and prompt["scope"]["indexed_lessons"] == 2
        assert prompt["scope"]["unindexed_lessons"] == 1 and prompt["replay_window"] is None
        assert prompt["current_lesson"]["id"] == "101"
        assert prompt["question"] == replay_assistant.clean_text(followup)
        previous, = prompt["recent_turns"]
        assert previous["question"] == replay_assistant.clean_text(first_question)
        assert previous["references"][0]["lesson_id"] == "101"
        if step == 1:
            return "use_detailed_sources", {}
        if step == 2:
            return "get_course_outline", {}
        if step == 3:
            return "get_transcript", {"lesson_id": "103", "start": 0, "end": 5}
        if step == 4:
            sources = [source for item in messages if item.get("role") == "tool"
                       for source in json.loads(item["content"]).get("replay_evidence", [])]
            by_lesson = {source["lesson_id"]: source["id"] for source in sources}
            assert set(by_lesson) == {"101", "103"}
            return name, {"sections": [
                {"text": "课堂介绍了交通信号如何组织车流。", "evidence_ids": [by_lesson["101"]]},
                {"text": "路口规划要求为行人过街预留空间。", "evidence_ids": [by_lesson["103"]]},
            ], "insufficient": ""}

    install_model(monkeypatch, script=script)
    response = client.post("/api/assistant", json={**body, "question": followup})
    assert response.status_code == 200, response.text
    record = response.json()
    assert record["engine"] == "pi"
    assert {source["lesson_id"] for source in record["citations"].values()} == {"101", "103"}
    assert [step["tool"] for step in record["steps"]] == ["course_summaries", "transcript"]
    invalid = client.post("/api/assistant", json={**body, "entry_lesson": "102", "question": followup})
    assert invalid.status_code == 400


def test_pi_can_use_ppt_and_attachments_within_a_selected_replay_range(tmp_path, monkeypatch, enable_pi):
    app = seeded_app(tmp_path)
    with closing(writable_index(tmp_path / "replay-index.sqlite3")) as db, db:
        db.execute("UPDATE captures SET ocr='信号灯有不同相位。' WHERE lesson='101'")
    replay_range = {"start": 1, "end": 4}
    note = "复习笔记也记录了信号灯的相位。"

    def script(step, name, request):
        messages = request["messages"]
        prompt, = [json.loads(item["content"]) for item in messages if item.get("role") == "user"]
        assert prompt["scope"]["lesson"]["id"] == "101"
        assert prompt["replay_window"] == {**replay_range, "strict": True}
        if step == 1:
            assert prompt["attachments"] == [{"id": "A1", "name": "笔记.txt"}]
            assert note not in json.dumps(messages, ensure_ascii=False)
            return "get_ppt_at", {"lesson_id": "101", "time": 0}
        if step == 2:
            assert "指定的回放时间" in messages[-1]["content"]
            return "get_ppt_at", {"lesson_id": "101", "time": 2}
        if step == 3:
            return "read_attachment", {"attachment_id": "A1"}
        return name, {"sections": [
            {"text": "课件和笔记都提到了信号灯的相位。", "evidence_ids": ["E1", "E2"]},
        ], "insufficient": ""}

    install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={
        "scope": "lesson:101", "question": "结合这段 PPT 和笔记，说说它们讲了什么。",
        "replay_range": replay_range, "attachments": [{"name": "笔记.txt", "data": b64encode(note.encode()).decode()}],
    })
    assert response.status_code == 200, response.text
    record = response.json()
    assert record["engine"] == "pi" and record["replay_range"] == replay_range
    assert record["citations"]["E1"]["type"] == "ppt_ocr" and record["citations"]["E1"]["start"] == 1
    assert record["citations"]["E2"]["type"] == "attachment"


@pytest.mark.parametrize("oversized", [False, True])
def test_pi_course_overview_only_fetches_school_summaries_without_an_index(tmp_path, monkeypatch, enable_pi, oversized):
    app = seeded_app(tmp_path)
    store = app.state.store
    store.put("alice", "course", "summary-course", {"id": "summary-course", "name": "控制工程"})
    for i in range(10, 1, -1):
        store.put("alice", "lesson", str(i), {
            "id": str(i), "course_id": "summary-course", "has_recording": True,
            "recording_course_id": "demo", "title": f"课次 {i}", "date": f"2026-11-{i:02}",
        })
    calls = []

    class SchoolSession:
        owner = "alice"

        def establish_recording(self, course):
            assert course["id"] == "summary-course"

        def classroom(self, path, params, *, timeout):
            calls.append((path, params["sub_id"]))
            if path.endswith("get-sub-info"):
                return {"code": 0, "data": {"resource_guid": "fixture", "duration": 3600}}
            assert path.endswith("intelligent-summary/detail")
            lesson_id = params["sub_id"]
            groups = [] if lesson_id == "10" else [
                {"type": "Summarization", "content": f"课次 {lesson_id} 的学校摘要。"},
                {"type": "Keywords", "content": ["仅存到本地的关键词"]},
                {"type": "AutoChapters", "content": [
                    {"start": 1000, "end": 3000, "headline": "分段", "summary": "本轮不该读的分段"},
                ]},
            ]
            return {"success": True, "result": {"code": 200, "data": groups}}

    monkeypatch.setattr(app.state.service, "_session", lambda owner: SchoolSession())
    store.put("alice", "platform_summary", "2", {"summary": "课次 2 的已缓存摘要。"})

    def script(step, name, request):
        messages = request["messages"]
        if step == 1:
            assert [tool["function"]["name"] for tool in request["tools"]] == [
                "get_course_outline", "use_detailed_sources", "submit_answer",
            ]
            return "get_course_outline", {}
        assert [tool["function"]["name"] for tool in request["tools"]] == ["get_course_outline", "submit_answer"]
        result = json.loads(messages[-1]["content"])
        assert "本轮不该读的分段" not in json.dumps(messages, ensure_ascii=False)
        assert "仅存到本地的关键词" not in json.dumps(messages, ensure_ascii=False)
        if step == 2:
            assert result["next_offset"] == 8
            assert [row["id"] for row in result["lessons"]] == list(map(str, range(2, 10)))
            return "get_course_outline", {"offset": 8}
        if step == 3:
            assert result["next_offset"] is None and result["lessons"][0]["summary_missing"]
            if oversized:
                return name, {"sections": [
                    {"text": "详细展开。" * 80, "evidence_ids": ["E1"]},
                ], "insufficient": ""}
        else:
            assert oversized and "320 字" in result["error"]
        return name, {"sections": [
            {"text": "按课次组织的课程概览。", "evidence_ids": ["E1", "E8"]},
        ], "insufficient": ""}

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "course:summary-course", "question": "这门课讲了什么？"})
    assert response.status_code == 200, response.text
    record = response.json()
    assert len(requests) == 3 + oversized and record["engine"] == "pi"
    assert record["progress"]["model_requests"] == len(requests) and record["progress"]["review_requests"] == 0
    assert record["answer"]["sections"][0]["text"] == "按课次组织的课程概览。"
    assert [step["tool"] for step in record["steps"]] == ["course_summaries", "course_summaries"]
    assert record["summary_coverage"] == {"read": 8, "total": 9, "login_required": False}
    assert record["progress"]["status"] == "partial"
    assert record["citations"]["E8"]["lesson"] == "课次 9"
    assert [row["id"] for row in record["course_summaries"]] == list(map(str, range(2, 11)))
    assert record["course_summaries"][0]["summary"] == "课次 2 的已缓存摘要。"
    assert record["course_summaries"][-1]["summary"] is None
    assert client.get("/api/assistant").json()["history"][0]["course_summaries"] == record["course_summaries"]
    assert all(source["type"] == "platform_summary" for source in record["citations"].values())
    assert [key for path, key in calls if path.endswith("/detail")] == list(map(str, range(3, 11)))
    assert store.get("alice", "platform_summary", "9")["chapters"][0]["summary"] == "本轮不该读的分段"
    assert not store.get("bob", "platform_summary", "9")


@pytest.mark.parametrize("needs_login", [True, False])
def test_pi_empty_course_summaries_stop_without_a_model_explanation(tmp_path, monkeypatch, enable_pi, needs_login):
    app = seeded_app(tmp_path)
    store = app.state.store
    lesson = store.get("alice", "lesson", "101")
    store.put("alice", "lesson", "101", {**lesson, "has_recording": True})
    if not needs_login:
        class SessionWithoutSummary:
            owner = "alice"

            def establish_recording(self, course):
                pass

            def classroom(self, path, params, *, timeout):
                if path.endswith("get-sub-info"):
                    return {"code": 0, "data": {"resource_guid": "fixture", "duration": 15}}
                return {"success": True, "result": {"code": 200, "data": []}}

        lesson = store.get("alice", "lesson", "101")
        store.put("alice", "lesson", "101", {**lesson, "recording_course_id": "c1"})
        monkeypatch.setattr(app.state.service, "_session", lambda owner: SessionWithoutSummary())

    requests = install_model(monkeypatch, script=lambda *_: ("get_course_outline", {}), script_reviews=True)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "course:c1", "question": "这门课讲了什么"})
    assert response.status_code == 200, response.text
    record = response.json()
    assert record["summary_coverage"] == {"read": 0, "total": 1, "login_required": needs_login}
    assert record["answer"] == {"sections": [], "insufficient": ""}
    assert ("登录" in record["coverage_notice"]) is needs_login
    assert record["progress"]["model_requests"] == len(requests) == 1


def test_pi_can_display_the_complete_school_timeline(tmp_path, monkeypatch, enable_pi):
    app = seeded_app(tmp_path)
    database = tmp_path / "replay-index.sqlite3"
    import_lesson(database, "101", [{"id": "cue", "start": 1, "end": 4, "text": "课堂原始字幕。"}], 6000)
    store = app.state.store
    store.put("alice", "materials", "101", {"platform_chapters": [
        {"start": 100 * i, "end": 100 * i + 20, "title": f"第{i + 1}段", "summary": f"内容{i + 1}。"}
        for i in range(28)
    ]})
    requests = install_model(monkeypatch, script=lambda step, *_: (
        ("use_detailed_sources", {}) if step == 1 else ("show_platform_timeline", {"lesson_id": "101"})
    ))
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={
        "scope": "course:c1", "entry_lesson": "101", "question": "查看学校的段落总结",
    })
    assert response.status_code == 200, response.text
    record = response.json()
    assert record["engine"] == "pi"
    assert len(requests) == 2
    assert len(record["lesson_sections"]) == len(record["answer"]["sections"]) == 28
    assert record["citations"]["E28"]["start"] == 2700


def test_pi_practice_tool_controls_hidden_answers(tmp_path, monkeypatch, enable_pi):
    app = seeded_app(tmp_path)
    solution = "交通信号用于组织车流。"

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "101", "start": 0, "end": 5}
        return "submit_practice", {
            "sections": [{"question": "交通信号有什么作用？", "answer": solution, "evidence_ids": ["E1"]}],
            "insufficient": "", "hide_answers": True,
        }

    requests = install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    body = {"scope": "lesson:101", "conversation": "b" * 36}
    quiz = client.post("/api/assistant", json={**body, "question": "考我一下，答案下一轮揭晓。"})
    assert quiz.status_code == 200, quiz.text
    assert quiz.json()["practice_answers_hidden"] and not quiz.json()["citations"]
    assert solution not in quiz.text and quiz.json()["engine"] == "pi"
    revealed = client.post("/api/assistant", json={**body, "question": "显示答案"})
    assert revealed.status_code == 200, revealed.text
    assert solution in revealed.json()["answer"]["sections"][0]["text"] and len(requests) == 2


def test_pi_background_run_can_cancel_during_a_provider_request(tmp_path, monkeypatch, enable_pi):
    app = seeded_app(tmp_path)
    install_model(monkeypatch, stall_after_evidence=True)
    body = {"scope": "lesson:101", "question": "交通信号的作用是什么？", "request_id": "f" * 32}
    path = "/api/assistant/runs/" + body["request_id"]
    with TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"}) as client:
        assert client.post("/api/assistant/runs", json=body).status_code == 202
        wait_for_assistant_run(client, path, lambda run: run.get("progress", {}).get("model_requests") == 3)
        client.post(path + "/cancel").raise_for_status()
        cancelled = wait_for_assistant_run(client, path, lambda run: run["status"] == "cancelled")
        assert "result" not in cancelled
    trace = app.state.store.get("alice", "replay_request", body["request_id"])
    assert trace["engine"] == "pi" and trace["status"] == "cancelled"


def test_pi_worker_exit_reports_an_error_without_running_the_old_engine(tmp_path, monkeypatch):
    import shutil

    if not shutil.which("node"):
        pytest.skip("Node is required to exercise worker exit")
    app = seeded_app(tmp_path)
    worker = tmp_path / "exit.mjs"
    worker.write_text("process.exit(1);\n")
    monkeypatch.setenv("BUAA_PI_WORKER", str(worker))
    monkeypatch.setenv("BUAA_ASSISTANT_ENGINE", "pi")
    requests = install_model(monkeypatch)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    response = client.post("/api/assistant", json={"scope": "lesson:101", "question": "交通信号起什么作用？"})
    assert response.status_code == 400 and "Pi" in response.json()["detail"]
    assert requests == []
