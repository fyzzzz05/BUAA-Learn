# Changelog

All notable changes to **BUAA Learn** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.1] - 2026-12-20

### 修复
- 修复校园网使用账号密码登录后仍提示「录播授权未完成」的问题。进入课程时自动加载课次，可直接按教学周选课。
- 修复课次页漏掉作业和重要事项的问题。即使未生成学习笔记，也能查看从字幕提取的作业、考试和调课线索，点击时间戳核对原话。
- 恢复单节课去重 PDF 的生成和下载。可在「PPT 截图」中导出，重新导出失败时保留上次生成的文件。
- 修复 macOS 点击下载无响应的问题。

### 变更
- macOS 登录页改用「保持登录」，仅恢复有效的学校会话。应用不再读写钥匙串，也不会迁移或删除旧版存入钥匙串的密码。

## [0.4.0] - 2026-12-17

### Added
- **全新 Tauri v2 + Rust 原生三端架构**：用纯 Rust 核心（`buaa-core`）与 Tauri v2 系统 WebView 替代 Electron + Python Sidecar，安装包体积大幅瘦身，覆盖 macOS（Apple Silicon / Intel）、Windows x64 与 Android arm64；支持账号数据隔离并完整保留本地学习记录。
- **应用内原生北航统一认证登录（记住密码 + 自动登录）**：应用内纯 HTTP 直连北航 CAS、SPOC `casLogin` 换票与录播 `_token` 提取，支持页内手动输入图形验证码、系统原生凭据库记住密码与自动登录，并保留 WebView 二次验证兜底；未登录时居中展示专属精简登录页。
- **「今日」三区块行动台**：重构主页为「今日课程 / 待办与临期任务 / 待核对线索」，支持页内一键「加入待办 / 加入重要事项 / 忽略」及原话时间戳直达视频回放位置。
- **三类课堂线索本地初筛 + 可选模型精修**：收窄为作业、考试、课程变动三类，截取前后 ±20 秒上下文；已配置模型时对新拉取材料自动精修并按内容摘要持久化缓存，并在「作业与事项」提供历史课次一键 AI 精修。
- **免 API Key · AI 资料包（课程包一键生成）**：聚焦课件 PDF（自动去重）、原始字幕与智学北航摘要三项勾选导出，支持并发获取、本地哈希持久化索引与断点续传，一键打包单讲 PDF 或多讲 ZIP。
- **原生 Rust 学习助手与结构化 Intelligent UI**：支持直连任意 OpenAI 兼容模型（密钥独立 `0600` 私有存储），内置 6 个本地只读证据工具与 FTS5 全文检索；输出 7 类交互卡片，支持零 token 展开前后原话与原位揭晓答案。
- **独立回放视频页、原生 WebVTT 全屏字幕与 PPT 伴音同步**：回放视频与原始字幕分 tab 展示，服务端提供账号隔离的 `/api/lessons/{id}/subtitles.vtt` 支持全屏原生字幕；选中无声的「PPT 录屏」时自动同步挂载教师流伴音。
- **移动端与 Android 全界面适配**：新增手机端底部固定导航、全屏抽屉、课程页两列布局与课表进页自动静默同步，统一适应桌面与移动端视口。
- **2.5D 视差官网落地页升级**：合入多图层视差官网与互动工作台演示，新增 v0.4.0 三端（macOS / Windows / Android）下载入口与设备自动识别。
- **启动静默检查更新与轻量角标**：Tauri 端启动后按 24 小时节流静默检查新版本，有新版时仅在「模型与设置」入口显示轻量更新圆点、不弹窗打扰，设置页支持查看更新摘要并直达下载。

### Changed
- **性能与流畅度全面优化**：原始字幕改用实测行高 + 可见行锚定虚拟滚动，切页保活暂停视频并缓存课次目录，消除滚动回跳与切页卡顿；Rust 后端引入独立只读 SQLite 快照与 SHA-256 分课次缓存，大幅降低「今日」「作业与事项」「AI 资料包」切页耗时。
- **精简界面与交互**：收拢登录页与线索卡片为直观的主操作，去掉冗余卡片、次级提示和多余 Toast 弹窗；所有界面遵循鼠标/触屏点击零聚焦描边并保留清晰键盘导航焦点提示。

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
