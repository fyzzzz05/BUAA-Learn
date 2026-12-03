"""Conservative slide matching and replay time-window assignment."""

import math
from bisect import bisect_right
from collections import defaultdict

from .replay_materials import clean_text, comparable, contained


def validate_subtitles(segments, duration):
    if not segments or not math.isfinite(duration) or duration <= 0:
        raise ValueError("课次需要有字幕及有效总时长")
    if len({row["id"] for row in segments}) != len(segments):
        raise ValueError("字幕编号重复")
    if any(not 0 <= row["start"] <= row["end"] <= duration for row in segments):
        raise ValueError("字幕时间必须在课次范围内")
    return sorted(segments, key=lambda row: (row["start"], row["end"]))


def animation_groups(pages):
    """Join adjacent slides with a stable heading and expanding body."""
    groups = []
    for page in pages:
        lines = page.text.splitlines()
        heading = comparable(lines[0]) if lines else ""
        body = comparable("".join(lines[1:]))
        if groups:
            previous = groups[-1][-1]
            prior_lines = previous.text.splitlines()
            prior_body = comparable("".join(prior_lines[1:]))
            if (
                previous.chapter == page.chapter
                and heading and prior_lines and heading == comparable(prior_lines[0])
                and len(body) > len(prior_body) >= 8
                and contained(prior_body, body) >= 0.9
            ):
                groups[-1].append(page)
                continue
        groups.append([page])
    return groups


def match_captures(captures, groups):
    candidates = [
        (group[-1], [comparable(page.text + "\n" + (page.ocr or "")) for page in group])
        for group in groups
    ]
    result = {}
    for capture in captures:
        query = comparable(capture.ocr or "")
        if len(query) < 8 or not candidates:
            result[capture.number] = (None, None, 0.0, "needs_review")
            continue
        scores = sorted(
            (
                (max(contained(query, text) for text in variants), slide.chapter, slide.number)
                for slide, variants in candidates
            ),
            reverse=True,
        )
        score, chapter, slide = scores[0]
        second = scores[1][0] if len(scores) > 1 else 0.0
        status = "matched" if score >= 0.72 and score - second >= 0.12 else "needs_review"
        result[capture.number] = (chapter, slide, score, status)
    return result


def visit_windows(captures, duration):
    visits = sorted((time, capture.number) for capture in captures for time in capture.times)
    if any(not 0 <= time <= duration for time, _ in visits):
        raise ValueError("截图时间超过课次范围")
    # Different images can share a whole-second timestamp in the exported PDF.
    # Keep those pages in the capture table. Assign no page to the ambiguous interval.
    at_time = defaultdict(set)
    for time, page in visits:
        if time < duration:
            at_time[time].add(page)
    at_time.setdefault(0, set())
    starts = sorted(at_time)
    return [
        (start, end, next(iter(at_time[start])) if len(at_time[start]) == 1 else None)
        for start, end in zip(starts, [*starts[1:], duration])
    ]


def midpoint(row):
    return (row["start"] + row["end"]) / 2


def estimate_offset(windows, segments, slide_texts):
    """Only accept an offset when multiple slide changes support it."""
    boundaries = {
        start: (slide_texts.get(windows[i - 1][2]), slide_texts.get(capture))
        for i, (start, _, capture) in enumerate(windows) if i
    }
    evidence = []
    for start, pair in boundaries.items():
        before, after = pair
        if not before or not after or before == after:
            continue
        votes = []
        for row in segments:
            middle = midpoint(row)
            if abs(middle - start) > 15:
                continue
            text = comparable(clean_text(row["text"]))
            if len(text) < 6:
                continue
            a, b = contained(text, before), contained(text, after)
            if max(a, b) >= 0.4 and abs(a - b) >= 0.3:
                votes.append((middle - start, b > a))
        # Only count transitions with useful evidence on both sides.
        if {after for _, after in votes} == {False, True}:
            evidence.append(votes)
    if len(evidence) < 5:
        return 0, "unverified"
    scores = {
        shift: sum(
            sum((delta + shift >= 0) == after for delta, after in votes) / len(votes)
            for votes in evidence
        )
        for shift in range(-15, 16)
    }
    best = max(scores.values())
    winners = [shift for shift, score in scores.items() if score == best]
    shift = min(winners, key=abs)
    if 0 in winners or best - scores[0] < len(evidence) * 0.15 or shift in (-15, 15):
        return 0, "unverified"
    return shift, "estimated"


def time_chunks(windows, segments, offset, minimum, maximum):
    if not 0 < minimum <= maximum:
        raise ValueError("时间窗必须满足 0 < 最短 ≤ 最长")
    coalesced = []
    pending = []
    for left, right, capture in windows:
        pending.append((left, right, capture))
        if right - left < minimum:
            continue
        coalesced.append(pending)
        pending = []
    if pending:
        coalesced.append(pending)

    blocks = []
    for spans in coalesced:
        block = []
        end = spans[0][0] + maximum
        for left, right, capture in spans:
            while right >= end:
                block.append((left, end, capture))
                blocks.append(block)
                block = []
                left, end = end, end + maximum
            if left < right:
                block.append((left, right, capture))
        if block:
            blocks.append(block)

    starts = [block[0][0] for block in blocks]
    members = [[] for _ in blocks]
    duration = windows[-1][1]
    for row in segments:
        center = min(max(midpoint(row) + offset, 0), duration)
        members[bisect_right(starts, center) - 1].append(row)
    return list(zip(blocks, members))
