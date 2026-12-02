"""Offline single-lesson import and read-only search CLI."""

import argparse
import hashlib
import json
import math
import os
import platform
import re
import sqlite3
import sys
from bisect import bisect_right
from collections import Counter
from contextlib import closing
from functools import lru_cache
from pathlib import Path

from .replay_alignment import (
    animation_groups,
    estimate_offset,
    match_captures,
    midpoint,
    time_chunks,
    validate_subtitles,
    visit_windows,
)
from .replay_materials import (
    Capture,
    cached_transcript,
    clean_text,
    comparable,
    contained,
    courseware_pages,
    exported_transcript,
    macos_pinyin,
    readonly,
    screenshot_pages,
    versioned_ocr,
)
from .replay_outline import OUTLINE_VERSION, build_outline, outline_rows
from .store import now

APP_ID = 0x42554152
VERSION = 1
SCHEMA = """
CREATE TABLE IF NOT EXISTS lessons (
  id TEXT PRIMARY KEY, duration REAL NOT NULL, alignment_key TEXT NOT NULL,
  index_key TEXT NOT NULL, offset REAL NOT NULL, offset_status TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS cached_lesson_owners (
  lesson TEXT PRIMARY KEY REFERENCES lessons(id) ON DELETE CASCADE, owner TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS pipeline_runs (
  id INTEGER PRIMARY KEY, lesson TEXT NOT NULL, step TEXT NOT NULL,
  version INTEGER NOT NULL, input_hash TEXT NOT NULL, parameters TEXT NOT NULL,
  completed_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS courseware_pages (
  lesson TEXT NOT NULL, chapter INTEGER NOT NULL, page INTEGER NOT NULL,
  slide INTEGER NOT NULL, text TEXT NOT NULL, diagram INTEGER NOT NULL, ocr TEXT,
  PRIMARY KEY (lesson, chapter, page)
);
CREATE TABLE IF NOT EXISTS captures (
  lesson TEXT NOT NULL, page INTEGER NOT NULL, times TEXT NOT NULL, ocr TEXT,
  chapter INTEGER, slide INTEGER, confidence REAL NOT NULL, status TEXT NOT NULL,
  omitted_visits INTEGER NOT NULL,
  PRIMARY KEY (lesson, page)
);
CREATE TABLE IF NOT EXISTS subtitle_windows (
  lesson TEXT NOT NULL, start REAL NOT NULL, end REAL NOT NULL, capture INTEGER,
  PRIMARY KEY (lesson, start)
);
CREATE TABLE IF NOT EXISTS subtitles (
  lesson TEXT NOT NULL, id TEXT NOT NULL, start REAL NOT NULL, end REAL NOT NULL,
  capture INTEGER, original TEXT NOT NULL, corrected TEXT NOT NULL,
  PRIMARY KEY (lesson, id)
);
CREATE TABLE IF NOT EXISTS chunks (
  id INTEGER PRIMARY KEY, lesson TEXT NOT NULL, start REAL NOT NULL, end REAL NOT NULL,
  captures TEXT NOT NULL, sources TEXT NOT NULL,
  UNIQUE (lesson, start)
);
CREATE TABLE IF NOT EXISTS chunk_subtitles (
  chunk INTEGER NOT NULL REFERENCES chunks(id) ON DELETE CASCADE, subtitle TEXT NOT NULL,
  PRIMARY KEY (chunk, subtitle)
);
CREATE TABLE IF NOT EXISTS lesson_outlines (
  lesson TEXT PRIMARY KEY, index_key TEXT NOT NULL, version INTEGER NOT NULL, parts TEXT NOT NULL
);
CREATE VIRTUAL TABLE IF NOT EXISTS replay_fts USING fts5(
  courseware, diagram, transcript, pinyin, tokenize='trigram'
);
"""


def json_text(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True)


def digest(value):
    return hashlib.sha256(json_text(value).encode()).hexdigest()


