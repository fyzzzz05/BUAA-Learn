import pytest

from buaa_agent.replay_time import followup_replay_window, question_replay_window


@pytest.mark.parametrize(("question", "start", "end", "strict", "target"), [
    ("请在 11 到 13 分钟之间引用原话。", 660, 780, True, None),
    ("从00:11:00—00:13:00提取课堂原话。", 660, 780, True, None),
    ("在十一分钟到十三分讲了什么？", 660, 780, True, None),
    ("11至13分钟老师提到什么？", 660, 780, True, None),
    ("这讲前五分钟讲了什么？", 0, 300, True, None),
    ("最后两分钟老师有什么总结？", 5880, 6000, True, None),
    ("这节课结束前提到了什么？", 5400, 6000, True, None),
    ("课末回顾零点的时候解释了什么？", 5400, 6000, True, None),
    ("前面那条曲线，老师最后说它往哪走？", 5400, 6000, False, None),
    ("约 52:55 讨论的模型以什么为研究单位？", 3115, 3235, False, 3175),
    ("第三讲 00:15 的 PPT 写了哪些约束？", 0, 40, False, 15),
    ("52 分钟左右讲的模型以什么为单位？", 3050, 3190, False, 3120),
    ("讲到一小时八分多钟时说了什么？", 4080, 4140, False, 4110),
    ("讲到一小时八分三十四秒时说了什么？", 4044, 4184, False, 4114),
    ("课刚开始老师讲了什么？", 0, 600, True, None),
])
def test_replay_time_references(question, start, end, strict, target):
    window = question_replay_window(question, 6000)
    assert (window.start, window.end, window.strict, window.target) == (start, end, strict, target)


@pytest.mark.parametrize("question", [
    "绿灯建议持续约 30 秒，老师说为什么吗？",
    "等 11 到 13 秒的红灯合理吗？",
    "10月27日那讲说了什么？",
    "上午 08:00 上课会不会来不及？",
    "这个模型输入 30 秒的轨迹合适吗？",
    "老师要求下课前交作业，交到哪里？",
    "课开始前要准备什么？",
])
def test_ordinary_durations_and_dates_do_not_narrow_playback(question):
    assert question_replay_window(question, 6000) is None


def test_followup_prefers_single_compact_group_without_assuming_distant_or_cross_lesson_sources():
    lesson = {"id": "101", "duration": 1000}
    references = [{"lesson_id": "101", "start": 204}, {"lesson_id": "101", "start": 218}]
    question = "刚刚这个例子，老师原话怎么说？"
    window = followup_replay_window(question, lesson, {"references": references})
    assert (window.start, window.end, window.target, window.strict) == (192, 236, 211, False)
    assert followup_replay_window(question, lesson, {"references": references, "reference_spread": 100}) is None
    assert followup_replay_window(question, lesson, {
        "references": [*references, {"lesson_id": "102", "start": 203}],
    }) is None
    assert followup_replay_window("另一个问题，交通信号怎么分相位？", lesson, {
        "references": references,
    }) is None
