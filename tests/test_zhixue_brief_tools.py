from pathlib import Path

from buaa_agent.materials import parse_platform_chapters, parse_platform_summary
from buaa_agent.replay_assistant import ReplayTurn
from buaa_agent.store import Store


def test_parse_platform_summary_and_domain_agent_tools(tmp_path):
    sample = {
        "success": True,
        "result": {
            "code": 200,
            "data": [
                {
                    "type": "AutoChapters",
                    "content": [
                        {
                            "start": 60_000,
                            "end": 300_000,
                            "headline": "视觉基础任务",
                            "summary": "对比分类、检测与语义分割的任务边界。",
                        }
                    ],
                },
                {
                    "type": "Summarization",
                    "content": {
                        "ParagraphSummary": "本讲系统梳理了图像分类、检测、分割与 ViT 分块注意力机制。",
                        "QuestionsAnsweringSummary": [
                            {
                                "Question": "ViT 为何需要位置编码？",
                                "Answer": "自注意力对顺序不敏感，需位置编码保留二维空间关系。",
                            }
                        ],
                    },
                },
                {
                    "type": "MeetingAssistance",
                    "content": {
                        "Keywords": ["语义分割", "对比学习", "ViT"],
                        "KeySentences": [{"Text": "ViT 第一层即可建立全局关联。"}],
                    },
                },
            ],
        },
    }

    chapters = parse_platform_chapters(sample, 3600)
    summary = parse_platform_summary(sample)
    assert len(chapters) == 1
    assert summary is not None
    assert summary["keywords"] == ["语义分割", "对比学习", "ViT"]
    assert len(summary["qa_pairs"]) == 1

    store = Store(tmp_path)
    owner = "student"
    store.put(
        owner,
        "materials",
        "1001",
        {"platform_chapters": chapters, "platform_summary": summary, "segments": []},
    )
    store.put(
        owner,
        "task",
        "t1",
        {
            "id": "t1",
            "course_id": "c1",
            "lesson_id": "1001",
            "lesson_title": "第10周星期2",
            "text": "加入 ASGrid 平台并完成第一次作业",
            "deadline": "下周五",
            "done": False,
        },
    )
    scope = {
        "id": "course:c1",
        "course_id": "c1",
        "course": "深度学习与智能视觉感知",
        "label": "深度学习与智能视觉感知",
        "lessons": [
            {"id": "1001", "title": "第10周星期2", "date": "2026-12-08", "duration": 3600}
        ],
    }

    turn = ReplayTurn(Path(tmp_path) / "replay.sqlite3", scope, store=store, owner=owner)
    brief = turn.get_lesson_brief("1001")
    assert brief["keywords"] == ["语义分割", "对比学习", "ViT"]
    assert len(brief["timeline"]) == 1
    assert len(brief["replay_evidence"]) >= 2

    digest = turn.get_course_digest()
    assert digest["total_indexed"] == 1
    assert digest["lessons"][0]["has_platform_summary"] is True

    deadlines = turn.get_course_deadlines()
    assert len(deadlines["assignments"]) == 1
    assert deadlines["assignments"][0]["deadline"] == "下周五"
    store.close()
