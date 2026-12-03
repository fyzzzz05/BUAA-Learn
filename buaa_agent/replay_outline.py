"""Build a local, extractive outline whose references point to indexed subtitles."""

import math
import re
from collections import Counter

OUTLINE_VERSION = 2
PARTS = 6
MAX_EXCERPTS = 8
WORD = re.compile(r"[\u3400-\u9fff]+|[a-zA-Z]{3,}")


def terms(text):
    for word in WORD.findall(text.lower()):
        if word.isascii():
            yield word
            continue
        yield from (word[i:i + 2] for i in range(len(word) - 1))


def build_outline(rows):
    """Pick an anchor and nearby subtitles in each part of the spoken timeline."""
    rows = [row for row in rows if row["corrected"].strip()]
    if not rows:
        return []
    first = rows[0]["start"]
    last = max(row["end"] for row in rows)
    width = max((last - first) / PARTS, 45)
    # Prefer real slide transitions when the index has text for those pages.
    # Long stretches without slides still need separate, time-ordered samples.
    groups = []
    previous = None
    for index, row in enumerate(rows):
        time_band = min(int((row["start"] - first) // width), PARTS - 1)
        key = ("page", row["capture"]) if row["page_text"] else ("time", time_band)
        if previous != key:
            groups.append([])
            previous = key
        groups[-1].append(index)
    if len(groups) > PARTS:
        merged = [[] for _ in range(PARTS)]
        for index, group in enumerate(groups):
            merged[index * PARTS // len(groups)].extend(group)
        groups = merged
    vocabulary = [set(terms(row["corrected"])) for row in rows]
    frequency = Counter(term for words in vocabulary for term in words)

    parts = []
    for position, group in enumerate(groups):
        if not group:
            continue
        local = Counter(term for index in group for term in vocabulary[index])

        def score(index):
            words = vocabulary[index]
            weight = sum(
                math.log1p(local[term] - 1) * math.log1p(len(rows) / frequency[term])
                for term in sorted(words)
            )
            return weight / math.sqrt(max(len(words), 1)), min(len(words), 45), -index

        anchor = max(group, key=score)
        center = rows[anchor]
        nearby = [i for i in group if abs(rows[i]["start"] - center["start"]) <= 25
                  and (not center["page_text"] or rows[i]["capture"] == center["capture"])]
        selected = sorted(sorted(nearby, key=lambda i: (abs(i - anchor), i))[:MAX_EXCERPTS])
        parts.append({
            "position": position + 1,
            "start": rows[group[0]]["start"],
            "end": max(rows[i]["end"] for i in group),
            **({"capture": center["capture"]} if center["page_text"] else {}),
            "subtitle_ids": [rows[i]["id"] for i in selected],
        })
    return parts


def outline_rows(db, lesson):
    return db.execute(
        """SELECT s.id,s.start,s.end,s.corrected,s.capture,
                  coalesce(nullif(p.text,''),nullif(c.ocr,'')) AS page_text
             FROM subtitles s LEFT JOIN captures c ON c.lesson=s.lesson AND c.page=s.capture
             LEFT JOIN courseware_pages p ON c.status='matched' AND p.lesson=c.lesson
                   AND p.chapter=c.chapter AND p.page=c.slide
            WHERE s.lesson=? ORDER BY s.start,s.end,s.id""",
        (lesson,),
    ).fetchall()
