import pytest

from buaa_agent.learning import (
    Assignment,
    LearningError,
    Point,
    analyze,
    batches,
    grounded_points,
    task_records,
)
from buaa_agent.materials import coverage, load_materials, parse_segments
from buaa_agent.portal import PortalError


def chapter_payload(summary="摘要", **kwargs):
    return {"summary": summary, "topics": [{"title": "概念", "summary": summary,
                                            "start_id": "s0"}], "covered_until_id": "s0", **kwargs}


def test_coverage_merges_overlaps_and_reports_real_gaps():
    segments = [{"start": 0, "end": 30}, {"start": 20, "end": 50}, {"start": 110, "end": 120}]
    result = coverage(segments, 180)
    assert result["seconds"] == 60
    assert result["gaps"] == [{"start": 50, "end": 110}, {"start": 120, "end": 180}]


def test_missing_or_invalid_asr_does_not_become_a_fake_transcript():
    assert parse_segments({"code": 0, "list": []}) == []
    result = parse_segments({"code": 0, "list": [{"all_content": [
        {"BeginSec": 10, "EndSec": 4, "Text": "bad"},
        {"BeginSec": 0, "EndSec": 3, "Text": "-"},
        {"BeginSec": 4, "EndSec": 10, "Text": "A valid sentence"},
    ]}]})
    assert len(result) == 1
    assert result[0]["text"] == "A valid sentence"


@pytest.mark.parametrize("unavailable", [False, True])
def test_materials_fetch_school_chapters_as_optional_timed_data(unavailable):
    class Session:
        def classroom(self, path, params, host=None, *, timeout=None):
            if path.endswith("get-sub-info"):
                return {"code": 0, "data": {"resource_guid": "fixture", "duration": 200}}
            if path.endswith("search-trans-result"):
                return {"code": 0, "list": [{"all_content": [
                    {"BeginSec": 1, "EndSec": 3, "Text": "课堂字幕。"},
                ]}]}
            if path.endswith("search-ppt"):
                return {"code": 0, "list": [], "total": 0}
            assert path == "/courseapi/v2/intelligent-summary/detail"
            assert params == {"sub_id": "101", "resource_guid": "fixture"} and timeout == 5
            if unavailable:
                raise PortalError("暂时无法读取学校的智能摘要")
            return {"success": True, "result": {"code": 200, "data": [
                {"type": "Asr", "content": []},
                {"type": "Summarization", "content": "整讲主要讲了交通信号。"},
                {"type": "Keywords", "content": ["交通信号", "相位", "相位"]},
                {"type": "QA", "content": [
                    {"start": 436_000, "end": 0, "question": "不在本讲范围？", "answer": "忽略。"},
                    {"start": 2_000, "end": 0, "question": "信号起什么作用？", "answer": "组织车流。"},
                ]},
                {"type": "AutoChapters", "content": [
                    {"start": 141_000, "end": 219_000, "headline": "第二个主题", "summary": "第二段摘要。"},
                    {"start": 2_000, "end": 8_500, "headline": "第一个主题", "summary": "第一段摘要。"},
                    {"start": 2_000, "end": 8_500, "headline": "重复主题", "summary": "重复摘要。"},
                    {"start": 10_000, "end": 9_000, "headline": "无效范围", "summary": "忽略。"},
                    {"start": 10_000, "end": 12_000, "headline": "  ", "summary": "忽略。"},
                ]},
            ]}}

    material = load_materials(Session(), {"id": "101", "recording_course_id": "c1"})
    assert material["segments"] == [{"id": "s0", "start": 1.0, "end": 3.0, "text": "课堂字幕。"}]
    if unavailable:
        assert "platform_chapters" not in material
    else:
        assert material["platform_chapters"] == [
            {"start": 2, "end": 8.5, "title": "第一个主题", "summary": "第一段摘要。"},
            {"start": 141, "end": 200, "title": "第二个主题", "summary": "第二段摘要。"},
        ]
        assert material["platform_summary"] == {
            "summary": "整讲主要讲了交通信号。", "keywords": ["交通信号", "相位"],
            "chapters": material["platform_chapters"],
            "review": [{"start": 2, "question": "信号起什么作用？", "answer": "组织车流。"}],
        }


def test_all_segments_are_analyzed_without_truncating_the_lesson():
    segments = [{"id": f"s{i}", "start": i, "end": i+1, "text": "word "*500}
                for i in range(20)]
    chunks = batches(segments, 4000)
    assert [row["id"] for chunk in chunks for row in chunk] == [f"s{i}" for i in range(20)]


def test_hallucinated_source_rejects_entire_finding():
    with pytest.raises(LearningError):
        grounded_points([Point(text="invented", evidence_ids=["s0", "s999"])],
                        {"s0": {"text": "Actual source"}})