def file_digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def writable_index(path):
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    try:
        descriptor = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    except FileExistsError:
        pass
    else:
        os.close(descriptor)
    db = sqlite3.connect(path, timeout=30)
    db.row_factory = sqlite3.Row
    try:
        db.execute("BEGIN IMMEDIATE")
        app_id = db.execute("PRAGMA application_id").fetchone()[0]
        tables = db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' LIMIT 1").fetchone()
        if app_id != APP_ID and (app_id or tables):
            raise ValueError("请选择独立的回放索引数据库")
        db.execute(f"PRAGMA application_id={APP_ID}")
        db.commit()
        db.execute("PRAGMA foreign_keys=ON")
        db.executescript("BEGIN IMMEDIATE;\n" + SCHEMA + "\nCOMMIT;")
    except Exception:
        db.close()
        raise
    return db


@lru_cache(maxsize=1)
def word_converter():
    try:
        from pypinyin import __version__, lazy_pinyin
    except ImportError:
        if sys.platform == "darwin":
            try:
                return macos_pinyin(), f"CoreFoundation ({platform.mac_ver()[0]})"
            except (OSError, ValueError, AttributeError):
                pass
        return None, None

    def convert(text):
        return comparable("".join(lazy_pinyin(text)))

    return convert, __version__


def correction(glossary):
    if (
        not isinstance(glossary, dict)
        or any(not isinstance(key, str) or not isinstance(value, str)
               for key, value in glossary.items())
    ):
        raise ValueError("术语表应为误识别词到标准词的 JSON 对象")
    aliases = {}
    for wrong, right in glossary.items():
        if min(len(wrong), len(right)) < 2 or clean_text(wrong) != wrong or clean_text(right) != right:
            raise ValueError("术语表需要至少两个字符的已确认词条")
        if wrong != right:
            aliases[wrong] = right
    terms = {**aliases, **{term: term for term in aliases.values()}}
    words = sorted(terms, key=lambda term: (-len(term), term))
    pattern = re.compile("|".join(map(re.escape, words))) if words else None
    return lambda text: pattern.sub(lambda m: terms[m[0]], text) if pattern else text


def record_steps(db, lesson, steps, fingerprint, parameters):
    db.executemany(
        """INSERT INTO pipeline_runs(lesson, step, version, input_hash, parameters, completed_at)
           VALUES (?, ?, ?, ?, ?, ?)""",
        [(lesson, step, VERSION, fingerprint, json_text(parameters), now()) for step in steps],
    )


def align(
    db, lesson, chapters, screenshots, segments, duration, ocr, offset, screenshot_times, course_name,
    cached_captures,
):
    numbered = []
    for index, path in enumerate(chapters, 1):
        number = re.match(r"^(\d+)[_-]", path.stem)
        numbered.append((int(number[1]) if number else index, path))
    if len({chapter for chapter, _ in numbered}) != len(numbered):
        raise ValueError("课件章号重复，请按 08_章名.pdf 的格式为课件编号")
    pages = [
        page for chapter, path in numbered
        for page in courseware_pages(path, chapter, ocr, course_name)
    ]
    captures = screenshot_pages(screenshots, ocr) if screenshots else cached_captures
    if screenshots and screenshot_times is not None:
        known = Counter(time for capture in captures for time in capture.times)
        cached = Counter(int(time) for time in screenshot_times)
        if known - cached or sum((cached - known).values()) != sum(c.omitted_visits for c in captures):
            raise ValueError("截图 PDF 的时间戳与本地课次缓存不一致")
    groups = animation_groups(pages)
    matches = match_captures(captures, groups)
    windows = visit_windows(captures, duration)
    texts = {(page.chapter, page.number): comparable(page.text) for page in pages}
    slide_texts = {
        capture: texts[(chapter, slide)] for capture, (chapter, slide, _, status) in matches.items()
        if status == "matched"
    }
    shift, status = (
        estimate_offset(windows, segments, slide_texts) if offset is None else (offset, "manual")
    )
    for table in ("courseware_pages", "captures", "subtitle_windows"):
        db.execute(f"DELETE FROM {table} WHERE lesson=?", (lesson,))
    db.executemany(
        "INSERT INTO courseware_pages VALUES (?, ?, ?, ?, ?, ?, ?)",
        [(lesson, page.chapter, page.number, group[-1].number, page.text, page.diagram, page.ocr)
         for group in groups for page in group],
    )
    db.executemany(
        "INSERT INTO captures VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        [(lesson, row.number, json_text(row.times), row.ocr, *matches[row.number], row.omitted_visits)
         for row in captures],
    )
    db.executemany(
        "INSERT INTO subtitle_windows VALUES (?, ?, ?, ?)",
        [(lesson, *window) for window in windows],
    )
    return shift, status


