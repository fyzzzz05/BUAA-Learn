"""Compact model request evidence without changing its local source records."""

import json
from itertools import groupby

RECENT_EVIDENCE_CHARS = 9_000


def source_characters(row):
    return len(row["text"]) + len(row.get("corrected", ""))


def evidence_locator(row):
    keys = ("id", "lesson_id", "type", "start", "end", "chapter", "slide",
            "screenshot_page", "filename", "page")
    return {key: row[key] for key in keys if key in row}


def pack_evidence(sources):
    packed = []
    for _, consecutive in groupby(sources, key=tuple):
        batch = list(consecutive)
        first = batch[0]
        common = {key: value for key, value in first.items() if all(row[key] == value for row in batch)}
        columns = [key for key in first if key not in common]
        packed.append({"shared": common, "fields": columns, "rows": [
            [row[key] for key in columns] for row in batch
        ]})
    return packed


def unpack_evidence(groups):
    for group in groups:
        for row in group["rows"]:
            yield {**group["shared"], **dict(zip(group["fields"], row, strict=True))}


def compact_evidence_payloads(payloads, retained):
    """Keep recent sources and their text, sharing repeated fields in older tool results."""
    result = list(payloads)
    visible = set()
    kept_characters = 0
    for index in range(len(result) - 1, -1, -1):
        payload = result[index]
        recent = kept_characters < RECENT_EVIDENCE_CHARS
        sources = []
        archived = []
        for row in payload["replay_evidence"]:
            key = row["id"]
            if key not in visible and (recent or key in retained):
                sources.append(row)
                visible.add(key)
                kept_characters += source_characters(row)
            else:
                archived.append(evidence_locator(row))
        if archived:
            payload = {**payload, "replay_evidence": sources, "archived_evidence": archived}
        if index < len(result) - 1 and len(sources) >= 3:
            packed = pack_evidence(sources)
            if len(json.dumps(packed, ensure_ascii=False)) < len(json.dumps(sources, ensure_ascii=False)):
                payload = {**payload, "replay_evidence": [], "packed_evidence": packed}
        result[index] = payload
    return result
