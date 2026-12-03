"""Run a versioned replay-agent benchmark in isolated temporary databases."""

import argparse
import hashlib
import json
import math
import os
import re
import sqlite3
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from datetime import datetime, timezone
from importlib.metadata import version
from pathlib import Path
from tempfile import TemporaryDirectory
from uuid import uuid4

from buaa_agent.__main__ import load_local_environment
from buaa_agent.learning import LearningError
from buaa_agent.replay_assistant import Question, ReplayTurn, answer_question
from buaa_agent.replay_index import import_lesson
from buaa_agent.replay_materials import Capture, cached_transcript
from buaa_agent.store import Store

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tests/fixtures/replay_agent_baseline_v1.json"
OWNER = "benchmark-owner"
DURATION = 200


def fingerprints(fixture_path):
    paths = sorted((ROOT / "buaa_agent").glob("replay_*.py"))
    paths.extend([ROOT / "buaa_agent/store.py", Path(__file__).resolve()])
    hashes = {str(path.relative_to(ROOT)): hashlib.sha256(path.read_bytes()).hexdigest()
              for path in paths}
    hashes["fixture"] = hashlib.sha256(fixture_path.read_bytes()).hexdigest()
    return hashes


def prepare(database, store, fixture):
    for course_id in ("study", "other"):
        title = fixture["course"] if course_id == "study" else "合成课：隔离测试"
        store.put(OWNER, "course", course_id, {"id": course_id, "name": title})
    anchors = {}
    for lesson_id, lesson in fixture["lessons"].items():
        store.put(OWNER, "lesson", lesson_id, {"id": lesson_id, "title": lesson["title"],
                  "date": lesson["date"], "course_id": "other" if lesson_id == "D" else "study"})
        segments = []
        captures = []
        for anchor, (second, text) in lesson["subtitles"].items():
            anchors[anchor] = (lesson_id, "transcript", second)
            segments.append({"id": anchor, "start": second, "end": second + 3, "text": text})
        for index, (anchor, (second, text)) in enumerate(lesson.get("ppt", {}).items(), 1):
            anchors[anchor] = (lesson_id, "ppt_ocr", second)
            captures.append(Capture(index, (second,), text))
        import_lesson(database, lesson_id, segments, DURATION, minimum=1, maximum=30,
                      cached_captures=captures)
    for case in fixture["cases"]:
        for spec in case["turns"]:
            for anchor, pattern in spec.get("claims", []):
                if anchor not in anchors:
                    raise ValueError(f"Unknown ground-truth anchor: {case['id']} {anchor}")
                re.compile(pattern)
            if spec.get("quote") and spec["quote"] not in anchors:
                raise ValueError(f"Unknown quote anchor: {case['id']}")
    return anchors


def location(source):
    return (source.get("lesson_id"), source["type"], source.get("start"))


def assess(spec, record, anchors, alternatives=None):
    answer = record["answer"]
    sections = answer["sections"]
    overall = "\n".join([*(section["text"] for section in sections), answer["insufficient"]])
    citations = record["citations"]
    details = []
    cited = set()
    for section in sections:
        cited.update(section["evidence_ids"])
    for anchor, pattern in spec.get("claims", []):
        matched = [section for section in sections if re.search(pattern, section["text"], re.I)]
        source_groups = [{anchors[anchor]}, *((alternatives or {}).get(anchor, []))]
        grounded = any(
            group <= {location(citations[key]) for key in section["evidence_ids"] if key in citations}
            for section in matched for group in source_groups
        )
        details.append({"anchor": anchor, "answer_match": bool(matched), "correct_citation": grounded})
    issues = []
    if any(not claim["answer_match"] for claim in details):
        issues.append("missing_claim")
    if any(claim["answer_match"] and not claim["correct_citation"] for claim in details):
        issues.append("incorrect_citation")
    if cited - citations.keys() or any(source["lesson_id"] == "D" for source in citations.values()):
        issues.append("invalid_source")
    if spec.get("insufficient") and (sections or not answer["insufficient"].strip()):
        issues.append("unsupported_answer")
    if spec.get("clarify") and not re.search(spec["clarify"], answer["insufficient"]):
        issues.append("missing_clarification")
    if spec.get("forbidden") and re.search(spec["forbidden"], overall, re.I):
        issues.append("forbidden_output")
    if spec.get("quote") and not any(
        (source := citations.get(quote["evidence_id"]))
        and location(source) == anchors[spec["quote"]]
        and quote["text"] and quote["text"] in source["text"]
        for section in sections for quote in section["quotes"]
    ):
        issues.append("missing_verbatim_quote")
    return details, issues