def index_chunks(db, lesson, segments, shift, correct, convert, minimum, maximum):
    windows = db.execute(
        "SELECT start, end, capture FROM subtitle_windows WHERE lesson=? ORDER BY start", (lesson,)
    ).fetchall()
    matched = {
        row["capture"]: {"chapter": row["chapter"], "slide": row["slide"],
                         "courseware": row["text"], "diagram_ocr": row["ocr"]}
        for row in db.execute(
            """SELECT c.page AS capture, p.chapter, p.slide, p.text, p.ocr
                 FROM captures c JOIN courseware_pages p
                   ON p.lesson=c.lesson AND p.chapter=c.chapter AND p.page=c.slide
                WHERE c.lesson=? AND c.status='matched'""", (lesson,)
        )
    }
    clean = {row["id"]: correct(clean_text(row["text"])) for row in segments}
    starts = [window["start"] for window in windows]
    db.execute("DELETE FROM replay_fts WHERE rowid IN (SELECT id FROM chunks WHERE lesson=?)", (lesson,))
    db.execute("DELETE FROM chunks WHERE lesson=?", (lesson,))
    db.execute("DELETE FROM subtitles WHERE lesson=?", (lesson,))
    db.executemany(
        "INSERT INTO subtitles VALUES (?, ?, ?, ?, ?, ?, ?)",
        [(lesson, row["id"], row["start"], row["end"],
          windows[max(0, bisect_right(starts, midpoint(row) + shift) - 1)]["capture"],
          row["text"], clean[row["id"]]) for row in segments],
    )
    for block, rows in time_chunks(windows, segments, shift, minimum, maximum):
        captures = list(dict.fromkeys(page for _, _, page in block if page is not None))
        sources = {page: matched[page] for page in captures if page in matched}
        chunk = db.execute(
            "INSERT INTO chunks(lesson, start, end, captures, sources) VALUES (?, ?, ?, ?, ?)",
            (lesson, block[0][0], block[-1][1], json_text(captures), json_text([
                {"capture": page, "chapter": source["chapter"], "slide": source["slide"]}
                for page, source in sources.items()
            ])),
        ).lastrowid
        db.executemany(
            "INSERT INTO chunk_subtitles VALUES (?, ?)", [(chunk, row["id"]) for row in rows]
        )
        fields = [
            "\n".join(source["courseware"] for source in sources.values()),
            "\n".join(source["diagram_ocr"] for source in sources.values() if source["diagram_ocr"]),
            "\n".join(clean[row["id"]] for row in rows),
        ]
        db.execute(
            "INSERT INTO replay_fts(rowid, courseware, diagram, transcript, pinyin) VALUES (?,?,?,?,?)",
            (chunk, *fields, "\n".join(convert(line) for text in fields for line in text.splitlines())
             if convert else ""),
        )


