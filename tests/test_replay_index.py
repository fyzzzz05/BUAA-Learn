import json
import os
import sqlite3

import pytest
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
from reportlab.pdfgen.canvas import Canvas

from buaa_agent import replay_index
from buaa_agent.replay_alignment import (
    animation_groups,
    estimate_offset,
    match_captures,
    time_chunks,
    visit_windows,
)
from buaa_agent.replay_materials import Capture, CoursewarePage, exported_transcript


def segment(identifier, start, end, text):
    return {"id": identifier, "start": start, "end": end, "text": text}


def test_pipeline_keeps_original_and_reindexes_only_downstream(tmp_path, monkeypatch, capsys):
    database = tmp_path / "index.sqlite3"
    aliases = {"交桶": "jiaotong", "交通": "jiaotong", "自行车": "zixingche"}
    monkeypatch.setattr(
        replay_index, "word_converter", lambda: (lambda text: aliases.get(text, text), "fixture")
    )
    transcript = tmp_path / "source.txt"
    raw = "交通信号控制要考虑自行车。讲台联系方式 138-1234-5678 test@example.com\uf070"
    transcript.write_text(
        f"[00:00:02–00:00:07] {raw}\n[00:00:09–00:00:12] 课后内容\n",
        encoding="utf-8-sig",
    )
    args = ["--db", str(database), "import", "test", "--transcript", str(transcript),
            "--duration", "30"]
    replay_index.main(args)
    assert json.loads(capsys.readouterr().out)["subtitles"] == 2
    if os.name != "nt":
        assert not database.stat().st_mode & 0o077
    replay_index.main(args)
    with sqlite3.connect(database) as db:
        assert db.execute("SELECT count(*) FROM pipeline_runs").fetchone()[0] == 8
        original, corrected = db.execute(
            "SELECT original, corrected FROM subtitles WHERE id='s0'"
        ).fetchone()
        assert original == raw
        assert "test@example.com" not in corrected and "1234" not in corrected
        assert "\uf070" not in corrected
    for term in ("交通", "自行车", "交通信号控制"):
        assert replay_index.search(database, "test", term)[0]["match"] == "literal"
    assert replay_index.search(database, "test", "test@example.com 交通")[0]["source_types"] == [
        "transcript"
    ]
    assert replay_index.search(database, "test", "不存在") == []
    assert replay_index.indexed_lessons(database) == [
        {"id": "test", "duration": 30, "offset_status": "unverified"}
    ]
    # Use a short isolated segment to exercise the homophone fallback.
    replay_index.import_lesson(database, "pinyin", [segment("s0", 0, 1, "交通")], 3)
    assert replay_index.search(database, "pinyin", "交桶")[0]["match"] == "pinyin"
    assert replay_index.search(database, "other", "交通") == []
    glossary = tmp_path / "glossary.json"
    glossary.write_text('{"课后内容":"课后作业"}', encoding="utf-8")
    replay_index.main([*args, "--glossary", str(glossary)])
    with sqlite3.connect(database) as db:
        assert db.execute(
            "SELECT step FROM pipeline_runs WHERE lesson='test' ORDER BY id"
        ).fetchall() == [(f"S{i}",) for i in range(1, 9)] + [("S7",), ("S8",)]
        assert db.execute(
            "SELECT original, corrected FROM subtitles WHERE lesson='test' AND id='s1'"
        ).fetchone() == ("课后内容", "课后作业")
        assert db.execute("SELECT COUNT(*) FROM chunks").fetchone() == (2,)


def test_search_keeps_a_pinyin_hit_beside_literal_hits_in_the_same_lesson(tmp_path, monkeypatch):
    database = tmp_path / "index.sqlite3"
    monkeypatch.setattr(replay_index, "word_converter", lambda: (
        lambda text: text.replace("模型", "moxing").replace("模形", "moxing"), "fixture",
    ))
    replay_index.import_lesson(database, "test", [
        segment("1", 1, 3, "加速度模型用于预测前车位置"),
        segment("2", 31, 33, "加速度模型也用于计算过弯速度"),
        segment("3", 61, 63, "加速度模形用于预测横向位移"),
    ], 100, minimum=1, maximum=30)
    hits = replay_index.search(database, "test", "加速度模型", limit=2)
    assert [hit["match"] for hit in hits] == ["literal", "pinyin"]
    assert (hits[1]["start"], hits[1]["source_types"]) == (60, ["transcript"])
    assert replay_index.search(database, "test", "加速度模型", limit=1)[0]["match"] == "literal"
    first = replay_index.search(database, "test", "加速度模型", limit=1, offset=0)
    second = replay_index.search(database, "test", "加速度模型", limit=1, offset=1)
    third = replay_index.search(database, "test", "加速度模型", limit=1, offset=2)
    assert first + second + third == replay_index.search(database, "test", "加速度模型")


