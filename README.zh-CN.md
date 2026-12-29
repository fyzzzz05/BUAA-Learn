<p align="right"><a href="README.md">English</a> · <strong>简体中文</strong></p>

<p align="center">
  <img src="landing/images/icon.svg" alt="BUAA Learn 图标" width="88" height="88">
</p>

<h1 align="center">BUAA Learn</h1>

<p align="center">
  <strong>专为北航学生打造的本地优先学术工作台与课堂 AI 学习助手</strong>
</p>

<p align="center">
  <a href="https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml"><img src="https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><img src="https://img.shields.io/github/v/release/fyzzzz05/BUAA-Learn?label=release&color=266094" alt="Latest Release"></a>
  <a href="https://fyzzzz05.github.io/BUAA-Learn/"><img src="https://img.shields.io/badge/Website-官网与交互演示-E8A33D" alt="官网与交互演示"></a>
  <a href="https://github.com/fyzzzz05/BUAA-Learn/issues/112"><img src="https://img.shields.io/badge/QQ%E7%BE%A4-1138953279-12B7F5?logo=tencentqq&logoColor=white" alt="QQ 交流群"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2f7d4d" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Android-5c6674" alt="支持 macOS、Windows 与 Android">
</p>

<p align="center">
  <a href="https://fyzzzz05.github.io/BUAA-Learn/"><strong>🌐 官网与交互演示</strong></a> ·
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><strong>⬇️ 下载三端应用</strong></a> ·
  <a href="https://github.com/fyzzzz05/BUAA-Learn/issues/112"><strong>💬 QQ 交流群</strong></a> ·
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
| **免 API Key 即可用** | 必须先填 Key，所有总结与导出都要消耗额度 | **零费用直出智学北航课堂概要**、**一键导出 AI 资料包**（去重课件 PDF / 字幕 / 摘要），并本地规则初筛课堂线索 |
| **北航课堂专属 Agent 工具** | 只能盲搜文本或泛泛总结 | 内置 6 个本地只读证据工具（`get_lesson_brief`、`get_course_digest`、`get_course_deadlines` 等）与 FTS5 全文检索，输出 7 类交互卡片 |
| **可信核对，不强迫啃字幕** | 容易产生幻觉，或堆满杂乱原始口语字幕 | 回答顶部常驻 **绿色安心来源条**（标明依据来源与已覆盖讲数），按需点开右侧 **出处抽屉** 核实原话或跳转回放时间点 |
| **作业与考核线索追踪** | 埋在两小时回放里极易遗漏 | 自动初筛作业、考试与课程变动三类线索（可配模型精修），在「今日」行动台直接一键转待办、重要事项或忽略 |
| **数据隐私与可控性** | 聊天记录上传云端 | **100% 本地优先**：Tauri v2 + Rust 原生运行在本机回环服务；账号直连北航官方认证（macOS 不保存密码，Windows 和 Android 可选记住密码），数据与 API Key 只存本机，无中转、无遥测 |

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

- **应用内原生北航认证** — 纯 HTTP 直连北航统一身份认证（CAS）与 SPOC 换票，遇到学校图形验证码直接在应用内输入；macOS 通过已有会话保持登录，Windows 和 Android 可选记住密码与自动登录。需要额外验证时可使用学校网页。
- **免 API Key · AI 资料包一键导出** — 并发获取并缓存课堂材料，自由勾选 **课件 PDF（自动去重）**、**原始字幕** 与 **智学北航摘要**，一键打包导出单讲 PDF 或多讲 ZIP。
- **「今日」三区块行动台 & 三类课堂线索** — 首页聚焦「今日课程 / 待办与临期任务 / 待核对线索」，两段式本地规则零费用初筛作业、考试与课程变动（可选配置模型自动/按需精修），点击直达视频对应时间点。
- **原生 Rust 学习助手 & Intelligent UI** — 内置 SQLite FTS5 全文检索与 6 个只读证据工具，回答附绿色安心来源条、7 类结构化交互卡片与可滑出核对的出处抽屉。
- **独立回放字幕与 PPT 伴音同步** — 视频播放与原始字幕分页展示，支持原生 WebVTT 全屏字幕；选中无声「PPT 录屏」时自动同步挂载教师流伴音。
- **Tauri v2 跨三端原生体验** — 基于 Rust（`buaa-core`）驱动 **macOS（Apple Silicon / Intel）**、**Windows（x64）** 与 **Android（arm64）**，针对手机端适配两列课程视图、课表静默自动同步与抽屉导航。

---

## 🚀 快速开始

### 方式一：下载原生安装包（推荐）

1. 前往 [GitHub Releases](https://github.com/fyzzzz05/BUAA-Learn/releases) 下载对应平台安装包（`desktop-v0.4.4`）：
   - **macOS（M 系列芯片）**：`BUAA-Learn-0.4.4-mac-arm64.dmg`
   - **macOS（Intel 芯片）**：`BUAA-Learn-0.4.4-mac-x64.dmg`
   - **Windows（64 位）**：`BUAA-Learn-0.4.4-win-x64.exe`
   - **Android（arm64）**：`BUAA-Learn-0.4.4-android-arm64.apk`
2. 打开应用，在专属登录页使用北航统一认证账号登录（Mac 可勾选「保持登录」），自动同步本学期课表与回放。
3. 登录后即可**免 API Key** 在「今日」查看三类待核对线索、在课次页看智学北航概要与全屏回放，或进入「AI 资料包」一键导出课件 PDF / 字幕 / 摘要。
4. *（可选）* 在「模型与设置」填写任意 OpenAI 兼容模型（如 DeepSeek、通义千问、OpenAI 或本地 Ollama），解锁本地时间轴笔记、AI 线索精修与学习助手问答。

### 方式二：从源码运行（Tauri v2 + Rust）

环境要求：**Rust 工具链**（`cargo`）、**Node.js 22+**。

```bash
git clone https://github.com/fyzzzz05/BUAA-Learn.git
cd BUAA-Learn

# 1. 构建 React 19 前端静态资源
npm --prefix frontend ci
npm --prefix frontend run build

# 2. 运行 Rust 核心与桥接测试
cargo test --locked --manifest-path native/core/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol

# 3. 启动 Tauri 桌面端开发预览
npx --yes @tauri-apps/cli@^2 dev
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
- 欢迎加入 [QQ 交流群（群号：`1138953279`）](https://github.com/fyzzzz05/BUAA-Learn/issues/112) 交流使用体验、反馈问题或讨论新想法。
- 遇到问题欢迎使用 [Bug 反馈表单](https://github.com/fyzzzz05/BUAA-Learn/issues/new?template=bug_report.yml) 或 [功能建议表单](https://github.com/fyzzzz05/BUAA-Learn/issues/new?template=feature_request.yml)（可在应用内「模型与设置」一键复制脱敏诊断信息）。
- 版本更新记录详见 [CHANGELOG.md](CHANGELOG.md)。

## 🧱 技术栈

- **跨端框架与 Rust 核心**：Tauri v2、Rust（`buaa-core`）、`axum`、`rusqlite`（SQLite FTS5）、`reqwest`（`rustls-tls`）
- **前端**：React 19、TypeScript、Tailwind CSS v4、Motion、shadcn/ui（Base UI）
- **构建与分发**：GitHub Actions 跨平台构建（macOS arm64/x64 DMG、Windows x64 NSIS/MSI、Android arm64 APK）

第三方依赖与许可证声明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## 📄 许可证

本项目基于 [MIT 许可](LICENSE) 开源。免责声明：BUAA Learn 为学生自发维护的非官方开源学习工具，课程重要安排请以课堂原话与学校官方通知为准。