def import_lesson(
    database, lesson, segments, duration, *, chapters=(), screenshots=None,
    glossary=None, ocr=None, ocr_version=None, offset=None, minimum=10, maximum=180,
    screenshot_times=None, course_name=None, cache_owner=None, cached_captures=(),
):
    segments = validate_subtitles(segments, duration)
    if offset is not None and (not math.isfinite(offset) or abs(offset) >= duration):
        raise ValueError("时间偏移需要小于课次总时长")
    if ocr and not ocr_version:
        raise ValueError("启用 OCR 时需要记录引擎版本")
    if not 0 < minimum <= maximum:
        raise ValueError("时间窗必须满足 0 < 最短 ≤ 最长")
    glossary = {} if glossary is None else glossary
    correct = correction(glossary)
    convert, pinyin_version = word_converter()
    options = {"ocr": ocr_version, "manual_offset": offset, "duration": duration}
    files = [*chapters, *([screenshots] if screenshots else [])]
    fingerprints = [(path.stem, file_digest(path)) for path in files]
    alignment_key = digest({
        "version": VERSION, "subtitles": digest(segments), "options": options,
        "files": fingerprints, "chapter_count": len(chapters),
        "source_times": screenshot_times if screenshots else None,
        "course": course_name,
        **({"cached_captures": [capture.times for capture in cached_captures]} if cached_captures else {}),
    })
    index_options = {"minimum": minimum, "maximum": maximum, "pinyin": pinyin_version}
    index_key = digest((alignment_key, VERSION, glossary, index_options))
    with closing(writable_index(database)) as db, db:
        db.execute("BEGIN IMMEDIATE")
        prior = db.execute("SELECT * FROM lessons WHERE id=?", (lesson,)).fetchone()
        ownership = db.execute("SELECT owner FROM cached_lesson_owners WHERE lesson=?", (lesson,)).fetchone()
        if cache_owner is not None and prior is not None:
            if ownership is None:
                return {"status": "manual"}
            if ownership["owner"] != cache_owner:
                raise ValueError("该课次已为另一个本地账号建立索引")
        if prior is None or alignment_key != prior["alignment_key"]:
            shift, status = align(
                db, lesson, chapters, screenshots, segments, duration, ocr, offset, screenshot_times,
                course_name, cached_captures,
            )
            if any(file_digest(path) != marker for path, (_, marker) in zip(files, fingerprints)):
                raise ValueError("导入期间本地 PDF 已发生变化，请使用同一份课件重试")
            record_steps(db, lesson, ("S1", "S2", "S3", "S4", "S5", "S6"), alignment_key, options)
        else:
            shift, status = prior["offset"], prior["offset_status"]
        if prior is None or index_key != prior["index_key"]:
            index_chunks(db, lesson, segments, shift, correct, convert, minimum, maximum)
            record_steps(db, lesson, ("S7", "S8"), index_key, index_options)
            db.execute(
                """INSERT INTO lessons VALUES (?, ?, ?, ?, ?, ?)
                   ON CONFLICT(id) DO UPDATE SET duration=excluded.duration,
                   alignment_key=excluded.alignment_key, index_key=excluded.index_key,
                   offset=excluded.offset, offset_status=excluded.offset_status""",
                (lesson, duration, alignment_key, index_key, shift, status),
            )
        if cache_owner is None:
            db.execute("DELETE FROM cached_lesson_owners WHERE lesson=?", (lesson,))
        elif ownership is None:
            db.execute("INSERT INTO cached_lesson_owners VALUES (?, ?)", (lesson, cache_owner))
        save_outline(db, lesson, index_key)
        counts = dict(db.execute(
            "SELECT status, COUNT(*) FROM captures WHERE lesson=? GROUP BY status", (lesson,)
        ))
        omitted = db.execute(
            "SELECT COALESCE(SUM(omitted_visits), 0) FROM captures WHERE lesson=?", (lesson,)
        ).fetchone()[0]
        return {"subtitles": len(segments), "captures": counts, "offset": shift,
                "offset_status": status, "pinyin": bool(convert), "ocr": bool(ocr),
                "omitted_visits": omitted}


def index_cached_lesson(database, owner, lesson, data):
    segments = data.get("segments", [])
    if not segments:
        return "waiting"
    duration = max(data.get("duration") or 0, max(row["end"] for row in segments))
    starts = sorted(int(slide["start"]) for slide in data.get("slides", [])
                    if 0 <= slide["start"] < duration)
    captures = [Capture(number, (start,), None) for number, start in enumerate(starts, 1)]
    result = import_lesson(database, lesson["id"], segments, duration,
                           course_name=lesson.get("course_name"), cache_owner=owner,
                           cached_captures=captures)
    return result.get("status", "ready")


