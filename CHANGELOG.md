# Changelog

All notable changes to **BUAA Learn** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
