"""Hydrate verified local evidence into structured Intelligent UI blocks for the assistant."""

import re
from urllib.parse import urlsplit

PPT_INTENT = re.compile(r"PPT|课件|截图|幻灯片|图表|公式|哪一?页|核对", re.IGNORECASE)
CLIP_INTENT = re.compile(r"原话|原文|原句|逐字|例子|举例|怎么说|提到|在哪|几分")
HEADING_COLON = re.compile(r"^([^：:\n]{2,32})[：:]\s*(.+)$", re.S)


def _safe_media_url(value, *, video=False):
    url = urlsplit(value or "")
    if (
        url.scheme == "https"
        and url.netloc == "resource.msa.buaa.edu.cn"
        and not url.query
        and not url.fragment
        and (not video or url.path.lower().endswith(".mp4"))
    ):
        return value
    return None


def _pick_video(materials, start=None):
    if not materials:
        return None
    for item in sorted(materials.get("videos", []), key=lambda row: row.get("type") != "教师"):
        if start is not None and item.get("duration") and start >= item["duration"]:
            continue
        if url := _safe_media_url(item.get("url"), video=True):
            return url
    return None


def _pick_slide_in_range(materials, start=None, end=None):
    if not materials:
        return None, None
    slides = [
        (float(slide["start"]), url)
        for slide in materials.get("slides", [])
        if slide.get("start") is not None and (url := _safe_media_url(slide.get("url")))
    ]
    if not slides:
        return None, None
    slides.sort(key=lambda item: item[0])
    if start is not None and end is not None and end > start:
        in_range = [item for item in slides if start - 3 <= item[0] <= end + 3]
        if in_range:
            return in_range[0][1], in_range[0][0]
    if start is not None:
        prior = [item for item in slides if item[0] <= start + 5]
        if prior:
            return prior[-1][1], prior[-1][0]
        nearest = min(slides, key=lambda item: abs(item[0] - start))
        if abs(nearest[0] - start) <= 60:
            return nearest[1], nearest[0]
    return None, None


def _split_heading_and_body(text, fallback_title):
    cleaned = (text or "").strip()
    if "\n" in cleaned:
        first, rest = cleaned.split("\n", 1)
        first = first.strip()
        rest = rest.strip()
        if 1 <= len(first) <= 60 and rest:
            return first, rest
    if match := HEADING_COLON.match(cleaned):
        return match.group(1).strip(), match.group(2).strip()
    return fallback_title, cleaned


def _section_time_bounds(section, citations, part_meta=None):
    if part_meta and part_meta.get("start") is not None:
        return part_meta.get("start"), part_meta.get("end")
    starts = []
    ends = []
    for eid in section.evidence_ids:
        src = citations.get(eid)
        if not src:
            continue
        if src.get("start") is not None:
            starts.append(src["start"])
        if src.get("end") is not None:
            ends.append(src["end"])
    if not starts:
        return None, None
    return min(starts), (max(ends) if ends else None)


def _section_lessons(section, citations):
    lessons = []
    for eid in section.evidence_ids:
        src = citations.get(eid)
        if src and src.get("lesson_id") and src["lesson_id"] not in lessons:
            lessons.append(src["lesson_id"])
    return lessons


def _format_slide_label(src):
    if src.get("chapter") and src.get("slide"):
        return f"第 {src['chapter']} 章 P.{src['slide']}"
    if src.get("slide"):
        return f"课件 P.{src['slide']}"
    if src.get("screenshot_page"):
        return f"PPT P.{src['screenshot_page']}"
    if src.get("type") == "diagram_ocr":
        return "课件图表"
    return "PPT 画面"


def _slide_caption(src, sections):
    eid = src.get("id")
    for section in sections:
        if eid in section.evidence_ids:
            first_line = section.text.strip().splitlines()[0]
            if first_line:
                return first_line[:110]
    text = (src.get("text") or "").strip().splitlines()
    return text[0][:110] if text else ""