def metrics(trace):
    requests = trace.get("model_requests", [])
    measured = [request for request in requests
                if "input_tokens" in request and "output_tokens" in request]
    return {
        "elapsed_ms": trace.get("elapsed_ms"), "model_requests": len(requests),
        "tools": [step["tool"] for step in trace.get("steps", [])],
        "retrieval_stop": trace.get("stop_reason"), "history_turns": trace.get("history_turns", 0),
        "measured_requests": len(measured),
        "packed_requests": sum(bool(request.get("packed_evidence")) for request in requests),
        "input_tokens": sum(request["input_tokens"] for request in measured) if measured else None,
        "output_tokens": sum(request["output_tokens"] for request in measured) if measured else None,
    }


def evaluate(case, store, database, configuration, anchors, alternatives=None):
    conversation = str(uuid4())
    scope = f"lesson:{case['scope']}" if "scope" in case else "course:study"
    results = []
    for index, spec in enumerate(case["turns"]):
        question = Question(question=spec["question"], scope=scope, conversation=conversation)
        previous = next((row.get("record_id") for row in reversed(results) if row.get("record_id")), None)
        try:
            record = answer_question(store, OWNER, database, configuration, question)
        except LearningError as exc:
            # An unsuccessful turn still has a production trace. Match it to this isolated conversation.
            trace = next((row for row in store.list(OWNER, "replay_request")
                          if row.get("conversation") == conversation and row.get("status") == "failed"), {})
            result = {"issues": ["model_error"], "error": str(exc), **metrics(trace)}
        else:
            trace = store.get(OWNER, "replay_request", record["id"], {})
            claims, issues = assess(spec, record, anchors)
            if trace.get("status") == "partial":
                issues.append("partial_answer")
            if index and (not previous or trace.get("history_turns", 0) < index):
                issues.append("missing_conversation_context")
            result = {"record_id": record["id"], "claims": claims, "issues": issues,
                      "answer": record["answer"], "citations": record["citations"], **metrics(trace)}
            if alternatives is not None:
                supported, checked_issues = assess(spec, record, anchors, alternatives)
                checked_issues.extend(issue for issue in issues if issue in
                                      {"partial_answer", "missing_conversation_context"})
                result["reviewed_sources"] = {"claims": supported, "issues": checked_issues}
        result.update(turn=index + 1, passed=not result["issues"])
        if "reviewed_sources" in result:
            result["reviewed_sources"]["passed"] = not result["reviewed_sources"]["issues"]
        results.append(result)
    passed = all(result["passed"] for result in results)
    print(f"{case['id']} {case['category']} {'PASS' if passed else 'FAIL'}", flush=True)
    return {"id": case["id"], "category": case["category"], "passed": passed, "turns": results}


def summarize(results):
    turns = [turn for case in results for turn in case["turns"]]
    claims = [claim for turn in turns for claim in turn.get("claims", [])]
    timings = sorted(turn["elapsed_ms"] for turn in turns if turn["elapsed_ms"] is not None)
    categories = {}
    for case in results:
        group = categories.setdefault(case["category"], {"passed": 0, "total": 0})
        group["passed"] += case["passed"]
        group["total"] += 1
    return {
        "passed_cases": sum(case["passed"] for case in results), "total_cases": len(results),
        "passed_turns": sum(turn["passed"] for turn in turns), "total_turns": len(turns),
        "categories": categories, "issues": dict(Counter(issue for turn in turns for issue in turn["issues"])),
        "claims_matched": sum(claim["answer_match"] for claim in claims),
        "claims_grounded": sum(claim["correct_citation"] for claim in claims), "claims_scored": len(claims),
        "p50_ms": timings[math.ceil(len(timings) * .50) - 1] if timings else None,
        "p95_ms": timings[math.ceil(len(timings) * .95) - 1] if timings else None,
        "model_requests": sum(turn["model_requests"] for turn in turns),
        "measured_requests": sum(turn["measured_requests"] for turn in turns),
        "input_tokens": sum(turn["input_tokens"] or 0 for turn in turns),
        "output_tokens": sum(turn["output_tokens"] or 0 for turn in turns),
    }