def test_related_search_preserves_pinyin_and_scopes_ranked_hits(tmp_path, monkeypatch):
    database = tmp_path / "index.sqlite3"
    monkeypatch.setattr(replay_index, "word_converter", lambda: (
        lambda text: text.replace("线圈", "xianquan").replace("线全", "xianquan"), "fixture",
    ))
    replay_index.import_lesson(database, "lesson", [
        segment("a", 3, 5, "路口排队需要优化信号配时"),
        segment("b", 33, 35, "车辆探测器采用埋在路里的感应线圈"),
        segment("c", 63, 65, "路边支架安装了车辆探测器"),
    ], 90, minimum=1, maximum=30)
    replay_index.import_lesson(database, "other", [
        segment("a", 3, 5, "埋在路里的车辆探测器"),
    ], 30)

    query = "埋在路里的车辆探测器"
    assert replay_index.search(database, "lesson", query) == []
    hits = replay_index.search(database, "lesson", query, related=True)
    assert [hit["start"] for hit in hits[:2]] == [30, 60]
    assert all(hit["lesson"] == "lesson" and hit["match"] == "related" for hit in hits)
    assert "探测器" in hits[0]["matched_terms"]
    assert replay_index.search(database, "lesson", query, limit=1, offset=1, related=True) == hits[1:2]
    assert [hit["start"] for hit in replay_index.search(
        database, "lesson", query, start=60, related=True,
    )] == [60]
    assert replay_index.search(database, "lesson", "线全", related=True)[0]["match"] == "pinyin"
    assert replay_index.search(database, "lesson", "车辆探测器", related=True)[0]["match"] == "literal"
    assert replay_index.search(database, "lesson", "火星岩样研究", related=True) == []


def test_search_finds_exact_term_split_at_chunk_boundary_with_stable_paging(tmp_path):
    database = tmp_path / "index.sqlite3"
    replay_index.import_lesson(database, "lesson", [
        segment("a", 8, 9.8, "我们做的是轨迹"),
        segment("b", 10.1, 13, "预测。"),
        segment("c", 19, 21, "再看轨迹"),
        segment("d", 21, 23, "预测。"),
        segment("e", 24, 25, "中间隔了很久的轨迹"),
        segment("f", 30, 31, "预测。"),
        segment("g", 32, 34, "涉及轨迹。"),
        segment("h", 34, 36, "预测。"),
    ], 40, maximum=10)
    hits = replay_index.search(database, "lesson", "轨迹预测")
    assert [(hit["start"], hit["end"], hit["match"], hit["subtitle_ids"]) for hit in hits] == [
        (8, 13, "literal", ["a", "b"]), (19, 23, "literal", ["c", "d"]),
    ]
    assert replay_index.search(database, "lesson", "轨迹预测", limit=1, offset=1) == hits[1:]
    assert replay_index.search(database, "lesson", "轨迹预测", limit=1, offset=2) == []
    assert replay_index.search(database, "lesson", "轨迹预测", start=9.5, end=12) == hits[:1]
    assert replay_index.search(database, "lesson", "轨迹预测", start=9.8, end=12) == []
    assert replay_index.search(database, "lesson", "轨迹预测", start=8, end=10.1) == []


def test_animation_fragment_matches_but_ambiguous_template_requires_review():
    pages = [
        CoursewarePage(1, 1, "信号配时\n高峰车辆排队长度", False, None),
        CoursewarePage(1, 2, "信号配时\n高峰车辆排队长度与等待时间", False, None),
        CoursewarePage(1, 3, "方案对照\n统一模板流量为一百", False, None),
        CoursewarePage(1, 4, "方案对照\n统一模板流量为二百", False, None),
        CoursewarePage(1, 5, "图", True, "图表左侧检测区域标注"),
    ]
    groups = animation_groups(pages)
    assert [[p.number for p in g] for g in groups] == [[1, 2], [3], [4], [5]]
    result = match_captures([
        Capture(1, (10,), "信号配时\n高峰车辆排队长度"),
        Capture(2, (20,), "方案对照统一模板流量"),
        Capture(3, (30,), "图表左侧检测区域标注"),
        Capture(4, (40,), None),
    ], groups)
    assert result[1][:2] == (1, 2) and result[1][-1] == "matched"
    assert result[2][-1] == result[4][-1] == "needs_review"
    assert result[3][:2] == (1, 5) and result[3][-1] == "matched"