def _build_quiz_block(record_id, sections, *, hidden=False):
    items = []
    for idx, section in enumerate(sections, 1):
        question = getattr(section, "_practice_question", None)
        answer_text = ""
        if question:
            prefix = f"{question}\n参考答案："
            if section.text.startswith(prefix):
                answer_text = section.text[len(prefix):].strip()
        elif "\n参考答案：" in section.text:
            question, answer_text = section.text.split("\n参考答案：", 1)
            question = question.strip()
            answer_text = answer_text.strip()
        else:
            question = section.text.strip()

        if hidden:
            items.append({
                "index": idx,
                "question": question,
                "revealed": False,
            })
        else:
            items.append({
                "index": idx,
                "question": question,
                "answer": answer_text,
                "evidence_ids": list(section.evidence_ids),
                "revealed": False,
            })
    return {
        "id": f"quiz-{record_id}",
        "type": "quiz_card",
        "record_id": record_id,
        "hidden_on_server": hidden,
        "items": items,
    }


def build_revealed_quiz_blocks(record_id, saved_practice):
    """Build revealed quiz_card blocks from a saved replay_practice payload."""
    answer_data = saved_practice.get("answer") or {}
    raw_sections = answer_data.get("sections") or []
    items = []
    for idx, sec in enumerate(raw_sections, 1):
        text = (sec.get("text") or "").strip()
        if "\n参考答案：" in text:
            question, ans = text.split("\n参考答案：", 1)
        else:
            question, ans = text, ""
        items.append({
            "index": idx,
            "question": question.strip(),
            "answer": ans.strip(),
            "evidence_ids": list(sec.get("evidence_ids") or []),
            "revealed": True,
        })
    if not items:
        return []
    return [{
        "id": f"quiz-{record_id}",
        "type": "quiz_card",
        "record_id": record_id,
        "hidden_on_server": False,
        "items": items,
    }]


def _build_lesson_outline_block(
    turn, sections, citations, materials_by_lesson, lesson_sections_meta, is_platform
):
    lesson_ids = []
    for section in sections:
        for lid in _section_lessons(section, citations):
            if lid not in lesson_ids:
                lesson_ids.append(lid)
    if len(lesson_ids) != 1:
        return None, []
    lesson_id = lesson_ids[0]
    lesson_row = turn.lesson(lesson_id) or {}
    materials = materials_by_lesson.get(lesson_id) or {}
    psummary = materials.get("platform_summary") or {}
    brief_meta = getattr(turn, "brief_meta", {}).get(lesson_id) or {}
    course_id = turn.scope.get("course_id")

    part_by_index = {
        item["section_index"]: item
        for item in (lesson_sections_meta or [])
        if item.get("section_index") is not None
    }

    overview = ""
    chapter_sections = []
    for idx, section in enumerate(sections):
        types = {citations[eid]["type"] for eid in section.evidence_ids if eid in citations}
        start, end = _section_time_bounds(section, citations, part_by_index.get(idx))
        if idx == 0 and start is None and len(sections) >= 2 and (
            types == {"platform_summary"} or not part_by_index.get(idx)
        ):
            overview = section.text.strip()
            continue
        chapter_sections.append((idx, section, start, end))

    if not chapter_sections:
        chapter_sections = [
            (idx, section, *_section_time_bounds(section, citations, part_by_index.get(idx)))
            for idx, section in enumerate(sections)
        ]
        overview = ""

    items = []
    for pos, (idx, section, start, end) in enumerate(chapter_sections, 1):
        title, summary = _split_heading_and_body(section.text, f"第 {pos} 部分")
        slide_image = None
        slide_time = None
        for eid in section.evidence_ids:
            src = citations.get(eid) or {}
            if src.get("image"):
                slide_image = src["image"]
                slide_time = src.get("screenshot_time") or src.get("start")
                break
        if not slide_image:
            slide_image, slide_time = _pick_slide_in_range(materials, start, end)
        items.append({
            "index": pos,
            "title": title,
            "summary": summary,
            "start": start,
            "end": end,
            "evidence_ids": list(section.evidence_ids),
            "slide_image": slide_image,
            "slide_time": slide_time,
            "video_url": _pick_video(materials, start),
        })

    used_types = {src["type"] for src in citations.values()}
    if is_platform or "platform_chapter" in used_types or "platform_summary" in used_types:
        source_label = "智学北航摘要"
    elif "lesson_note" in used_types:
        source_label = "本地时间轴笔记"
    else:
        source_label = brief_meta.get("source_label") or "课堂提纲"

    if not overview and brief_meta.get("overview"):
        overview = brief_meta["overview"]
    keywords = list(brief_meta.get("keywords") or psummary.get("keywords") or [])[:8]

    block = {
        "id": f"outline-{lesson_id}",
        "type": "lesson_outline",
        "lesson_id": lesson_id,
        "course_id": course_id,
        "title": lesson_row.get("title") or turn.scope.get("label") or "本讲目录",
        "source_label": source_label,
        "overview": overview,
        "keywords": keywords,
        "duration": lesson_row.get("duration"),
        "items": items,
    }
    return block, []