def save_outline(db, lesson, index_key):
    current = db.execute(
        "SELECT 1 FROM lesson_outlines WHERE lesson=? AND index_key=? AND version=?",
        (lesson, index_key, OUTLINE_VERSION),
    ).fetchone()
    if current:
        return
    parts = build_outline(outline_rows(db, lesson))
    db.execute(
        """INSERT INTO lesson_outlines VALUES (?, ?, ?, ?)
           ON CONFLICT(lesson) DO UPDATE SET index_key=excluded.index_key,
           version=excluded.version, parts=excluded.parts""",
        (lesson, index_key, OUTLINE_VERSION, json_text(parts)),
    )


def rebuild_outline(database, lesson):
    with closing(writable_index(database)) as db, db:
        db.execute("BEGIN IMMEDIATE")
        row = db.execute("SELECT index_key FROM lessons WHERE id=?", (lesson,)).fetchone()
        if row is None:
            raise ValueError("找不到已索引课次")
        save_outline(db, lesson, row["index_key"])
        return {"lesson": lesson, "parts": len(json.loads(db.execute(
            "SELECT parts FROM lesson_outlines WHERE lesson=?", (lesson,)
        ).fetchone()["parts"]))}


SEARCH_FIELDS = {"courseware": "courseware", "diagram": "diagram_ocr", "transcript": "transcript"}
SEARCH_SELECT = """SELECT c.start,c.end,c.captures,c.sources,f.courseware,f.diagram,f.transcript
                    FROM replay_fts f JOIN chunks c ON c.id=f.rowid WHERE c.lesson=?"""
SEARCH_WORDS = re.compile(r"[\u3400-\u9fff]+|[a-z0-9]+")
SPLIT_TERM = re.compile(r"[\u3400-\u9fffa-z0-9]{3,32}", re.IGNORECASE)
QUESTION_FILLER = re.compile(r"第[0-9一二三四五六七八九十两零〇]+[周讲节课]|"
                             r"分别|怎么|如何|哪些|什么|给我|帮我|哪个|怎样|这两|这节|各自|相同点|不同点|工作原理")


def search_grams(text):
    words = SEARCH_WORDS.findall(text.casefold())
    return {word[index:index + size] for word in words for size in (2, 3, 4)
            for index in range(len(word) - size + 1)}


def ranked_question_terms(database, lesson_ids, question, *, minimum_lessons=None):
    """Return literal phrases from the question and their transcript chunk counts."""
    words = SEARCH_WORDS.findall(QUESTION_FILLER.sub(" ", clean_text(question).casefold()))
    terms = {word[index:index + size] for word in words for size in range(3, 9)
             for index in range(len(word) - size + 1)}
    terms = {term for term in terms if term[0] not in "是的了把将与和及在" and term[-1] not in "的了吗呢和与"}
    frequencies = Counter()
    support = Counter()
    with closing(readonly(database)) as db:
        for lesson_id in lesson_ids:
            chunks = [row[0].casefold() for row in db.execute(
                "SELECT f.transcript FROM replay_fts f JOIN chunks c ON c.id=f.rowid WHERE c.lesson=?", (lesson_id,),
            )]
            counts = {term: count for term in terms if (count := sum(term in chunk for chunk in chunks))}
            if minimum_lessons is None:
                terms.intersection_update(counts)
                if not terms:
                    return []
            else:
                support.update(counts.keys())
            frequencies.update(counts)
    if minimum_lessons is not None:
        terms = {term for term in terms if support[term] >= minimum_lessons}
    return [(term, frequencies[term]) for term in sorted(
        terms, key=lambda term: (-len(term), -support[term], frequencies[term], term),
    )]


def shared_question_term(database, lesson_ids, question, *, minimum_lessons=None):
    """Find a short phrase from the question with literal support across the selected lessons."""
    ranked = ranked_question_terms(database, lesson_ids, question, minimum_lessons=minimum_lessons)
    return ranked[0][0] if ranked else None


