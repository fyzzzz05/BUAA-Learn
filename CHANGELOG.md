# Changelog

All notable changes to **BUAA Learn** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - 2026-12-15

### Added
- **全新 Tauri v2 + Rust 原生三端架构**：用纯 Rust 核心（`buaa-core`）与 Tauri v2 系统 WebView 替代 Electron + Python Sidecar，安装包体积大幅瘦身，覆盖 macOS（Apple Silicon / Intel）、Windows x64 与 Android arm64；支持原生 WebView 北航统一身份认证（SSO）与账号隔离存储，macOS 下彻底消除钥匙串弹窗。
- **AI 资料包（课程包一键生成）**：支持选择课程与导出内容（每讲独立去重课件 PDF、原始字幕、智学北航摘要与本地笔记、课堂线索），并发下载与本地哈希持久化缓存，一键打包单讲 PDF 或多讲 ZIP 并实时展示逐讲进度。
- **零费用课堂线索提取与待办流转**：基于本地两段式精准规则从字幕中自动提取作业、考试、成绩权重、重要通知与课程变动，支持一键「加入待办 / 加入重要事项 / 忽略」与原话时间戳直达。
- **原生 Rust 学习助手与结构化 Intelligent UI**：支持直连任意 OpenAI 兼容模型（密钥独立 `0600` 私有存储），内置 6 个本地只读证据工具与 FTS5 全文检索；输出 7 类交互卡片（课堂目录提纲、PPT 对照条、原话时间轴卡、课程知识地图、可勾选作业清单、交互自测卡等），支持零 token 展开前后原话与原位揭晓答案。
- **今日课堂助理与桌面后台常驻**：新增「今日」主页聚合今日课表、临期任务、待核对线索、资料包更新与继续阅读进度；支持课程自动化到期调度、历史补齐、通知合并、免打扰时段与桌面关闭隐藏。
- **独立回放视频页、原生 WebVTT 全屏字幕与 PPT 伴音同步**：回放视频与原始字幕分 tab 展示，服务端提供账号隔离的 `/api/lessons/{id}/subtitles.vtt` 支持全屏原生字幕；选中无声的「PPT 录屏」时自动同步挂载教师流伴音。

### Changed
- **性能与流畅度全面优化**：原始字幕改用实测行高 + 可见行锚定虚拟滚动，切页保活暂停视频并缓存课次目录，消除滚动回跳与切页卡顿；Rust 后端引入独立只读 SQLite 快照与 SHA-256 分课次缓存，大幅降低「今日」「作业与事项」「AI 资料包」切页耗时。
- **精简界面与交互**：移除冗余侧栏入口，收拢线索卡片为清晰的三项主操作，点击控件无多余聚焦描边并保留键盘导航焦点提示。

## [0.3.1] - 2026-12-09

### Added
- **智学北航原生智能摘要深度解析**：解析 `/courseapi/v2/intelligent-summary/detail` 中的全文精要、关键词、重点要点与课堂问答对，零额外网络请求与模型费用即可在课次工作台与左侧课次目录直出每讲概要。
- **3 个北航课堂专属 Agent 工具**：在学习助手中新增 `get_lesson_brief`、`get_course_digest`、`get_course_deadlines`，优先基于课堂概要、笔记与作业记录作答，按需再深挖原始字幕与 PPT 截图。
- **学习助手安心体验升级**：新增 4 张北航高频场景启动卡、回答顶部绿色「安心来源条」（展示真实依据来源与覆盖讲数）、结构化章节速览卡与按需「核对出处」抽屉。
- **开源社区工程化基础设施**：新增 PR/Push 自动 CI（Ruff + pytest + TypeScript + 桌面端测试）、Dependabot、Issue/PR 模板、`CONTRIBUTING.md`、`SECURITY.md`、`CODE_OF_CONDUCT.md`，以及设置页内脱敏诊断信息一键复制与项目反馈入口。

### Changed
- **全站单选下拉交互升级**：基于官方 shadcn/ui Base UI Combobox 改为按钮触发（手型指针，无输入光标）+ 展开后弹窗内搜索；分组范围选择器升级为双栏面板。
### Fixed
- **macOS 钥匙串静默访问**：读取/保存模型密钥时临时禁用交互式钥匙串弹窗，避免启动或切换设置时弹出系统密码提示框（合并自 PR #31）。
- **界面细节打磨**：修复 `⌘K` 快速跳转弹窗水平居中问题、修复课程自动化 Switch 滑块位移重叠问题，并精简学习助手与课次概要卡片的多余标签。

## [0.3.0] - 2026-12-09

### Added
- **Light Academic Workbench 全新统一前端**：基于 React 19 + TypeScript + Tailwind CSS v4 + Motion 重构全套应用页面（课程表、课次工作台、学习助手、作业与事项、课程自动化、任务状态、模型与设置）。
- **全新官网落地页与 GitHub Pages 自动部署**：新增交互式三栏工作台演示与真实应用截图，部署至 [https://fyzzzz05.github.io/BUAA-Learn/](https://fyzzzz05.github.io/BUAA-Learn/)。

### Fixed
- 修复 Windows CI 下 `test_native_migration.py` 缺少 `fcntl` 导致的测试失败问题。

## [0.2.x] - Earlier Releases

- 跨平台桌面端打包（macOS Apple Silicon / Intel、Windows x64）、应用内 SHA-256 校验更新器、本地回放问答索引、课程自动化与多格式资料导出（Markdown / TXT / PDF）。