def _build_course_map_block(turn, sections, citations, materials_by_lesson):
    course_id = turn.scope.get("course_id")
    course_name = turn.scope.get("course") or turn.scope.get("label") or "当前课程"
    indexed_count = len(turn.scope.get("lessons", []))
    unindexed_count = turn.scope.get("unindexed_lessons", 0)

    lead_sections = []
    lesson_items = {}
    lesson_order = []

    for section in sections:
        lids = _section_lessons(section, citations)
        if len(lids) == 1:
            lid = lids[0]
            if lid not in lesson_items:
                lesson_order.append(lid)
                lesson_row = turn.lesson(lid) or {}
                materials = materials_by_lesson.get(lid) or {}
                psummary = materials.get("platform_summary") or {}
                start, _ = _section_time_bounds(section, citations)
                lesson_items[lid] = {
                    "lesson_id": lid,
                    "title": lesson_row.get("title") or citations[section.evidence_ids[0]].get("lesson") or lid,
                    "date": (lesson_row.get("date") or "")[:10],
                    "summary": section.text.strip(),
                    "keywords": (psummary.get("keywords") or [])[:4],
                    "evidence_ids": list(section.evidence_ids),
                    "start": start,
                }
            else:
                existing = lesson_items[lid]
                existing["summary"] = f"{existing['summary']}\n{section.text.strip()}"
                existing["evidence_ids"] = list(dict.fromkeys([*existing["evidence_ids"], *section.evidence_ids]))
        else:
            lead_sections.append(section)

    if len(lesson_order) >= 2:
        items = [lesson_items[lid] for lid in lesson_order]
        block = {
            "id": f"course-map-{course_id or 'scope'}",
            "type": "course_map",
            "course_id": course_id,
            "course": course_name,
            "indexed_count": indexed_count,
            "unindexed_count": unindexed_count,
            "items": items,
        }
        return block, lead_sections

    # Broad thematic overview across multiple lessons: keep prose, attach compact lesson index.
    all_lids = []
    for section in sections:
        for lid in _section_lessons(section, citations):
            if lid not in all_lids:
                all_lids.append(lid)
    if len(all_lids) < 2:
        return None, sections

    items = []
    for lid in all_lids:
        lesson_row = turn.lesson(lid) or {}
        materials = materials_by_lesson.get(lid) or {}
        psummary = materials.get("platform_summary") or {}
        eids = [
            eid for eid, src in citations.items()
            if src.get("lesson_id") == lid
        ]
        starts = [citations[eid]["start"] for eid in eids if citations[eid].get("start") is not None]
        summary = (psummary.get("overview") or "")[:140]
        if not summary and eids:
            summary = (citations[eids[0]].get("text") or "")[:140]
        items.append({
            "lesson_id": lid,
            "title": lesson_row.get("title") or (citations[eids[0]].get("lesson") if eids else lid),
            "date": (lesson_row.get("date") or "")[:10],
            "summary": summary,
            "keywords": (psummary.get("keywords") or [])[:4],
            "evidence_ids": eids[:4],
            "start": min(starts) if starts else None,
        })
    block = {
        "id": f"course-map-{course_id or 'scope'}",
        "type": "course_map",
        "course_id": course_id,
        "course": course_name,
        "indexed_count": indexed_count,
        "unindexed_count": unindexed_count,
        "items": items,
    }
    return block, sections