def test_unsubstantiated_deadline_is_removed():
    finding = Assignment(text="Prepare a report", evidence_ids=["s0"],
                         deadline="Friday", deadline_quote="Submit by Friday")
    rows = grounded_points([finding], {"s0": {"text": "Prepare a report for discussion."}})
    assert rows[0]["deadline"] == "未说明"
    assert rows[0]["verification"] == "待核验"


def test_verbatim_deadline_is_retained_but_still_needs_verification():
    finding = Assignment(text="Prepare a report", evidence_ids=["s0"],
                         deadline="Friday", deadline_quote="Submit by Friday")
    rows = grounded_points([finding], {"s0": {"text": "Submit by Friday in the portal."}})
    assert rows[0]["deadline"] == "Friday"
    assert rows[0]["verification"] == "待核验"


def test_real_but_unrelated_quote_cannot_support_an_invented_deadline():
    finding = Assignment(text="Prepare a report", evidence_ids=["s0"],
                         deadline="Friday", deadline_quote="Prepare a report")
    rows = grounded_points([finding], {"s0": {"text": "Prepare a report for discussion."}})
    assert rows[0]["deadline"] == "未说明"


def test_completed_task_survives_reanalysis():
    result = {"lesson_id": "1001", "course_id": "demo", "course_name": "示例课程",
              "lesson_title": "第一课", "assignments": [{"text": "Read chapter 2"}]}
    task = task_records(result, {})[0]
    task["done"] = True
    assert task_records(result, {task["id"]: task})[0]["done"] is True


def test_analysis_does_not_publish_partial_output_when_late_chunk_fails():
    class FakeModel:
        count = 0
        def public(self): return {"model": "fixture"}
        def complete(self, *_, **kwargs):
            self.count += 1
            if self.count == 2:
                raise LearningError("provider failed")
            return chapter_payload(knowledge_points=[{"text": "概念", "evidence_ids": ["s0"]}])

    rows = [{"id": f"s{i}", "start": i, "end": i+1, "text": "x"*6000} for i in range(3)]
    lesson = {"id": "1001", "course_id": "demo", "course_name": "示例", "title": "第一课"}
    materials = {"segments": rows, "digest": "abc", "limitations": [], "coverage": {}}
    with pytest.raises(LearningError, match="provider failed"):
        analyze(FakeModel(), lesson, materials)


def analysis_fixture():
    lesson = {"id": "1001", "course_id": "demo", "course_name": "示例", "title": "第一课"}
    material = {"segments": [{"id": "s0", "start": 0, "end": 5, "text": "概念与例子"}],
                "digest": "fixture", "limitations": [], "coverage": {}}
    return lesson, material


def test_bad_structure_is_retried_with_schema_without_leaking_values():
    class FakeModel:
        prompts = []
        def public(self): return {"model": "fixture"}
        def complete(self, system, prompt, *, output_model=None):
            self.prompts.append(prompt)
            assert '"$defs"' in system
            if len(self.prompts) == 1:
                return {"summary": "摘要", "knowledge_points": [{"text": "private value"}]}
            return chapter_payload(knowledge_points=[{"text": "概念", "evidence_ids": ["s0"]}])
    model = FakeModel()
    progress = []
    result = analyze(model, *analysis_fixture(), progress.append)
    assert len(model.prompts) == 2
    assert "knowledge_points.0.evidence_ids" in model.prompts[1]
    assert "private value" not in model.prompts[1]
    assert result["knowledge_points"][0]["evidence_ids"] == ["s0"]
    assert progress[-2]["progress"] == {"completed": 1, "total": 1, "stage": "课堂文本分析"}
    assert progress[-1]["stage"] == "整理课堂时间轴"


def test_repeated_invalid_output_reports_chunk_and_field():
    class FakeModel:
        count = 0
        def public(self): return {"model": "fixture"}
        def complete(self, *_, **kwargs):
            self.count += 1
            return {"summary": {"private": "value"}}
    model = FakeModel()
    with pytest.raises(LearningError, match=r"第 1/1 段.*重试2次.*summary.*string_type") as error:
        analyze(model, *analysis_fixture())
    assert model.count == 3
    assert "private" not in str(error.value)


def test_invented_citations_are_retried_and_never_published():
    class FakeModel:
        count = 0
        def public(self): return {"model": "fixture"}
        def complete(self, *_, **kwargs):
            self.count += 1
            return {"summary": "摘要", "notices": [{"text": "事项", "evidence_ids": ["s999"]}]}
    model = FakeModel()
    with pytest.raises(LearningError, match="evidence_ids"):
        analyze(model, *analysis_fixture())
    assert model.count == 3


def test_invalid_json_can_be_retried_but_transport_errors_are_not():
    class FakeModel:
        count = 0
        def public(self): return {"model": "fixture"}
        def complete(self, *_, **kwargs):
            self.count += 1
            if self.count == 1:
                raise LearningError("模型返回的内容不是有效 JSON")
            return chapter_payload()
    model = FakeModel()
    assert analyze(model, *analysis_fixture())["sections"][0]["summary"] == "摘要"
    assert model.count == 2
