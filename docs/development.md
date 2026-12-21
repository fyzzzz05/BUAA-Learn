# 本地开发指南

[系统架构](architecture.md) · [课程问答开发](replay-agent-development.md) · [Tauri 跨平台构建](desktop.md)

## 运行 Tauri 原生版

安装 Node.js 24、稳定版 Rust 和[平台构建工具](desktop.md)。从仓库根目录运行以下命令。

```sh
npm --prefix frontend ci
npm --prefix frontend run build -- --desktop-only
npx --yes "@tauri-apps/cli@^2" dev
```

原生版使用本机回环服务和系统应用数据目录。需要隔离测试时，使用 `src-tauri/src/bridge_tests.rs` 中的临时数据库、模拟校园接口和本地模型。

## 运行旧版 Python 服务

需要 Python 3.11+。默认使用已安装的 Google Chrome 完成学校登录。仓库包含现成的前端构建产物，直接运行时可以先跳过前端构建。

```sh
git clone https://github.com/fyzzzz05/BUAA-Learn.git
cd BUAA-Learn
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -e '.[dev]'
buaa-agent
```

在 Windows PowerShell 中，创建虚拟环境用 `py -3 -m venv .venv`，激活用 `./.venv/Scripts/Activate.ps1`。在 macOS 或 Linux 上，也可在仓库根目录执行 `./start.sh` 来准备 Python 环境和启动应用。

启动后打开 <http://127.0.0.1:8765>。如果端口被占用，可以运行 `buaa-agent --port 8766`。没有 Chrome 时，可运行 `python -m playwright install chromium`，并设置 `BUAA_BROWSER_CHANNEL=chromium`。已有 Edge 时可将浏览器通道设为 `msedge`。

## 旧版 Python 环境变量

日常配置模型可用应用里的「模型与设置」。需要通过文件配置时，从仓库根目录的 [`.env.example`](../.env.example) 复制一份 `.env.local`，填写后重启。已经设置的系统环境变量优先于文件。

| 变量 | 用途 |
| --- | --- |
| `BUAA_DATA_DIR` | 应用数据目录，源码版默认 `./data`。 |
| `BUAA_BROWSER_CHANNEL` | 登录用浏览器，支持 `chrome`、`msedge` 和 `chromium`。 |
| `BUAA_LLM_BASE_URL` | 模型的 API 基础地址，例如 `https://api.example.com/v1` 或 `http://localhost:8000/v1`。 |
| `BUAA_LLM_MODEL` | 模型 ID。 |
| `BUAA_LLM_API_KEY` | API 密钥，本地无鉴权服务可留空。 |
| `BUAA_REPLAY_DB` | 问答索引路径，默认在应用数据目录下读 `replay-index.sqlite3`。 |

生成课堂笔记通常走兼容的 Chat Completions 接口，需要支持 JSON 输出。对于 `api.deepseek.com` 的根路径或 `/v1` 路径，代码使用 Responses 接口。课程问答还需要模型支持工具调用，使用方式见[课程问答指南](course-qa.md)。

## 修改前端

当前版本的 React 源文件位于 [`frontend/src/`](../frontend/src/)，产物写入 [`frontend/webview/`](../frontend/webview/)。旧版页面独立保留在 [`buaa_agent/static/`](../buaa_agent/static/)。修改组件后，可以用和桌面 CI 一致的 Node.js 24 从仓库根目录运行下面的命令。

```sh
npm --prefix frontend ci
npm --prefix frontend run typecheck
npm --prefix frontend run build -- --desktop-only
```

课程下拉、侧栏和自动化选项沿用仓库内相应的 Base UI 组件。第三方组件许可和来源见[第三方声明](../THIRD_PARTY_NOTICES.md)，项目界面约定见 [`AGENTS.md`](../AGENTS.md)。

## 运行验证

在仓库根目录按改动选择检查。

```sh
cargo test --locked --manifest-path native/core/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
python -m pytest -q
python -m ruff check buaa_agent tests
npm --prefix frontend run typecheck
npm --prefix frontend test
npm --prefix desktop test
```

桌面端打包、安装包冒烟测试和发布步骤见[桌面版构建](desktop.md)。反馈问题时，附应用版本、系统和复现步骤。课程接口和问答的回归用例可使用合成材料，个人课堂数据和本地配置留在各自的环境里。