def _build_slide_deck_block(turn, sections, citations, materials_by_lesson, *, prefer_outline_only=False, question=""):
    ppt_types = {"ppt_ocr", "courseware", "diagram_ocr"}
    explicit_ppt = bool(PPT_INTENT.search(question)) or any(
        step.get("tool") in {"ppt", "slide"} for step in turn.steps
    )
    items = []
    seen = set()

    for eid, src in citations.items():
        if src.get("type") == "attachment":
            continue
        is_ppt_source = src.get("type") in ppt_types
        image = src.get("image")
        if not is_ppt_source:
            if prefer_outline_only and not explicit_ppt:
                continue
            if not image:
                continue
        lesson_id = src.get("lesson_id")
        materials = materials_by_lesson.get(lesson_id) or {}
        if not image and src.get("start") is not None:
            image, _ = _pick_slide_in_range(materials, src.get("start"), src.get("end"))
        if not is_ppt_source and not image:
            continue
        dedupe_key = (
            lesson_id,
            image or (src.get("chapter"), src.get("slide"), src.get("screenshot_page"), src.get("start")),
        )
        if dedupe_key in seen:
            continue
        seen.add(dedupe_key)
        items.append({
            "evidence_id": eid,
            "lesson_id": lesson_id or "",
            "course_id": src.get("course_id") or turn.scope.get("course_id"),
            "lesson_title": src.get("lesson") or "",
            "label": _format_slide_label(src),
            "start": src.get("screenshot_time") if src.get("screenshot_time") is not None else src.get("start"),
            "end": src.get("end"),
            "image": image,
            "caption": _slide_caption(src, sections),
            "ocr_text": (src.get("text") or "")[:360] if is_ppt_source else "",
            "nearby": bool(src.get("nearby")),
            "video_url": src.get("ppt_video") or src.get("video") or _pick_video(materials, src.get("start")),
        })
        if len(items) >= 6:
            break

    if not items:
        return None
    compare_mode = len(items) == 2 and any(item["nearby"] for item in items)
    return {
        "id": "slide-deck",
        "type": "slide_deck",
        "title": "相邻 PPT 画面对照" if compare_mode else "相关课件与 PPT 画面",
        "compare_mode": compare_mode,
        "items": items,
    }


def _build_transcript_clip_block(turn, sections, citations, materials_by_lesson, *, question=""):
    quotes_by_eid = {}
    for section in sections:
        for quote in getattr(section, "quotes", None) or []:
            quotes_by_eid.setdefault(quote.evidence_id, quote.text)

    wants_clip = bool(quotes_by_eid) or bool(CLIP_INTENT.search(question)) or bool(turn.replay_window)
    if not wants_clip:
        return None

    candidate_eids = list(quotes_by_eid.keys())
    if not candidate_eids:
        candidate_eids = [
            eid for eid, src in citations.items()
            if src.get("type") == "transcript" and src.get("start") is not None
        ]

    items = []
    seen = set()
    for eid in candidate_eids:
        if eid in seen:
            continue
        src = citations.get(eid)
        if not src or src.get("type") != "transcript":
            continue
        seen.add(eid)
        lesson_id = src.get("lesson_id") or ""
        materials = materials_by_lesson.get(lesson_id) or {}
        slide_image = src.get("image")
        if not slide_image and src.get("start") is not None:
            slide_image, _ = _pick_slide_in_range(materials, src.get("start"), src.get("end"))
        items.append({
            "evidence_id": eid,
            "lesson_id": lesson_id,
            "course_id": src.get("course_id") or turn.scope.get("course_id"),
            "lesson_title": src.get("lesson") or "",
            "start": src.get("start"),
            "end": src.get("end"),
            "text": src.get("text") or "",
            "highlight": quotes_by_eid.get(eid, ""),
            "slide_image": slide_image,
            "video_url": src.get("video") or _pick_video(materials, src.get("start")),
        })
        if len(items) >= 5:
            break

    if not items:
        return None
    return {
        "id": "transcript-clips",
        "type": "transcript_clip",
        "title": "课堂原话出处" if quotes_by_eid else "对应课堂原话",
        "items": items,
    }


