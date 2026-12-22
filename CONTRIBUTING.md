# Contributing to BUAA Learn

感谢你关注并愿意参与 **BUAA Learn** 的开发！无论是修复 Bug、优化界面细节、改进北航课堂 Agent 工具，还是完善文档，都非常欢迎。

## 本地开发与检查

按[本地开发指南](docs/development.md)安装 Node.js 和 Rust，启动 Tauri 并运行检查。前端修改需要同步提交 `frontend/webview/` 构建产物。新增接口要覆盖 Rust 路由和前端实际调用，使用合成材料验证账号隔离、异常与重试。

## 界面与架构约定

在修改或新增前端组件时，请先阅读仓库根目录的 [AGENTS.md](AGENTS.md)：

- 所有新增或修改的下拉单选弹窗统一复用 [search-select.tsx](frontend/src/shared/ui/search-select.tsx)（基于官方 shadcn/ui Base UI Combobox，按钮触发 + 弹窗内搜索）。
- 侧栏统一使用 `SidebarProvider` / `Sidebar` / `SidebarTrigger`。
- 保持简洁的学术工作台视觉语言，避免堆砌重复副标题与教学说明；保留影响判断的错误、材料缺失、费用和登录条件提示。

## 如何贡献

1. 从最新的 `dev` 创建短期分支，例如 `feat/export-anki` 或 `fix/timetable-tz`。外部贡献者可以先 Fork 仓库。
2. 向 `dev` 提交 PR，说明改动背景和验证方式。涉及界面变更时请附截图。短期分支使用 Squash and merge，可选择 Enable auto-merge 等待 CI gate 通过。
3. 阶段整合或发版时，从 `dev` 向 `main` 提交 PR，用 Create a merge commit 保留两个长期分支的共同历史。详见[跨平台检查与发布](docs/desktop.md#github-actions-跨端构建)。
4. 请勿提交真实学号、SSO Cookie、模型 API Key 或个人课堂隐私数据。

更多构建与架构细节请参阅 [docs/development.md](docs/development.md) 与 [docs/architecture.md](docs/architecture.md)。
