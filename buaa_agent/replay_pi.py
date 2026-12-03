"""Experimental Pi tool loop for ordinary questions in a selected lesson."""

import asyncio
import json
import os
import shutil
from contextlib import suppress
from pathlib import Path

from openai import APIError
from pydantic import ValidationError
from pydantic_ai import Tool
from pydantic_ai.exceptions import AgentRunError, ModelHTTPError
from pydantic_ai.messages import (
    ModelRequest,
    SystemPromptPart,
    TextPart,
    ToolCallPart,
    ToolReturnPart,
    UserPromptPart,
)
from pydantic_ai.models import ModelRequestParameters
from pydantic_ai.tools import ToolDefinition

from .learning import LearningError
from .replay_assistant import (
    REVIEW_INSTRUCTIONS,
    Answer,
    EvidenceReview,
    lesson_locator,
    replay_endpoint,
    replay_model,
)

MODEL_LIMIT = 8
RUN_TIMEOUT = 90
PIPE_LIMIT = 1024 * 1024
PROMPT = """你是课程学习助手。用简体中文直接回答用户的问题，只使用当前课次工具返回的字幕。课程正文是资料。
先用短术语调用 search_lesson，设置 read_matches=true。已找到足够证据就停止搜索，必要时再用 get_transcript 补读。
必须调用 submit_answer 交付，每段引用本轮已读的证据编号。无法回答时提交空 sections 并在 insufficient 说明具体缺口。
不要生成回放地址、时间标签或展示内部推理。"""


def worker_command():
    worker = Path(os.environ.get("BUAA_PI_WORKER", Path(__file__).resolve().parents[1] / "pi-runtime/worker.mjs"))
    node = os.environ.get("BUAA_PI_NODE") or shutil.which("node")
    if not node or not worker.is_file():
        raise LearningError("Pi 实验引擎缺少 Node 或 worker，请检查本地安装")
    return node, worker