def _build_deadline_list_block(turn, citations):
    task_meta = getattr(turn, "task_meta", {}) or {}
    items = []
    seen = set()
    for eid, src in citations.items():
        if src.get("type") != "lesson_task":
            continue
        meta = task_meta.get(eid) or {}
        dedupe = meta.get("task_id") or (meta.get("lesson_id"), meta.get("text") or src.get("text"))
        if dedupe in seen:
            continue
        seen.add(dedupe)
        raw_text = meta.get("text") or src.get("text") or ""
        kind = meta.get("kind") or ("notice" if raw_text.startswith(("事项：", "[重要事项]")) else "assignment")
        items.append({
            "evidence_id": eid,
            "kind": kind,
            "task_id": meta.get("task_id"),
            "lesson_id": meta.get("lesson_id") or src.get("lesson_id"),
            "course_id": src.get("course_id") or turn.scope.get("course_id"),
            "lesson_title": meta.get("lesson_title") or src.get("lesson") or "",
            "text": raw_text,
            "deadline": meta.get("deadline") or "",
            "done": bool(meta.get("done", False)),
        })
    if not items:
        return None
    return {
        "id": "deadline-list",
        "type": "deadline_list",
        "title": "作业与考核清单",
        "items": items,
    }


def build_ui_blocks(
    turn,
    answer,
    citations,
    materials_by_lesson,
    *,
    record_id,
    question="",
    lesson_sections=None,
    is_platform_lesson=False,
    practice_hidden=False,
):
    """Build hydrated Intelligent UI blocks from a verified Answer and local citations."""
    sections = list(answer.sections)
    if not sections:
        return []

    blocks = []

    # 1. Interactive Practice Quiz
    is_practice = practice_hidden or any(
        getattr(section, "_practice_question", None) for section in sections
    )
    if is_practice:
        blocks.append(_build_quiz_block(record_id, sections, hidden=practice_hidden))
        return blocks

    used_tools = {step.get("tool") for step in turn.steps}
    used_types = {src.get("type") for src in citations.values()}
    distinct_lessons = {
        src.get("lesson_id") for src in citations.values() if src.get("lesson_id")
    }

    outline_block = None
    course_map_block = None
    remaining_sections = sections

    # 2. Single-lesson Outline / TOC
    wants_lesson_outline = (
        is_platform_lesson
        or bool(lesson_sections)
        or (
            len(distinct_lessons) == 1
            and len(sections) >= 2
            and (
                bool(used_tools & {"outline", "lesson_sections", "platform_chapters", "lesson_brief"})
                or bool(used_types & {"platform_chapter", "lesson_note"})
            )
        )
    )
    if wants_lesson_outline:
        outline_block, remaining_sections = _build_lesson_outline_block(
            turn, sections, citations, materials_by_lesson, lesson_sections, is_platform_lesson
        )

    # 3. Multi-lesson Course Knowledge Map
    if outline_block is None and (
        turn.course_overview
        or bool(used_tools & {"course_digest", "course_outline"})
        or len(distinct_lessons) >= 2
    ):
        course_map_block, remaining_sections = _build_course_map_block(
            turn, sections, citations, materials_by_lesson
        )

    # 4. Primary prose + primary structured block
    if remaining_sections:
        blocks.append({
            "id": "prose-main",
            "type": "prose",
            "sections": [section.model_dump() for section in remaining_sections],
        })
    if outline_block is not None:
        blocks.append(outline_block)
    if course_map_block is not None:
        blocks.append(course_map_block)

    # 5. Interactive Deadlines / Tasks Checklist
    if "lesson_task" in used_types:
        if deadline_block := _build_deadline_list_block(turn, citations):
            blocks.append(deadline_block)

    # 6. Companion Slide Deck (PPT / Courseware / Screenshot comparison)
    if slide_block := _build_slide_deck_block(
        turn,
        sections,
        citations,
        materials_by_lesson,
        prefer_outline_only=outline_block is not None,
        question=question,
    ):
        blocks.append(slide_block)

    # 7. Companion Transcript Clips (verbatim quotes or time-focused transcript lookups)
    if outline_block is None:
        if clip_block := _build_transcript_clip_block(
            turn, sections, citations, materials_by_lesson, question=question
        ):
            blocks.append(clip_block)

    return blocks
