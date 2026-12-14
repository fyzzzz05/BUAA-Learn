import json
from contextlib import closing

from fastapi.testclient import TestClient
from test_replay_assistant import install_model

from buaa_agent.app import create_app
from buaa_agent.replay_index import import_lesson, writable_index


def _make_rich_app(tmp_path):
    app = create_app(tmp_path)
    app.state.auth.profile = {"owner": "alice", "name": "样例"}
    store = app.state.store
    store.put("alice", "meta", "semester", {"id": "sem1"})
    store.put("alice", "course", "c1", {"id": "c1", "name": "智能视觉", "semester": "sem1"})
    store.put("alice", "lesson", "201", {"id": "201", "title": "第1周星期2", "course_id": "c1", "date": "2026-10-06"})
    store.put("alice", "lesson", "202", {"id": "202", "title": "第2周星期2", "course_id": "c1", "date": "2026-10-13"})

    db_path = tmp_path / "replay-index.sqlite3"
    import_lesson(
        db_path,
        "201",
        [
            {"id": "s1", "start": 10, "end": 18, "text": "卷积层通过局部感受野提取空间特征。"},
            {"id": "s2", "start": 40, "end": 50, "text": "池化层降低空间分辨率并增强平移不变性。"},
            {"id": "s3", "start": 120, "end": 132, "text": "残差连接缓解了深层网络的梯度消失问题。"},
        ],
        600,
    )
    import_lesson(
        db_path,
        "202",
        [
            {"id": "t1", "start": 20, "end": 30, "text": "自注意力机制能够直接建模图像块之间的全局依赖。"},
            {"id": "t2", "start": 90, "end": 102, "text": "位置编码用于保留图像块的二维空间顺序。"},
        ],
        600,
    )
    store.put(
        "alice",
        "materials",
        "201",
        {
            "segments": [
                {"id": "s1", "start": 10, "end": 18, "text": "卷积层通过局部感受野提取空间特征。"},
                {"id": "s2", "start": 40, "end": 50, "text": "池化层降低空间分辨率并增强平移不变性。"},
                {"id": "s3", "start": 120, "end": 132, "text": "残差连接缓解了深层网络的梯度消失问题。"},
            ],
            "videos": [{"type": "教师", "url": "https://resource.msa.buaa.edu.cn/v201.mp4"}],
            "slides": [
                {"start": 12, "url": "https://resource.msa.buaa.edu.cn/slide-12.png"},
                {"start": 122, "url": "https://resource.msa.buaa.edu.cn/slide-122.png"},
            ],
            "platform_summary": {
                "overview": "本讲介绍卷积神经网络基础模块与残差结构。",
                "keywords": ["卷积层", "池化", "残差连接"],
            },
            "platform_chapters": [
                {"start": 0, "end": 80, "title": "卷积与池化基础", "summary": "讲解局部感受野与池化降采样。"},
                {"start": 80, "end": 200, "title": "残差网络结构", "summary": "分析跳连如何缓解梯度消失。"},
            ],
        },
    )
    store.put(
        "alice",
        "materials",
        "202",
        {
            "segments": [
                {"id": "t1", "start": 20, "end": 30, "text": "自注意力机制能够直接建模图像块之间的全局依赖。"},
                {"id": "t2", "start": 90, "end": 102, "text": "位置编码用于保留图像块的二维空间顺序。"},
            ],
            "platform_summary": {
                "overview": "本讲讲解 Vision Transformer 的分块与自注意力。",
                "keywords": ["ViT", "自注意力", "位置编码"],
            },
            "platform_chapters": [
                {"start": 0, "end": 120, "title": "ViT 核心结构", "summary": "介绍图像分块与位置编码。"},
            ],
        },
    )
    store.put(
        "alice",
        "task",
        "task-hw1",
        {
            "id": "task-hw1",
            "course_id": "c1",
            "lesson_id": "201",
            "lesson_title": "第1周星期2",
            "text": "完成第一次 CNN 实验报告",
            "deadline": "下周五",
            "done": False,
        },
    )
    with closing(writable_index(db_path)) as db, db:
        db.execute(
            "INSERT INTO captures VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            ("201", 1, "[12]", "卷积核与感受野示意图", None, None, 0, "needs_review", 0),
        )
        db.execute(
            "INSERT INTO captures VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            ("201", 2, "[122]", "ResNet 残差块结构公式 y = F(x) + x", None, None, 0, "needs_review", 0),
        )
        db.execute("DELETE FROM subtitle_windows WHERE lesson='201'")
        db.execute("INSERT INTO subtitle_windows VALUES ('201', 12, 122, 1)")
        db.execute("INSERT INTO subtitle_windows VALUES ('201', 122, 600, 2)")

    app.state.model.configure("http://127.0.0.1:9998/v1", "example", "")
    return app


