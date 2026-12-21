# 本地开发指南

[系统架构](architecture.md) · [跨平台构建](desktop.md) · [贡献流程](../CONTRIBUTING.md)

## 从源码运行

安装 Node.js 24、稳定版 Rust 和[平台构建工具](desktop.md)。在仓库根目录运行 `./start.sh`，或在任意平台依次执行以下命令。

```sh
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
npx --yes "@tauri-apps/cli@^2" dev
```

React 入口为 `frontend/src/app/main.tsx`。修改前端后重新构建，将 `frontend/webview` 的产物和源文件一起提交。Tauri 构建脚本统一嵌入资源，Rust 启动本机 Axum 服务，系统 WebView 加载页面。开发版使用系统应用数据目录，调试前请退出正在运行的正式版。

## 验证

从仓库根目录运行以下检查。涉及交互时，在桌面端验证受影响的完整操作流程。

```sh
npm --prefix frontend run typecheck
npm --prefix frontend test
npm --prefix frontend run build
cargo fmt --manifest-path native/core/Cargo.toml --check
cargo test --manifest-path native/core/Cargo.toml --locked
cargo clippy --manifest-path native/core/Cargo.toml --locked --all-targets -- -D warnings
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo test --manifest-path src-tauri/Cargo.toml --locked --features custom-protocol
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
```

`src-tauri/src/bridge_tests.rs` 使用临时数据库、模拟校园接口和本地模型测试真实 HTTP 路由。测试用合成课次，禁止提交学校会话、学号、模型密钥、私人课堂材料和本地数据库。

只有修改 CI、发版或离线数据迁移工具时才需要 Python 3.11+。在虚拟环境里安装 `pytest`，在仓库根目录运行 `python -m pytest -q tests`。离线迁移工具依赖 Unix 文件锁。应用启动和前端构建均无需安装这些工具。
