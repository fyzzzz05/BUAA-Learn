<p align="right"><a href="README.md">English</a> · <strong>简体中文</strong></p>

<p align="center">
  <img src="desktop/assets/icon.svg" alt="BUAA Learn 图标" width="88" height="88">
</p>

<h1 align="center">BUAA Learn</h1>

<p align="center">
  <strong>专为北航学生打造的本地优先学术工作台与课堂 AI 学习助手</strong>
</p>

<p align="center">
  <a href="https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml"><img src="https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><img src="https://img.shields.io/github/v/release/fyzzzz05/BUAA-Learn?label=release&color=266094" alt="Latest Release"></a>
  <a href="https://fyzzzz05.github.io/BUAA-Learn/"><img src="https://img.shields.io/badge/Website-官网与交互演示-E8A33D" alt="官网与交互演示"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2f7d4d" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-5c6674" alt="支持 macOS 与 Windows">
</p>

<p align="center">
  <a href="https://fyzzzz05.github.io/BUAA-Learn/"><strong>🌐 官网与交互演示</strong></a> ·
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><strong>⬇️ 下载桌面版</strong></a> ·
  <a href="#-为什么做-buaa-learn">核心差异</a> ·
  <a href="#-界面一览">界面一览</a> ·
  <a href="#-快速开始">快速开始</a> ·
  <a href="CHANGELOG.md">更新日志</a>
</p>

<p align="center">
  <img src="landing/images/hero-overview.png" alt="BUAA Learn 浅色学术工作台 — 课程表视图" width="900">
</p>

---

## 🎯 为什么做 BUAA Learn？

平时复习一门课，往往要在教务课表、90 分钟智学北航回放、零散 PPT 和通用 AI 聊天框之间来回切换——既费时间，又怕通用大模型「一本正经地胡说八道」。**BUAA Learn** 把北航课表、智学北航原生智能摘要、回放材料、时间轴笔记与作业提醒整合进同一个本地学术工作台，让你用起来真正 **省心、放心、安心**。

### 与通用 AI 聊天工具的区别

| 能力维度 | 通用 AI 聊天框 | BUAA Learn |
| --- | --- | --- |
| **一眼看懂每节课讲了什么** | 需要手动导出/粘贴字幕，且每次都要消耗 Token | **零费用直出智学北航课堂概要**（全文精要、关键词、章节），左侧课次目录和工作台打开即看 |
| **北航课堂专属 Agent 工具** | 只能盲搜文本或泛泛总结 | 内置 `get_lesson_brief`、`get_course_digest`、`get_course_deadlines`，先看课程脉络与作业，按需再深挖原话和课件 |
| **可信核对，不强迫啃字幕** | 容易产生幻觉，或堆满杂乱原始口语字幕 | 回答顶部常驻 **绿色安心来源条**（标明依据来源与已覆盖讲数），按需点开右侧 **出处抽屉** 核实原话或跳转课次 |
| **作业与考核追踪** | 埋在两小时回放里极易遗漏 | 自动提取作业、截止日期、提交平台与考核提醒，按课程集中归档 |
| **数据隐私与可控性** | 聊天记录上传云端 | **100% 本地优先**：仅运行在 `127.0.0.1`，数据与 API Key 只存本机，无中转、无遥测 |

---

## 🖼️ 界面一览

<table>
  <tr>
    <td width="50%">
      <strong>📖 课次工作台与双来源时间轴</strong><br>
      零费用直出智学北航课堂概要，也可一键切换本地精编时间轴；原始字幕按需点开核对，阅读清爽无干扰。
      <br><br>
      <img src="landing/images/lesson-notes.png" alt="课次工作台时间轴" width="100%">
    </td>
    <td width="50%">
      <strong>💬 北航课堂学习助手</strong><br>
      内置 4 张高频学习场景卡，回答附带绿色安心来源条、章节速览卡与按需滑出的出处核对抽屉。
      <br><br>
      <img src="landing/images/lesson-assistant.png" alt="北航课堂学习助手" width="100%">
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>⏱️ 课程自动化</strong><br>
      批量勾选重点课程，新回放出现后按计划自动抓取材料与整理笔记，省去手动跟进。
      <br><br>
      <img src="landing/images/lesson-automations.png" alt="课程自动化设置" width="100%">
    </td>
    <td width="50%">
      <strong>✅ 作业事项与一键导出</strong><br>
      自动沉淀课堂作业与考试提醒；支持导出 Markdown 笔记、带时间戳的 TXT 字幕与去重 PPT 截图 PDF。
      <br><br>
      <img src="landing/images/lesson-findings.png" alt="作业与事项汇总" width="100%">
    </td>
  </tr>
</table>

---

## ✨ 核心特性