def related_hits(rows, query, limit, offset, chunk_grams):
    query_terms = search_grams(query)
    if len(query_terms) < 2:
        return []
    candidates = []
    frequencies = Counter()
    for row in rows:
        terms = chunk_grams("\n".join(row[field] for field in SEARCH_FIELDS))
        if common := query_terms & terms:
            frequencies.update(common)
            candidates.append((row, len(terms), common))
    weights = {term: math.log1p(len(rows) / count) for term, count in frequencies.items()}
    candidates.sort(key=lambda item: (
        -math.fsum(weights[term] for term in item[2]) / math.sqrt(item[1]), item[0]["start"],
    ))
    return [
        search_hit(row, "related", [name for field, name in SEARCH_FIELDS.items()
                                   if any(term in row[field].casefold() for term in common)])
        | {"matched_terms": sorted(common, key=lambda term: (-weights[term], -len(term), term))[:12]}
        for row, _, common in candidates[offset:offset + limit]
    ]


def search_hit(row, match, source_types):
    return {"start": row["start"], "end": row["end"],
            "captures": json.loads(row["captures"]), "slides": json.loads(row["sources"]),
            "match": match, "source_types": source_types}


def split_subtitle_hits(db, lesson, literal, start, end, fetch_count):
    # A split is an exact term spanning two consecutive cues with little or no silence.
    if not SPLIT_TERM.fullmatch(literal) or not re.search(r"[\u3400-\u9fff]", literal):
        return []
    fragment = len(literal) - 1
    rows = db.execute(
        """WITH cues AS (
               SELECT id, start, end, corrected, lead(id) OVER timeline AS next_id,
                      lead(start) OVER timeline AS next_start, lead(end) OVER timeline AS next_end,
                      lead(corrected) OVER timeline AS next_text
                 FROM subtitles WHERE lesson=? AND (? IS NULL OR start<?)
                WINDOW timeline AS (ORDER BY start,end,id)
           )
           SELECT id,next_id,start,next_end,end
             FROM cues
            WHERE next_start>start AND next_start<=end+1.5
              AND (? IS NULL OR (end>? AND next_end>?))
              AND instr(lower(substr(corrected,?) || substr(next_text,1,?)),lower(?))>0
            ORDER BY start,end,id LIMIT ?""",
        (lesson, end, end, start, start, start, -fragment, fragment, literal, fetch_count),
    )
    return [
        {"lesson": lesson, "match": "literal", "source_types": ["transcript"],
         "start": row["start"], "end": max(row["end"], row["next_end"]),
         "captures": [], "slides": [], "subtitle_ids": [row["id"], row["next_id"]]}
        for row in rows
    ]


def short_term_candidates(db, lesson, term, start, end, limit, offset):
    """Locate possible ASR substitutions for a short term attested in this lecture."""
    attested = db.execute(
        """SELECT EXISTS(SELECT 1 FROM courseware_pages WHERE lesson=? AND instr(text,?))
               OR EXISTS(SELECT 1 FROM subtitles WHERE lesson=? AND instr(corrected,?) LIMIT 1 OFFSET 1)""",
        (lesson, term, lesson, term),
    ).fetchone()[0]
    if not attested:
        return []
    fragments = (term[:2], term[1:])
    rows = db.execute(
        """SELECT start,end,corrected FROM subtitles WHERE lesson=? AND NOT instr(corrected,?)
              AND (instr(corrected,?) OR instr(corrected,?))
              AND (? IS NULL OR end>?) AND (? IS NULL OR start<?)
            ORDER BY start,end,id LIMIT ? OFFSET ?""",
        (lesson, term, *fragments, start, start, end, end, limit, offset),
    )
    return [{"lesson": lesson, "start": row["start"], "end": row["end"], "captures": [], "slides": [],
             "source_types": ["transcript"], "match": "related", "near_term": True,
             "matched_terms": [part for part in fragments if part in row["corrected"]]} for row in rows]


