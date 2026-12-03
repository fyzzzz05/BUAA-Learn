from scripts.benchmark_replay_agent import assess


def test_baseline_scoring_accepts_complete_reviewed_source_groups():
    spec = {"claims": [["image-processing", "识别与检测"]]}
    anchor = {"image-processing": ("101", "transcript", 10)}
    alternatives = {"image-processing": [{("101", "transcript", 11), ("101", "transcript", 12)}]}
    section = {"text": "利用图像做识别与检测。", "evidence_ids": ["E1"], "quotes": []}
    record = {
        "answer": {"sections": [section], "insufficient": ""},
        "citations": {
            "E1": {"lesson_id": "101", "type": "transcript", "start": 11},
            "E2": {"lesson_id": "101", "type": "transcript", "start": 12},
        },
    }
    assert assess(spec, record, anchor, alternatives)[1] == ["incorrect_citation"]
    section["evidence_ids"].append("E2")
    assert assess(spec, record, anchor, alternatives)[1] == []
    assert assess(spec, record, anchor)[1] == ["incorrect_citation"]