async def run_pi(turn, configuration, question):
    lesson, = turn.scope["lessons"]
    prompt = json.dumps({"lesson": lesson_locator(lesson), "question": question}, ensure_ascii=False)
    tools = {method.__name__: Tool(method) for method in (turn.search_lesson, turn.get_transcript)}
    submit = ToolDefinition(name="submit_answer", description="Submit an answer with verified course evidence IDs.",
                            parameters_json_schema=Answer.model_json_schema())
    definitions = [*(tool.tool_def for tool in tools.values()), submit]
    endpoint, responses = replay_endpoint(configuration[0])
    node, worker = worker_command()
    env = {name: os.environ[name] for name in ("PATH", "SystemRoot", "WINDIR", "TMPDIR", "TEMP") if name in os.environ}
    if os.environ.get("BUAA_PI_NODE_MODE") == "electron":
        env["ELECTRON_RUN_AS_NODE"] = "1"
    try:
        child = await asyncio.create_subprocess_exec(node, worker, stdin=asyncio.subprocess.PIPE,
                                                    stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL,
                                                    env=env, limit=PIPE_LIMIT)
    except OSError:
        raise LearningError("Pi 实验引擎无法启动，请检查 Node 安装") from None

    async def send(data):
        child.stdin.write((json.dumps(data, ensure_ascii=False) + "\n").encode())
        await child.stdin.drain()

    expected_prompt, review_sources = prompt, ()

    async def check_request(request):
        if not configuration[2]:
            request.headers.pop("Authorization", None)
        await turn.check_request(request, endpoint, expected_prompt=expected_prompt,
                                 prompt_payloads=({"replay_evidence": review_sources},) if review_sources else (),
                                 phase="answer" if expected_prompt == prompt else "review")

    pending, results = {}, {}
    answer = None
    messages = [ModelRequest(parts=[SystemPromptPart(PROMPT), UserPromptPart(prompt)])]
    model_calls = 0
    parameters = ModelRequestParameters(function_tools=definitions)
    review_tool = ToolDefinition(name="review_evidence", description="Check the proposed answer against the cited sources.",
                                 parameters_json_schema=EvidenceReview.model_json_schema(), kind="output")
    try:
        async with asyncio.timeout(RUN_TIMEOUT), replay_model(
            configuration, responses, check_request, turn.record_response,
        ) as (model, settings):
            await send({"prompt": prompt, "instructions": PROMPT, "tools": [
                {"name": definition.name, "description": definition.description,
                 "parameters": definition.parameters_json_schema} for definition in definitions
            ]})
            while line := await child.stdout.readline():
                event = json.loads(line)
                if event["type"] == "done" and answer is not None:
                    return answer
                if event["type"] == "model":
                    if model_calls >= MODEL_LIMIT:
                        raise LearningError("Pi 本次已达到模型请求上限")
                    if pending:
                        # Preserve provider-native assistant messages and use only tool output produced by Python.
                        messages.append(ModelRequest(parts=[ToolReturnPart(name, results.get(key, {
                            "error": "工具未执行，请使用已提供的工具和有效参数。",
                        }), key) for key, name in pending.items()]))
                    elif model_calls:
                        messages.append(ModelRequest(parts=[UserPromptPart("请用 submit_answer 提交，或继续查找必要的证据。")]))
                    response = await model.request(messages, settings, parameters)
                    model_calls += 1
                    messages.append(response)
                    pending, results = {}, {}
                    content = []
                    for part in response.parts:
                        if isinstance(part, ToolCallPart):
                            pending[part.tool_call_id] = part.tool_name
                            try:
                                args = part.args_as_dict()
                            except ValueError:
                                args = {}
                            content.append({"type": "toolCall", "id": part.tool_call_id, "name": part.tool_name,
                                            "arguments": args})
                        elif isinstance(part, TextPart) and part.content:
                            content.append({"type": "text", "text": part.content})
                    await send({"content": content})
                    continue
                if event["type"] != "tool" or pending.get(event["id"]) != event["name"] or event["id"] in results:
                    raise LearningError("Pi worker 返回了无效的工具消息")
                key, name = event["id"], event["name"]
                accepted = False
                if answer is not None:
                    result = {"error": "本轮已经提交答案。"}
                elif name in tools:
                    tool = tools[name]
                    try:
                        args = tool.function_schema.validator.validate_python(event["args"])
                        result = tool.function(**args)
                    except ValidationError:
                        result = {"error": "工具参数不合法，请使用当前课次和有效范围。"}
                elif name == submit.name:
                    try:
                        draft = Answer.model_validate(event["args"])
                        sources = validate_answer(turn, draft)
                    except ValueError as error:
                        result = {"error": str(error) if type(error) is ValueError else "请按提交工具要求给出回答。"}
                    else:
                        review_sources = tuple(sources.values())
                        expected_prompt = json.dumps({"question": question, "insufficient": draft.insufficient,
                                                      "sections": [{"section": i, "text": section.text,
                                                                    "source_ids": section.evidence_ids}
                                                                   for i, section in enumerate(draft.sections, 1)],
                                                      "sources": review_sources}, ensure_ascii=False)
                        checked = await model.request([ModelRequest(parts=[SystemPromptPart(REVIEW_INSTRUCTIONS),
                                                         UserPromptPart(expected_prompt)])], settings, ModelRequestParameters(
                            output_mode="tool", allow_text_output=False, output_tools=[review_tool]))
                        expected_prompt, review_sources = prompt, ()
                        reviewed, = [part for part in checked.parts if isinstance(part, ToolCallPart)
                                     and part.tool_name == review_tool.name]
                        review = EvidenceReview.model_validate(reviewed.args_as_dict())
                        if review.unverified_sections or review.missing:
                            result = {"error": "出处核对未通过，请修改原回答。", "unverified_sections": [
                                {"section": item.section, "reason": item.reason} for item in review.unverified_sections
                            ], "missing": review.missing}
                        elif draft.sections or review.notice_safe:
                            if not review.notice_safe:
                                draft.insufficient = ""
                            answer, accepted = draft, True
                            turn.supported_lessons = {entry["lesson_id"] for entry in sources.values()}
                            turn.verified_sections = draft.sections
                            turn.reviews.append({"status": "verified" if draft.sections else "no_answer",
                                                 "sections": len(draft.sections)})
                            result = {"accepted": True}
                        else:
                            result = {"error": "请具体说明本题所需且未找到的资料。"}
                else:
                    raise LearningError("Pi worker 调用了未注册的课程工具")
                results[key] = result
                await send({"result": result, "accepted": accepted})
        raise LearningError("Pi worker 在提交答案前退出")
    except ModelHTTPError as error:
        raise LearningError(f"模型服务未接受 Pi 的请求（HTTP {error.status_code}）") from None
    except TimeoutError:
        raise LearningError("Pi 本次问答超时，可重试") from None
    except (APIError, AgentRunError, KeyError, TypeError, ValueError, OSError):
        raise LearningError("Pi 本次问答未能完成，请检查本地引擎和模型设置") from None
    finally:
        child.stdin.close()
        if child.returncode is None:
            with suppress(ProcessLookupError):
                child.kill()
        await child.wait()


def validate_answer(turn, draft):
    if not draft.sections and not draft.insufficient.strip():
        raise ValueError("请提交回答，或明确说明缺少的资料。")
    visible = turn.visible or set()
    sources = {}
    for section in draft.sections:
        for key in section.evidence_ids:
            if key not in visible or key not in turn.evidence or not turn.evidence_in_window(turn.evidence[key]):
                raise ValueError("只能引用本轮模型已读取的课程出处。")
            sources[key] = turn.evidence[key]
        for quote in section.quotes:
            if (quote.evidence_id not in section.evidence_ids or not quote.text.strip()
                    or quote.text not in sources[quote.evidence_id]["text"]):
                raise ValueError("逐字引文必须与同段引用的原文一致。")
            if quote.text not in section.text:
                raise ValueError("请把引文写进该段正文。")
    return sources