def test_lesson_outline_uses_zhixue_brief_and_hydrates_slide_thumbs(tmp_path, monkeypatch):
    app = _make_rich_app(tmp_path)

    def script(step, name, request):
        assert step == 1
        user_payload = json.loads(request["messages"][-1]["content"])
        assert user_payload["outline"]["coverage"] == "智学北航摘要"
        parts = user_payload["outline"]["parts"]
        assert len(parts) == 2
        return name, {
            "sections": [
                {"part": 1, "title": "卷积与池化", "summary": "介绍局部感受野与池化作用。", "evidence_ids": parts[0]["evidence_ids"]},
                {"part": 2, "title": "残差连接", "summary": "用跳连缓解深层网络梯度消失。", "evidence_ids": parts[1]["evidence_ids"]},
            ],
            "insufficient": "",
        }

    install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    resp = client.post("/api/assistant", json={"scope": "lesson:201", "question": "请整理这节课的分段概览"})
    assert resp.status_code == 200, resp.text
    record = resp.json()

    outline_blocks = [b for b in record.get("ui_blocks", []) if b["type"] == "lesson_outline"]
    assert len(outline_blocks) == 1
    outline = outline_blocks[0]
    assert outline["lesson_id"] == "201"
    assert outline["source_label"] == "智学北航摘要"
    assert outline["keywords"] == ["卷积层", "池化", "残差连接"]
    assert len(outline["items"]) == 2
    assert outline["items"][0]["slide_image"] == "https://resource.msa.buaa.edu.cn/slide-12.png"
    assert outline["items"][1]["slide_image"] == "https://resource.msa.buaa.edu.cn/slide-122.png"


def test_slide_deck_compare_mode_and_transcript_context_endpoint(tmp_path, monkeypatch):
    app = _make_rich_app(tmp_path)

    def script(step, name, request):
        if step == 1:
            return "get_ppt_at", {"lesson_id": "201", "time": 125, "include_previous": True}
        if step == 2:
            return "get_transcript", {"lesson_id": "201", "start": 115, "end": 135}
        return name, {
            "sections": [
                {
                    "text": "PPT 展示了残差块结构，老师原话强调残差连接缓解了深层网络的梯度消失问题。",
                    "evidence_ids": ["E1", "E2", "E3"],
                    "quotes": [{"evidence_id": "E3", "text": "残差连接缓解了深层网络的梯度消失问题。"}],
                }
            ],
            "insufficient": "",
        }

    install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    resp = client.post(
        "/api/assistant",
        json={"scope": "lesson:201", "question": "对比一下 02:05 处的 PPT 和前一页，并给出老师原话"},
    )
    assert resp.status_code == 200, resp.text
    blocks = {b["type"]: b for b in resp.json().get("ui_blocks", [])}
    assert "prose" in blocks
    assert "slide_deck" in blocks
    assert blocks["slide_deck"]["compare_mode"] is True
    assert len(blocks["slide_deck"]["items"]) == 2
    assert "transcript_clip" in blocks
    assert blocks["transcript_clip"]["items"][0]["highlight"] == "残差连接缓解了深层网络的梯度消失问题。"

    ctx = client.get("/api/assistant/transcript-context", params={"lesson_id": "201", "start": 40, "pad": 35})
    assert ctx.status_code == 200
    seg_ids = [seg["id"] for seg in ctx.json()["segments"]]
    assert "s1" in seg_ids and "s2" in seg_ids


