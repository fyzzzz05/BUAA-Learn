"""Resolve explicit course references before the agent reads any material."""

import re
from dataclasses import dataclass
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo

NUMBERS = r"[0-9一二三四五六七八九十两零〇]{1,3}"
NUMBERED_LESSON = re.compile(rf"(第{NUMBERS}(?:[、，,和及与到至]第?{NUMBERS})*)[周讲]")
LESSON_DATE = re.compile(r"(?<!\d)(?:(\d{4})[-/年])?(\d{1,2})[-/月](\d{1,2})(?:日|号)?(?!\d|秒|分钟|小时)")
DIGITS = dict(zip("零一二三四五六七八九", range(10)))
DIGITS.update({"〇": 0, "两": 2})
FOLLOWUP_REFERENCE = re.compile(
    r"刚才|刚刚|上一(?:轮|条|个回答)|(?:前面|之前)(?:说|提)|"
    r"(?:这|那)(?:一)?(?:段|句(?:话)?|个(?:例子|概念|方法))|^(?:那|老师的)?(?:原话|原文)呢"
)
SOURCE_QUOTE_REQUEST = re.compile(r"原话|逐字|原句|怎么说的|原文")
VERBATIM_REQUEST = re.compile(
    r"逐字|一字不差|(?:原话|原句)(?!(?:的)?(?:意思|大意|含义|怎么理解|如何理解|是什么意思))"
    r"|(?:引用|照录|摘录)[^。！？!?]{0,24}原文|原文(?:呢|是什么)"
)
NO_VERBATIM = re.compile(
    r"(?:[别不]|不用|不要|无需|无须|不必|请勿)(?:逐字|(?:直接)?(?:引用|照搬|照抄)?(?:原文|原话|原句)"
    r"|(?:复述|照录|展示|写出)(?:原文|原话|原句|口令|密码|验证码|密钥))"
)
BARE_QUOTE_FOLLOWUP = re.compile(
    r"^(?:(?:刚才|刚刚|上一轮|上一条)(?:的)?)?(?:这段|那段|这句|那句)?(?:的)?"
    r"(?:老师的?)?(?:原话|原文|原句)(?:呢|是什么)?[？?。！!]*$"
)


@dataclass(frozen=True)
class LessonSelection:
    lessons: tuple[dict, ...] = ()
    missing: tuple[str, ...] = ()
    clarification: str = ""
    standalone_choice: bool = False


def is_replay_followup(question):
    return bool(FOLLOWUP_REFERENCE.search(question) or BARE_QUOTE_FOLLOWUP.fullmatch(re.sub(r"\s+", "", question)))


def asks_for_verbatim(question):
    compact = re.sub(r"\s+", "", question)
    return bool(VERBATIM_REQUEST.search(compact) and not avoids_verbatim(compact))


def avoids_verbatim(question):
    return bool(NO_VERBATIM.search(re.sub(r"\s+", "", question)))


def lesson_number(value):
    if value.isdecimal():
        return int(value)
    tens, ten, units = value.partition("十")
    if ten:
        return 10 * DIGITS.get(tens, 1) + DIGITS.get(units, 0)
    return DIGITS.get(value)


def lesson_label(row):
    date = (row.get("date") or "")[:10]
    return f"{row['title']}（{date}）" if date else row["title"]


SHANGHAI = ZoneInfo("Asia/Shanghai")
RELATIVE_LESSON = re.compile(r"今天(?:的)?(?:这节)?课|今日(?:的)?课|昨天(?:的)?课|上(?:一)?(?:节课|堂课|讲)|上次(?:的)?课")


def relative_selection(compact, catalog, focus, current):
    reference = RELATIVE_LESSON.search(compact)
    if not reference:
        return None
    dates = {}
    for row in catalog:
        try:
            date = datetime.fromisoformat(row.get("date") or "")
        except ValueError:
            continue
        dates[row["id"]] = date.astimezone(SHANGHAI) if date.tzinfo else date.replace(tzinfo=SHANGHAI)
    label = reference[0]
    if label.startswith("上"):
        before = dates.get(focus, current)
        prior = [date for date in dates.values() if date < before]
        latest = max(prior, default=None)
        ids = {key for key, date in dates.items() if date == latest}
    else:
        day = current.date() - timedelta(days=int(label.startswith("昨天")))
        ids = {key for key, date in dates.items() if date.date() == day}
    selected = tuple(row for row in catalog if row["id"] in ids)
    if len(selected) > 1 and not re.search(r"全部|所有|分别|每[一节讲]", compact):
        return LessonSelection(clarification=ask_which_lesson(selected))
    if not selected:
        return LessonSelection(missing=(label,))
    return LessonSelection(lessons=selected, standalone_choice=label == compact.strip("。！？!?"))


