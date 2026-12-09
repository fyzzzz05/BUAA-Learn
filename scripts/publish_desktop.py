"""Publish only complete, successful builds from this repository's desktop workflow."""
import base64
import hashlib
import json
import os
import re
import subprocess
from pathlib import Path


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", path], text=True))


def main():
    repository = os.environ["GH_REPO"]
    run_id = int(os.environ["BUILD_RUN_ID"])
    run = api(f"repos/{repository}/actions/runs/{run_id}")
    assert run["repository"]["full_name"] == repository
    assert run["path"] == ".github/workflows/desktop.yml"
    assert run["status"] == "completed" and run["conclusion"] == "success"
    revision = run["head_sha"]
    package = api(f"repos/{repository}/contents/desktop/package.json?ref={revision}")
    version = json.loads(base64.b64decode(package["content"]))["version"]
    assert re.fullmatch(r"\d+\.\d+\.\d+", version)
    expected = [f"BUAA-Learn-{version}-{target}" for target in (
        "mac-arm64.dmg", "mac-x64.dmg", "win-x64.exe")]
    assets = []
    lines = []
    for name in expected:
        found = list(Path("release-assets").rglob(name))
        assert len(found) == 1, f"Expected exactly one installer: {name}"
        file = found[0]
        assert file.stat().st_size > 10_000_000, f"Installer appears incomplete: {name}"
        with file.open("rb") as source:
            digest = hashlib.file_digest(source, "sha256").hexdigest()
        assets.append(str(file))
        lines.append(f"{digest}  {name}\n")
    checksums = Path("release-assets/SHA256SUMS.txt")
    checksums.write_text("".join(lines), encoding="utf-8")
    notes = Path("release-assets/release-notes.md")
    notes.write_text(f"""BUAA Learn {version} 桌面版。安装包内置 Python 服务与登录浏览器，无需安装 Python、Node.js 或插件。

| 系统 | 安装包 |
| --- | --- |
| Apple Silicon Mac（M 系列） | `BUAA-Learn-{version}-mac-arm64.dmg` |
| Intel Mac | `BUAA-Learn-{version}-mac-x64.dmg` |
| Windows x64 | `BUAA-Learn-{version}-win-x64.exe` |

### 本版亮点

- **智学北航原生概要（零模型费用）**：深度解析智学北航智能摘要的全文精要、关键词与章节，在左侧课次目录与主工作台直出，不花模型额度即可一眼看懂每节课讲了什么；同时支持「本地时间轴 / 智学北航摘要」一键切换。
- **北航专属课堂学习助手**：新增 `get_lesson_brief`、`get_course_digest`、`get_course_deadlines` 课堂语义工具与 4 张高频学习场景卡；每次回答顶部展示绿色「安心来源条」（标明依据来源与已覆盖讲数），按需点开右侧「核对出处」抽屉即可核实原话或跳转课次。
- **交互与视觉细节打磨**：全站下拉选择器升级为按钮触发 + 弹窗内搜索（无输入光标干扰）；修复 `⌘K` 快速跳转弹窗居中与课程自动化 Switch 滑块对齐问题；精简多余提示文案。
- **macOS 钥匙串静默访问**：读写模型密钥时不再意外弹出系统钥匙串认证窗。
- **开源反馈与脱敏诊断**：设置页新增「开源项目与反馈」卡片，支持一键复制不含 API Key 和学号的脱敏诊断信息。

---

安装后点击 **SSO 登录** 同步课表；在 **模型与设置** 配置任意 OpenAI 兼容模型即可使用本地精编时间轴与课程问答。课程、笔记及配置均保存在本机，安装包不含任何个人账户、密钥或课堂数据。

三种系统构建均通过后端测试、内置 Chromium 启动、冻结环境 PDF 去重导出和实际桌面窗口启动测试。[构建记录]({run['html_url']}) · 源码 `{revision}` · [完整更新日志](https://github.com/{repository}/blob/main/CHANGELOG.md) · [项目官网与演示](https://fyzzzz05.github.io/BUAA-Learn/)。

当前未配置 Apple Developer ID / 公证或 Windows 代码签名，系统可能显示来源或信誉提示。可在「模型与设置 → 桌面端更新」检查新版并自动校验 SHA-256，本机学习数据完整保留。

非北航官方应用，AI 整理结果请结合课堂原文核对。安装包的 SHA-256 校验值见 `SHA256SUMS.txt`。
""", encoding="utf-8")
    # A separate desktop tag avoids triggering the source-tag build a second time.
    subprocess.run([
        "gh", "release", "create", f"desktop-v{version}", "--repo", repository,
        "--target", revision, "--title", f"BUAA Learn {version}",
        "--latest", "--notes-file", str(notes), *assets, str(checksums),
    ], check=True)


if __name__ == "__main__":
    main()