def test_course_map_and_deadlines_hydration(tmp_path, monkeypatch):
    app = _make_rich_app(tmp_path)

    def script_deadlines(step, name, request):
        if step == 1:
            return "get_course_deadlines", {"include_done": False}
        return name, {
            "sections": [{"text": "目前有一项待完成作业：完成第一次 CNN 实验报告（下周五截止）。", "evidence_ids": ["E1"]}],
            "insufficient": "",
        }

    install_model(monkeypatch, script=script_deadlines)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    resp = client.post("/api/assistant", json={"scope": "course:c1", "question": "这门课有哪些作业？"})
    assert resp.status_code == 200, resp.text
    blocks = {b["type"]: b for b in resp.json().get("ui_blocks", [])}
    assert "deadline_list" in blocks
    item = blocks["deadline_list"]["items"][0]
    assert item["task_id"] == "task-hw1"
    assert item["deadline"] == "下周五"
    assert item["done"] is False

    def script_course_map(step, name, request):
        assert step == 1
        user_payload = json.loads(request["messages"][-1]["content"])
        assert "starting_evidence" in user_payload
        assert user_payload["starting_evidence"]["total_indexed"] == 2
        eids = [row["evidence_id"] for row in user_payload["starting_evidence"]["lessons"]]
        return name, {
            "sections": [
                {"text": "第一讲介绍卷积、池化与残差网络。", "evidence_ids": [eids[0]]},
                {"text": "第二讲讲解 ViT 的图像分块与自注意力。", "evidence_ids": [eids[1]]},
            ],
            "insufficient": "",
        }

    install_model(monkeypatch, script=script_course_map, route="course_lessons")
    cmap_resp = client.post(
        "/api/assistant",
        json={"scope": "course:c1", "question": "按上课顺序逐讲整理这门课的知识地图"},
    )
    assert cmap_resp.status_code == 200, cmap_resp.text
    cmap_blocks = [b for b in cmap_resp.json().get("ui_blocks", []) if b["type"] == "course_map"]
    assert len(cmap_blocks) == 1
    assert len(cmap_blocks[0]["items"]) == 2
    assert cmap_blocks[0]["items"][0]["keywords"] == ["卷积层", "池化", "残差连接"]


def test_practice_quiz_card_hidden_and_reveal_endpoint(tmp_path, monkeypatch):
    app = _make_rich_app(tmp_path)
    secret = "缓解深层网络的梯度消失问题。"

    def script(step, name, request):
        if step == 1:
            return "get_transcript", {"lesson_id": "201", "start": 115, "end": 135}
        return name, {
            "sections": [{"question": "残差连接的主要作用是什么？", "answer": secret, "evidence_ids": ["E1"]}],
            "insufficient": "",
        }

    install_model(monkeypatch, script=script)
    client = TestClient(app, base_url="http://127.0.0.1:8765", headers={"X-BUAA-Local": "1"})
    resp = client.post(
        "/api/assistant",
        json={"scope": "lesson:201", "question": "给我出1道自测题，先不要给答案。"},
    )
    assert resp.status_code == 200, resp.text
    assert secret not in resp.text
    data = resp.json()
    quiz_blocks = [b for b in data.get("ui_blocks", []) if b["type"] == "quiz_card"]
    assert len(quiz_blocks) == 1
    assert quiz_blocks[0]["hidden_on_server"] is True
    assert "answer" not in quiz_blocks[0]["items"][0]

    reveal = client.post(f"/api/assistant/practice/{data['id']}/reveal")
    assert reveal.status_code == 200, reveal.text
    revealed = reveal.json()
    assert revealed["ui_blocks"][0]["hidden_on_server"] is False
    assert revealed["ui_blocks"][0]["items"][0]["answer"] == secret
    assert revealed["ui_blocks"][0]["items"][0]["revealed"] is True
