"""Interpret playback time references without mistaking lesson durations for timestamps."""

import re
from dataclasses import dataclass

from .replay_scope import is_replay_followup, lesson_number

NUMBER = r"(?:\d{1,4}(?:\.\d{1,3})?|[一二三四五六七八九十两零〇]{1,3})"
CLOCK = r"(?:\d{1,3}:)?\d{1,3}:[0-5]\d"
UNIT = r"小时|分钟|分|秒钟|秒"
RANGE = re.compile(
    rf"(?<![\d:.])(?P<first>{CLOCK}|{NUMBER})(?:\s*(?P<first_unit>{UNIT}))?\s*"
    rf"(?:到|至|[-–—~～])\s*(?P<last>{CLOCK}|{NUMBER})(?:\s*(?P<last_unit>{UNIT}))?(?![\d:])"
)
TIMESTAMP = re.compile(rf"(?<![\d:]){CLOCK}(?![\d:])")
DURATION = re.compile(rf"(?P<number>{NUMBER})\s*(?P<unit>{UNIT})")
EDGE_DURATION = re.compile(rf"(?<!之)(?:开头|最前|前|最后|末尾)\s*(?P<amount>{NUMBER})\s*(?P<unit>{UNIT})")
LOCATOR_PREFIX = re.compile(r"(?:^|在|从|回放|跳到|定位到|看到|播放到|讲到|约|大约|第|开头|最后)$")
LOCATOR_SUFFIX = re.compile(r"^(?:之间|附近|左右|多钟|处|当时|老师|提到|讲|的?(?:PPT|字幕|回放))", re.I)
INTERVAL_PREFIX = re.compile(r"(?:持续|等待|需要|延长|缩短|延迟|计时|间隔|用了|花了|红灯|绿灯|黄灯)(?:大?约)?$")
WALL_CLOCK = re.compile(r"(?:上午|下午|早上|晚上|北京时间|上课时间[为是]|下课时间[为是])\s*$")
START_OF_LESSON = re.compile(r"课(?:刚)?开始(?!前)|课程开头|这讲开头|开场(?:时|的时候|讲|说|提到)")
END_OF_LESSON = re.compile(r"课末|课程(?:末尾|结尾)|这讲收尾|"
                           r"(?:课(?:上)?结束前|下课前)(?:[，,]|的?(?:老师|提到|说|讲|回顾|总结))")
LAST_MENTION = re.compile(r"(?:老师|讲师|课堂)?最后(?:提到|说|讲|总结|回顾)")
FACTORS = {"小时": 3600, "分钟": 60, "分": 60, "秒钟": 1, "秒": 1}


@dataclass(frozen=True)
class ReplayTimeWindow:
    start: float
    end: float
    strict: bool
    target: float | None = None

    def contains(self, timestamp):
        return timestamp is not None and self.start <= timestamp < self.end

    def overlaps(self, start, end=None):
        return self.contains(start) or (start is not None and end is not None and start < self.end and end > self.start)

    def as_dict(self):
        fields = {"start": self.start, "end": self.end, "strict": self.strict}
        if self.target is not None:
            fields["target"] = self.target
        return fields


def seconds_value(text, unit=None):
    if ":" in text:
        if unit:
            return None
        parts = list(map(int, text.split(":")))
        if len(parts) == 3 and parts[1] >= 60:
            return None
        return sum(value * 60 ** index for index, value in enumerate(reversed(parts)))
    if not unit:
        return None
    number = float(text) if text[0].isdecimal() else lesson_number(text)
    return number * FACTORS[unit] if number is not None else None


def describes_position(question, match):
    before = question[:match.start()].rstrip()
    after = question[match.end():].lstrip()
    if INTERVAL_PREFIX.search(before):
        return False
    return bool((before and LOCATOR_PREFIX.search(before)) or LOCATOR_SUFFIX.match(after)
                or not (before or after.strip("。？！?！")))


def question_replay_window(question, duration):
    for match in RANGE.finditer(question):
        if WALL_CLOCK.search(question[:match.start()]):
            continue
        first, first_unit, last, last_unit = match.groups()
        if ":" in first and ":" in last:
            start, end = seconds_value(first), seconds_value(last)
        else:
            if not describes_position(question, match):
                continue
            start = seconds_value(first, first_unit or last_unit)
            end = seconds_value(last, last_unit or first_unit)
        if start is not None and end is not None:
            return ReplayTimeWindow(start, min(end, duration), True)
    for match in EDGE_DURATION.finditer(question):
        amount = seconds_value(match["amount"], match["unit"])
        if amount and (match[0].startswith(("开头", "最前", "末尾")) or describes_position(question, match)):
            if match[0].startswith(("最后", "末尾")):
                return ReplayTimeWindow(max(0, duration - amount), duration, True)
            return ReplayTimeWindow(0, min(amount, duration), True)
    for match in TIMESTAMP.finditer(question):
        if WALL_CLOCK.search(question[:match.start()]):
            continue
        target = seconds_value(match[0])
        if target is not None:
            spread = 60 if re.search(r"(?:约|大约)\s*$", question[:match.start()]) else 25
            return ReplayTimeWindow(max(0, target - spread) if target < duration else target,
                                    min(duration, target + spread), False, target)
    for match in DURATION.finditer(question):
        if not describes_position(question, match):
            continue
        target = seconds_value(match["number"], match["unit"])
        if target is None:
            continue
        factor = FACTORS[match["unit"]]
        tail = DURATION.match(question, match.end())
        cursor = match.end()
        while tail and FACTORS[tail["unit"]] < factor:
            target += seconds_value(tail["number"], tail["unit"]) or 0
            factor = FACTORS[tail["unit"]]
            cursor = tail.end()
            tail = DURATION.match(question, tail.end())
        if factor == 60 and question[cursor:].lstrip().startswith("多钟"):
            return ReplayTimeWindow(target, min(duration, target + 60), False, target + 30)
        spread = 70 if match["unit"] in {"小时", "分钟", "分"} else 15
        return ReplayTimeWindow(max(0, target - spread) if target < duration else target,
                                min(duration, target + spread), False, target)
    edge = min(600, duration * 0.2)
    if END_OF_LESSON.search(question):
        return ReplayTimeWindow(duration - edge, duration, True)
    if START_OF_LESSON.search(question):
        return ReplayTimeWindow(0, edge, True)
    if LAST_MENTION.search(question):
        return ReplayTimeWindow(duration - edge, duration, False)
    return None


def followup_replay_window(question, lesson, previous, *, explicit=False):
    """Prefer nearby replay evidence when a follow-up refers to one compact earlier excerpt."""
    if not previous or not (explicit or is_replay_followup(question)):
        return None
    references = previous.get("references", [])
    if not references or {source["lesson_id"] for source in references} != {lesson["id"]}:
        return None
    if previous.get("reference_spread", 0) > 60:
        return None
    times = [source["start"] for source in references
             if source.get("start") is not None and 0 <= source["start"] < lesson["duration"]]
    if not times:
        return None
    left, right = min(times), max(times)
    if right - left > 60:
        return None
    return ReplayTimeWindow(max(0, left - 12), min(lesson["duration"], right + 18),
                            False, (left + right) / 2)