- **智学北航原生概要（零模型费用）** — 深度解析智学北航智能摘要的全文精要、关键词、要点与章节，在左侧课次目录与工作台直接呈现，不花一分模型费也能快速掌握每讲重点。
- **双来源课堂时间轴** — 支持在「智学北航摘要」与「本地精编时间轴」之间自由切换；告别冗长口语字幕，只在需要核实时点开「核对原话」。
- **专属北航课堂学习助手** — 配备 `get_lesson_brief` / `get_course_digest` / `get_course_deadlines` 三大课堂语义函数与 4 张场景卡（整门课知识地图、作业与考核清单、最近一讲速览、考前自测出题）。
- **透明安心的来源边界** — 每次回答清楚标注依据来源与已覆盖/未抓取讲数，避免「未知缺漏」焦虑。
- **离线归档与多格式导出** — 一键导出 Markdown 笔记、TXT 时间戳字幕与去重后的 PPT 截图 PDF。
- **现代浅色学术工作台** — 支持 `⌘K` 全局快速跳转、键盘友好交互，提供 macOS（Apple Silicon / Intel）与 Windows（x64）原生安装包及 SHA-256 校验应用内更新。

---

## 🚀 快速开始

### 方式一：下载桌面安装包（推荐）

1. 前往 [GitHub Releases](https://github.com/fyzzzz05/BUAA-Learn/releases) 下载对应系统安装包：
   - **macOS（M 系列芯片）**：`BUAA-Learn-*-mac-arm64.dmg`
   - **macOS（Intel 芯片）**：`BUAA-Learn-*-mac-x64.dmg`
   - **Windows（64 位）**：`BUAA-Learn-*-win-x64.exe`
2. 打开应用，使用北航 SSO 登录并同步本学期课表。
3. 进入任意有回放的课次获取材料，即可免费查看 **智学北航课堂概要与章节**。
4. *（可选）* 在「模型与设置」中配置任意 OpenAI 兼容模型（如 DeepSeek、通义千问、OpenAI 或本地 Ollama），解锁本地精编时间轴与学习助手问答。

### 方式二：从源码运行

环境要求：**Python 3.11+**、**Node.js 22+**。

```bash
git clone https://github.com/fyzzzz05/BUAA-Learn.git
cd BUAA-Learn

# 1. 安装后端及回放索引依赖
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -e ".[dev,replay]"

# 2. 构建 React 19 前端
npm --prefix frontend ci
npm --prefix frontend run build -- --desktop-only

# 3. 启动本地服务（默认 http://127.0.0.1:8765）
python -m buaa_agent --port 8765
```

---

## 🔒 隐私与本地优先承诺

- **零中转服务器**：所有网络请求均由本机直接发往北航官方平台及你自行配置的模型服务商。
- **数据完全归你所有**：SQLite 数据库、SSO 登录态、缓存材料与模型 API Key 仅存储在本地应用目录，不收集任何遥测数据。
- **桌面端安全边界**：严格锁定应用内仅访问本地服务源，外链强制 HTTPS 域名白名单，自动更新强制校验官方 SHA-256 摘要。
- 详情与私密安全漏洞上报流程见 [SECURITY.md](SECURITY.md)。

---

## 📚 详细文档

| 主题 | 文档链接 |
| --- | --- |
| 安装、登录、配置模型与桌面端更新 | [docs/getting-started.md](docs/getting-started.md) |
| 课堂笔记、资料导出与课程自动化 | [docs/course-workspace.md](docs/course-workspace.md) |
| 课程问答与出处核对指南 | [docs/course-qa.md](docs/course-qa.md) |
| 本地开发、前端构建与测试运行 | [docs/development.md](docs/development.md) |
| 系统架构与本地数据存储说明 | [docs/architecture.md](docs/architecture.md) |
| 桌面安装包打包与发布流程 | [docs/desktop.md](docs/desktop.md) |

---

## 🤝 参与贡献

非常欢迎同学们提交 Bug 反馈、功能建议或 Pull Request！

- 发起 PR 前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 与 [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)。
- 遇到问题欢迎使用 [Bug 反馈表单](https://github.com/fyzzzz05/BUAA-Learn/issues/new?template=bug_report.yml) 或 [功能建议表单](https://github.com/fyzzzz05/BUAA-Learn/issues/new?template=feature_request.yml)（可在应用内「模型与设置」一键复制脱敏诊断信息）。
- 版本更新记录详见 [CHANGELOG.md](CHANGELOG.md)。

## 🧱 技术栈

- **后端**：Python、FastAPI、SQLite、Playwright、`pydantic-ai`
- **前端**：React 19、TypeScript、Tailwind CSS v4、Motion、shadcn/ui（Base UI）
- **桌面端**：Electron、PyInstaller、GitHub Actions 跨平台自动构建

第三方依赖与许可证声明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## 📄 许可证

本项目基于 [MIT 许可](LICENSE) 开源。免责声明：BUAA Learn 为学生自发维护的非官方开源学习工具，课程重要安排请以课堂原话与学校官方通知为准。