def search(database, lesson, query, limit=10, offset=0, *, start=None, end=None,
           related=False, chunk_grams=search_grams):
    literal = clean_text(query).replace("\n", " ")
    if not literal or not 1 <= limit <= 50 or offset < 0:
        raise ValueError("查询词不能为空，结果数须在 1 到 50 之间，偏移量须为非负数")
    if (start is not None and not start >= 0) or (end is not None and not end > (start or 0)):
        raise ValueError("搜索时间范围无效")
    fetch_count = min(offset + limit, 2**63 - 1)
    select = SEARCH_SELECT
    scope = [lesson]
    if start is not None:
        select += " AND c.end>?"
        scope.append(start)
    if end is not None:
        select += " AND c.start<?"
        scope.append(end)
    with closing(readonly(database)) as db:
        def contains(columns):
            return "(" + " OR ".join(f"instr(lower(f.{column}), lower(?)) > 0"
                                      for column in columns) + ")"

        def lookup(value, columns, *, exclude_literal=False):
            if len(value) >= 3:
                clause = "replay_fts MATCH ?"
                params = ["{" + " ".join(columns) + '}: "' + value.replace('"', '""') + '"']
                order = "rank, c.start"
            else:
                clause = contains(columns)
                params = [value] * len(columns)
                order = "c.start"
            if exclude_literal:
                clause += " AND NOT " + contains(SEARCH_FIELDS)
                params.extend([literal] * len(SEARCH_FIELDS))
            return db.execute(select + " AND " + clause + f" ORDER BY {order} LIMIT ?",
                              (*scope, *params, fetch_count)).fetchall()

        rows = lookup(literal, SEARCH_FIELDS)
        # A literal hit in an overlapping chunk can occur outside the requested time.
        split = split_subtitle_hits(db, lesson, literal, start, end, fetch_count) if (
            not rows or start is not None or end is not None
        ) else []
        if split and not rows:
            return split[offset:offset + limit]
        pinyin_rows = []
        pinyin = ""
        if not rows or fetch_count > 1:
            convert, _ = word_converter()
            if convert and (pinyin := convert(literal)) and (not rows or pinyin != comparable(literal)):
                pinyin_rows = lookup(pinyin, ("pinyin",), exclude_literal=bool(rows))
        if related and not (rows or pinyin_rows) and len(literal) >= 4:
            return [{"lesson": lesson, **hit} for hit in related_hits(
                db.execute(select, scope).fetchall(), literal, limit, offset, chunk_grams,
            )]
        # Keep one pronunciation match near the top with a fixed order across pages.
        matches = [(row, "literal") for row in rows]
        matches[1:1] = [(row, "pinyin") for row in pinyin_rows[:1]]
        matches.extend((row, "pinyin") for row in pinyin_rows[1:])
        ordinary_start = max(0, offset - len(split))
        ordinary_end = max(0, offset + limit - len(split))
        ordinary = [
            {"lesson": lesson, **search_hit(row, match_type, [kind for field, kind in SEARCH_FIELDS.items()
                if (literal.casefold() in row[field].casefold() if match_type == "literal"
                    else any(pinyin in convert(line) for line in row[field].splitlines()))])}
            for row, match_type in matches[ordinary_start:ordinary_end]
        ]
        hits = split[offset:offset + limit] + ordinary
        if related and len(hits) < limit and re.fullmatch(r"[\u3400-\u9fff]{3}", literal):
            hits.extend(short_term_candidates(db, lesson, literal, start, end, limit - len(hits),
                                              max(0, offset - len(split) - len(matches))))
        return hits


def review(database, lesson):
    """Flag unresolved screenshots and matched slides with little subtitle overlap."""
    with closing(readonly(database)) as db:
        rows = db.execute(
            """SELECT c.page, c.times, c.chapter, c.slide, c.confidence, c.omitted_visits,
                      c.status, p.text AS slide_text,
                      (SELECT group_concat(corrected, ' ') FROM subtitles
                        WHERE lesson=c.lesson AND capture=c.page) AS transcript
                 FROM captures c LEFT JOIN courseware_pages p
                   ON p.lesson=c.lesson AND p.chapter=c.chapter AND p.page=c.slide
                WHERE c.lesson=? ORDER BY c.page""",
            (lesson,),
        )
        records = []
        for row in rows:
            item = dict(row)
            slide_text = item.pop("slide_text") or ""
            transcript = item.pop("transcript") or ""
            if item["status"] == "matched" and slide_text:
                item["text_overlap"] = round(
                    contained(comparable(slide_text), comparable(transcript)), 3
                )
                if item["text_overlap"] < 0.25:
                    item["status"] = "low_overlap"
            if item["status"] != "matched" or item["omitted_visits"]:
                item["times"] = json.loads(item["times"])
                records.append(item)
        return records


