# Contributing to BUAA Learn

感谢你关注并愿意参与 **BUAA Learn** 的开发！无论是修复 Bug、优化界面细节、改进北航课堂 Agent 工具，还是完善文档，都非常欢迎。

## 本地开发环境准备

### 1. 后端（Python 3.11+）

```bash
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -e ".[dev,replay]"
```

启动本地服务（默认 `http://127.0.0.1:8765`）：

```bash
python -m buaa_agent --port 8765
```

### 2. 前端（Node.js 22+ / React 19 + TypeScript + Tailwind CSS v4）

```bash
cd frontend
npm ci
npm run typecheck
npm run build -- --desktop-only
```

构建产物会输出到 `buaa_agent/static/`，刷新本地服务页面即可预览。

### 3. 桌面端测试（Electron）

```bash
cd desktop
npm ci
npm test
```

## 提交前检查

在发起 Pull Request 之前，请确认以下命令全部通过：

```bash
# 后端代码风格与单元测试
ruff check buaa_agent tests
python -m pytest -q

# 前端类型检查、构建与课表单测
npm --prefix frontend run typecheck
npm --prefix frontend run build -- --desktop-only
npm --prefix frontend run test:timetable

# 桌面端边界与更新器测试
npm --prefix desktop test
```

## 界面与架构约定

在修改或新增前端组件时，请先阅读仓库根目录的 [AGENTS.md](AGENTS.md)：

- 所有新增或修改的下拉单选弹窗统一复用 [search-select.tsx](frontend/src/shared/ui/search-select.tsx)（基于官方 shadcn/ui Base UI Combobox，按钮触发 + 弹窗内搜索）。
- 侧栏统一使用 `SidebarProvider` / `Sidebar` / `SidebarTrigger`。
- 保持简洁的学术工作台视觉语言，避免堆砌重复副标题与教学说明；保留影响判断的错误、材料缺失、费用和登录条件提示。

## 如何贡献

1. Fork 本仓库并从 `main` 创建新分支（例如 `feat/export-anki` 或 `fix/timetable-tz`）。
2. 提交小而清晰的 Commit，并在 PR 中说明改动背景与验证方式；如涉及界面变更请附截图。
3. 请勿提交真实学号、SSO Cookie、模型 API Key 或个人课堂隐私数据。

更多构建与架构细节请参阅 [docs/development.md](docs/development.md) 与 [docs/architecture.md](docs/architecture.md)。