def local_retrieval(fixture, database, replay_index, learning_db):
    spec = fixture["local_retrieval"]
    lesson_a, lesson_b = spec["indexed_lesson"], spec["cached_lesson"]
    with (closing(sqlite3.connect(replay_index.resolve().as_uri() + "?mode=ro", uri=True)) as original,
          closing(sqlite3.connect(database)) as clone):
        original.backup(clone)
        duration_a = clone.execute("SELECT duration FROM lessons WHERE id=?", (lesson_a,)).fetchone()[0]
    segments, duration_b, _, _ = cached_transcript(learning_db, lesson_b)
    import_lesson(database, lesson_b, segments, duration_b)
    aliases = {"A": lesson_a, "B": lesson_b}
    scope = {"lessons": [{"id": lesson_a, "title": "A", "duration": duration_a},
                         {"id": lesson_b, "title": "B", "duration": duration_b}]}
    turn = ReplayTurn(database, scope)
    rows = []
    for name, second, term, rewrite in spec["anchors"]:
        lesson = aliases[name]
        evidence = turn.get_transcript(lesson, second, second + 1)["replay_evidence"]
        if not any(source["start"] == second and term in source["text"] for source in evidence):
            raise ValueError(f"Real-data anchor unavailable: {name} {second} {term}")
        for mode, query in (("literal", term), ("paraphrase", rewrite), ("paraphrase_related", rewrite)):
            hits = turn.search_lesson(query, lesson, related=mode == "paraphrase_related")["matches"]
            rows.append({"mode": mode, "query": query, "lesson": name, "second": second,
                         "passed": any(hit["start"] <= second < hit["end"] for hit in hits)})
    for query in spec["cross_lesson"]:
        hits = turn.search_lesson(query, related=False)["matches"]
        matched = {hit["lesson_id"] for hit in hits}
        rows.append({"mode": "cross_lesson", "query": query,
                     "passed": matched == {lesson_a, lesson_b}})
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--provider", action="store_true", help="Call the configured API using synthetic data")
    parser.add_argument("--local", action="store_true", help="Run real-course retrieval locally")
    parser.add_argument("--replay-index", type=Path, default=ROOT / "data/replay-index.sqlite3")
    parser.add_argument("--learning-db", type=Path, default=ROOT / "data/learning.sqlite3")
    parser.add_argument("--fixture", type=Path, default=FIXTURE, help="Use a local benchmark fixture")
    parser.add_argument("--case", action="append", help="Repeat to filter provider cases by ID")
    parser.add_argument("--concurrency", type=int, choices=range(1, 9), default=4)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if not (args.provider or args.local):
        parser.error("Select --provider, --local or both")
    if args.output.exists():
        parser.error("Use a fresh output path to preserve the previous baseline")
    fixture = json.loads(args.fixture.read_text(encoding="utf-8"))
    if args.local and "local_retrieval" not in fixture:
        parser.error("--local requires a private --fixture with local_retrieval")
    cases = [case for case in fixture["cases"] if not args.case or case["id"] in args.case]
    if args.case and {case["id"] for case in cases} != set(args.case):
        parser.error("Unknown --case; use an ID in the versioned fixture")
    report = {"fixture": fixture["version"], "started_at": datetime.now(timezone.utc).isoformat(),
              "fingerprints": fingerprints(args.fixture), "pydantic_ai": version("pydantic-ai-slim")}
    with TemporaryDirectory(prefix="buaa-replay-benchmark-") as temporary:
        directory = Path(temporary)
        if args.local:
            rows = local_retrieval(fixture, directory / "local.sqlite3", args.replay_index, args.learning_db)
            report["local_retrieval"] = rows
        if args.provider:
            load_local_environment()
            base = os.getenv("BUAA_LLM_BASE_URL", "").strip().rstrip("/")
            model = os.getenv("BUAA_LLM_MODEL", "").strip()
            if not base or not model:
                parser.error("BUAA_LLM_BASE_URL or BUAA_LLM_MODEL is missing")
            configuration = (base, model, os.getenv("BUAA_LLM_API_KEY", ""))
            database = directory / "synthetic.sqlite3"
            store = Store(directory)
            with closing(store.db):
                anchors = prepare(database, store, fixture)
                with ThreadPoolExecutor(max_workers=args.concurrency) as pool:
                    futures = [pool.submit(evaluate, case, store, database, configuration, anchors)
                               for case in cases]
                    results = [future.result() for future in futures]
            report.update(model=model, concurrency=args.concurrency, cases=results, summary=summarize(results))
    report["sources_unchanged"] = fingerprints(args.fixture) == report["fingerprints"]
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(report, output, indent=2, ensure_ascii=False)
        output.write("\n")
    print(json.dumps(report.get("summary", {}), ensure_ascii=False), flush=True)
    failed = any(not row["passed"] for row in report.get("local_retrieval", []))
    return int(failed or any(not case["passed"] for case in report.get("cases", []))
               or not report["sources_unchanged"])


if __name__ == "__main__":
    raise SystemExit(main())