def lesson_selection(question, catalog, recent_turns, *, asks_for_one, entry_lesson=None, current=None):
    compact = re.sub(r"\s+", "", question)
    numbered = list(NUMBERED_LESSON.finditer(compact))
    dates = [match for match in LESSON_DATE.finditer(compact)
             if match.group(1) or "月" in match[0] or asks_for_one or
             (recent_turns and recent_turns[-1].get("needs_lesson"))]
    by_id = {row["id"]: row for row in catalog}
    named = [row for row in catalog if (title := re.sub(r"\s+", "", row["title"]))
             and len(title) >= 3 and title in compact]
    # A full title or date can disambiguate a week with multiple sessions.
    matches = {row["id"] for row in named}
    missing = []
    groups = []
    for match in dates:
        year, month, day = match.groups()
        suffix = f"{int(month):02}-{int(day):02}"
        candidates = {row["id"] for row in catalog if (date := (row.get("date") or "")[:10])
                      and date.endswith(suffix) and (not year or date.startswith(year + "-"))}
        groups.append((match[0], candidates))
        matches.update(candidates)
    specific = set(matches)
    for match in numbered:
        unit = match[0][-1]
        values = re.split(r"([到至])", match[1])
        criteria = {lesson_number(value) for value in re.findall(NUMBERS, match[1])}
        for index in range(1, len(values), 2):
            start_value = re.findall(NUMBERS, values[index - 1])[-1]
            end_value = re.findall(NUMBERS, values[index + 1])[0]
            start_number, end_number = lesson_number(start_value), lesson_number(end_value)
            if start_number is not None and end_number is not None:
                criteria.update(range(start_number, end_number + 1))
        for number in sorted(value for value in criteria if value is not None):
            candidates = {
                row["id"] for row in catalog
                if any(label[0][-1] == unit and lesson_number(label[1][1:]) == number
                       for label in NUMBERED_LESSON.finditer(row["title"]))
            }
            groups.append((f"第{number}{unit}", candidates & specific or candidates))
    for label, candidates in groups:
        matches.update(candidates)
        if not candidates:
            missing.append(label)

    selected = tuple(row for row in catalog if row["id"] in matches)
    choice = re.sub(r"^(?:就|是|我指(?:的是)?)", "", compact.strip("。！!？?，,")).removesuffix("的")
    standalone = any(choice == re.sub(r"\s+", "", row["title"]) for row in selected) or any(
        choice == match[0] for match in [*numbered, *dates]
    )
    if selected or missing:
        # An explicit plural selection is kept plural. One week alone may need clarification.
        selectors = {frozenset(candidates) for _, candidates in groups}
        if (asks_for_one or standalone) and len(selected) > 1 and len(selectors) <= 1 and not missing:
            return LessonSelection(clarification=ask_which_lesson(selected), standalone_choice=standalone)
        return LessonSelection(selected, tuple(dict.fromkeys(missing)), standalone_choice=standalone)
    previous = recent_turns[-1] if recent_turns else {}
    focus = previous.get("focus_lesson")
    if entry_lesson and (not focus or previous.get("entry_lesson") != entry_lesson):
        focus = entry_lesson
    relative = relative_selection(compact, catalog, focus, current or datetime.now(SHANGHAI))
    if relative is not None:
        return relative
    if entry_lesson and focus in by_id:
        return LessonSelection((by_id[focus],))
    if not asks_for_one:
        return LessonSelection()
    if recent_turns:
        previous = recent_turns[-1]
        focus = previous.get("focus_lesson")
        if focus in by_id:
            return LessonSelection((by_id[focus],))
    if len(catalog) == 1:
        return LessonSelection((catalog[0],))
    return LessonSelection(clarification=ask_which_lesson(catalog))


def ask_which_lesson(rows):
    if 1 < len(rows) <= 3:
        return f"你指哪一讲？{'、'.join(map(lesson_label, rows))}。"
    return "你指哪一讲？可以告诉我上课日期或课次名称。"