def test_repeated_screenshots_and_ambiguous_times_keep_all_subtitles():
    capture_list = [Capture(1, (2, 20), None), Capture(2, (6, 18), None),
                    Capture(3, (18,), None)]
    windows = visit_windows(capture_list, 27)
    assert windows == [(0, 2, None), (2, 6, 1), (6, 18, 2), (18, 20, None), (20, 27, 1)]
    segments = [segment(str(i), i, i + 1, "文本") for i in range(27)]
    blocks = time_chunks(windows, segments, 1, 3, 7)
    assert all(spans[-1][1] - spans[0][0] <= 7 for spans, _ in blocks)
    assert [row["id"] for _, rows in blocks for row in rows] == [row["id"] for row in segments]


def test_offset_estimate_requires_multiple_supported_boundaries():
    first, second = "入口车道右转车辆排队", "绿灯放行路口出口车辆"
    windows = [(10 * i, 10 * (i + 1), i % 2) for i in range(8)]
    segments = []
    for i in range(1, len(windows)):
        t = i * 10
        before, after = (first, second) if i % 2 else (second, first)
        segments.extend([segment(str(i), t + 1.5, t + 2, before),
                         segment(str(-i), t + 3, t + 3.5, after)])
    assert estimate_offset(windows, segments, {0: first, 1: second}) == (-2, "estimated")
    assert estimate_offset(windows[:2], segments, {0: first, 1: second}) == (0, "unverified")


def test_pdf_import_uses_local_ocr_and_preserves_source(tmp_path):
    pytest.importorskip("pypdfium2")
    transcript = tmp_path / "source.txt"
    transcript.write_text("[00:00:02–00:00:04] Local transcript\ncontinued", encoding="utf-8")
    rows = exported_transcript(transcript)
    assert rows[0]["text"] == "Local transcript\ncontinued"
    chapter, screenshots = tmp_path / "slides.pdf", tmp_path / "screenshots.pdf"
    canvas = Canvas(str(chapter), pagesize=(400, 300))
    canvas.drawString(20, 250, "Diagram")
    canvas.drawString(20, 8, "1")
    canvas.save()
    canvas = Canvas(str(screenshots), pagesize=(400, 322))
    canvas.drawString(20, 8, "1 / 1")
    canvas.drawString(200, 8, "00:00:00, 00:00:06")
    canvas.save()
    dbfile = tmp_path / "test.sqlite"
    result = replay_index.import_lesson(
        dbfile, "local", rows, 10, chapters=[chapter], screenshots=screenshots,
        ocr=lambda _: "Local diagram labels unique", ocr_version="fixture",
    )
    assert result["captures"] == {"matched": 1}
    hit = replay_index.search(dbfile, "local", "diagram labels")[0]
    assert hit["source_types"] == ["diagram_ocr"]
    assert hit["slides"] == [{"capture": 1, "chapter": 1, "slide": 1}]
    assert replay_index.review(dbfile, "local")[0]["status"] == "low_overlap"
    with sqlite3.connect(dbfile) as db:
        assert db.execute("SELECT text, diagram FROM courseware_pages").fetchone() == ("Diagram", 1)
        assert db.execute("SELECT times FROM captures").fetchone() == ("[0, 6]",)


def test_mismatched_course_rolls_back_to_previous_index(tmp_path):
    pytest.importorskip("pypdfium2")
    chapter = tmp_path / "08_course.pdf"
    pdfmetrics.registerFont(UnicodeCIDFont("STSong-Light"))
    canvas = Canvas(str(chapter))
    canvas.setFont("STSong-Light", 16)
    canvas.drawString(20, 650, "《示例课件》课程")
    canvas.save()

    dbfile = tmp_path / "index.sqlite3"
    rows = [segment("s0", 0, 2, "汽车检测")]
    replay_index.import_lesson(dbfile, "local", rows, 5)
    with pytest.raises(ValueError, match="不一致"):
        replay_index.import_lesson(
            dbfile, "local", rows, 5, chapters=[chapter], course_name="示例回放",
        )
    assert len(replay_index.search(dbfile, "local", "检测")) == 1
    with sqlite3.connect(dbfile) as db:
        assert db.execute("SELECT count(*) FROM pipeline_runs").fetchone() == (8,)
        assert db.execute("SELECT count(*) FROM courseware_pages").fetchone() == (0,)


def test_rejects_original_app_database_as_index(tmp_path):
    database = tmp_path / "local.sqlite"
    with sqlite3.connect(database) as db:
        db.execute("CREATE TABLE records (id TEXT)")
    with pytest.raises(ValueError, match="独立"):
        replay_index.import_lesson(database, "demo", [segment("s0", 0, 1, "字幕")], 3)
    with sqlite3.connect(database) as db:
        assert db.execute("SELECT name FROM sqlite_master").fetchall() == [("records",)]