def indexed_lessons(database, *, owner=None):
    with closing(readonly(database)) as db:
        if owner is not None and db.execute(
            "SELECT 1 FROM sqlite_schema WHERE name='cached_lesson_owners'"
        ).fetchone():
            return [dict(row) for row in db.execute(
                """SELECT l.id,l.duration,l.offset_status FROM lessons l
                    LEFT JOIN cached_lesson_owners c ON c.lesson=l.id
                    WHERE c.owner IS NULL OR c.owner=? ORDER BY l.id""", (owner,),
            )]
        return [dict(row) for row in db.execute(
            "SELECT id, duration, offset_status FROM lessons ORDER BY id"
        )]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--db", type=Path, default=Path("data/replay-index.sqlite3"))
    commands = parser.add_subparsers(dest="command", required=True)
    load = commands.add_parser("import")
    load.add_argument("lesson")
    source = load.add_mutually_exclusive_group(required=True)
    source.add_argument("--source-db", type=Path)
    source.add_argument("--transcript", type=Path)
    load.add_argument("--duration", type=float)
    load.add_argument("--chapter", type=Path, action="append", default=[])
    load.add_argument("--screenshots", type=Path)
    load.add_argument("--glossary", type=Path)
    engine = load.add_mutually_exclusive_group()
    engine.add_argument("--ocr", metavar="TESSERACT")
    engine.add_argument("--vision-ocr", type=Path, metavar="EXECUTABLE")
    load.add_argument("--language", default="chi_sim+eng")
    load.add_argument("--offset", type=float)
    load.add_argument("--min-window", type=int, default=10)
    load.add_argument("--max-window", type=int, default=180)
    find = commands.add_parser("search")
    find.add_argument("lesson")
    find.add_argument("query")
    find.add_argument("--limit", type=int, default=10)
    check = commands.add_parser("review")
    check.add_argument("lesson")
    commands.add_parser("lessons")
    outline = commands.add_parser("outline")
    outline.add_argument("lesson")
    args = parser.parse_args(argv)
    try:
        if args.command == "search":
            result = search(args.db, args.lesson, args.query, args.limit)
        elif args.command == "review":
            result = review(args.db, args.lesson)
        elif args.command == "lessons":
            result = indexed_lessons(args.db)
        elif args.command == "outline":
            result = rebuild_outline(args.db, args.lesson)
        else:
            screenshot_times = course_name = None
            if args.source_db:
                segments, duration, screenshot_times, course_name = cached_transcript(
                    args.source_db, args.lesson
                )
            else:
                if args.duration is None:
                    raise ValueError("导入课堂文本需要 --duration（秒）")
                segments, duration = exported_transcript(args.transcript), args.duration
            if args.vision_ocr:
                ocr, ocr_version = versioned_ocr(args.vision_ocr.resolve())
            elif args.ocr:
                ocr, ocr_version = versioned_ocr(args.ocr, args.language)
            else:
                ocr, ocr_version = None, None
            glossary = json.loads(args.glossary.read_text(encoding="utf-8")) if args.glossary else {}
            result = import_lesson(
                args.db, args.lesson, segments, duration, chapters=args.chapter,
                screenshots=args.screenshots, glossary=glossary, ocr=ocr, ocr_version=ocr_version,
                offset=args.offset, minimum=args.min_window, maximum=args.max_window,
                screenshot_times=screenshot_times, course_name=course_name,
            )
    except (OSError, ValueError, sqlite3.Error) as exc:
        parser.exit(1, f"{exc}\n" if type(exc) is ValueError else "无法读取或处理本地回放材料\n")
    print(json_text(result))


if __name__ == "__main__":
    main()
