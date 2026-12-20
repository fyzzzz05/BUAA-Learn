# 桌面与移动端构建（Tauri v2 + Rust）

自 `v0.4.0` 起，BUAA Learn 统一采用 **Tauri v2 + React 19 SPA + Rust 核心（`buaa-core`）**，覆盖 **macOS（Apple Silicon / Intel）、Windows（x64）与 Android（arm64）**，不再依赖 Electron、PyInstaller 或内嵌 Chromium / Playwright。

- 登录通过系统原生 WebView 完成北航 SSO；
- 课表同步、AI 资料包、全学期 FTS5 搜索、课堂线索、今日首页、学习助手与 `ui_blocks` 水合全部运行在本地 Rust 核心中，无需 Python sidecar。
- 旧版 Electron + PyInstaller 打包路径（`desktop/`、`scripts/build_desktop_backend.py`）已归档停用，不再随版本发布。

[安装和使用指南](getting-started.md) · [本地开发指南](development.md)

## 本地构建

安装 Node.js 24 与稳定版 Rust。macOS 需要 Xcode Command Line Tools；Windows x64 需要 Visual Studio Build Tools（“使用 C++ 的桌面开发”工作负载）、Windows SDK 与 WebView2。

### 1. 构建前端静态产物

```sh
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build -- --desktop-only
```

### 2. 构建桌面端（macOS / Windows）

```sh
cd native/core && cargo test
cd ../../src-tauri && cargo test --features custom-protocol
cd ..
npx --yes "@tauri-apps/cli@^2" build
```

产物位于 `src-tauri/target/release/bundle/`：
- macOS：DMG 与 `.app`
- Windows：NSIS EXE 与 MSI

### 3. 构建 Android（arm64 APK）

需要 JDK 17、Android SDK Command-line Tools 与 NDK 27.2.12479018（macOS 将 `linux-x86_64` 替换为 `darwin-x86_64`）：

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$PATH"
sdkmanager "platform-tools" "platforms;android-36" "build-tools;36.0.0" "ndk;27.2.12479018"
export NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
bin="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CC_aarch64_linux_android="$bin/aarch64-linux-android24-clang"
export AR_aarch64_linux_android="$bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
rustup target add aarch64-linux-android
if [ ! -d src-tauri/gen/android ]; then
  npx --yes "@tauri-apps/cli@^2" android init --ci
fi
npx --yes "@tauri-apps/cli@^2" android build --apk --target aarch64 --debug
```

调试 APK 位于 `src-tauri/gen/android/app/build/outputs/apk/`。

## 数据目录、密钥与旧版迁移

- macOS：`~/Library/Application Support/io.github.fyzzzz05.buaa-learn/`
- Windows：`%APPDATA%\io.github.fyzzzz05.buaa-learn\`
- Android：应用私有目录

安全与隔离边界：
- 课程、课次、材料、线索与对话历史存于主库 `buaa.sqlite3`（按账号哈希隔离）；
- FTS5 全文索引存于派生库 `search-index.sqlite3`（可随时从主库重建）；
- 北航登录会话与模型 API Key 独立存于私有文件（Unix `0700`/`0600`，Windows 支持 DPAPI），绝不写入 SQLite；
- 未配置模型 API Key 时，课表、课程、全学期搜索、AI 资料包、课堂线索与今日首页均可完整离线使用。

## GitHub Actions 跨端构建

| 触发方式 | 检查内容 | 生成安装包 |
| --- | --- | --- |
| 功能或修复 PR → `dev` | Python、前端和桌面测试。涉及前端、内嵌资源、Rust 或构建流程时，加跑 macOS arm64 上的 Rust 测试、格式与 Clippy 检查 | 否 |
| 整合 PR → `main` | 在上述跨端检查基础上增加 Windows x64 原生测试、Intel Mac 和 Android arm64 交叉编译检查 | 否 |
| 升版合入 main、推送源码标签或手动运行 Tauri cross-platform | 完整构建 macOS 两种架构的 DMG、Windows NSIS 和 MSI、Android arm64 APK | 是，保留 14 天 |

修改共享 Rust 核心、原生客户端、Windows 工作区或其共享依赖时，还会验证 C# 和 Swift 调用。需要验证旧版 WinUI 安装程序时，手动运行 `windows-native.yml` 并勾选 `verify_windows`。

### 自动合并

两个目标分支都要求 `Backend (Python 3.12)`、`Frontend & Desktop Tests` 和 `CI gate`。CI 比较 PR 合并结果和目标分支，按路径调用 Tauri 和 Native 工作流。只有计划外的检查可以跳过。计划失败、应跑的检查被跳过、失败或取消都会阻止合并。

短期分支向 `dev` 提 PR 后可选 **Enable auto-merge → Squash and merge**。指向 `main` 的 PR 必须来自本仓库的 `dev`，手动选择 **Create a merge commit**。普通整合不升版就不会发布。

### 发布步骤

1. 从最新 `dev` 切出版本准备分支，拉取标签后执行 `python3 -m scripts.release_version X.Y.Z`（Python 3.11+，替换为新的正式版本号）。命令只改本地文件，同步 Tauri、Cargo、Python 版本和下载链接。更新日志优先使用 `[Unreleased]`，为空则从上个源码标签以来的非合并提交生成草稿。核对文案后向 `dev` 提 PR。
2. 发起 `dev` → `main` PR，核对 plan 的升版提示、CHANGELOG 和跨平台检查。**合并这个升版 PR 就是发版确认**。不必手动打标签或填写构建 ID。
3. [CI](https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml) 在 main 上复验通过后给合并提交打 `vX.Y.Z` 标签，同一次运行内构建四个平台产物。Android 必须签名，macOS 仅本地签名、未公证，Windows 未做发行证书签名。
4. 自动核验构建来源、源码标签和安装包后，发布应用识别的 `desktop-vX.Y.Z` Release 和 SHA256SUMS.txt。Pages 根据已公开且产物齐全的最新正式版生成链接。核对四个下载和校验值。

**失败恢复**　优先在该次 CI 中重跑失败的任务。不会强移已存在的源码标签，也不会覆盖相同或更高版本的正式版。仅网站部署失败时重跑 [Deploy landing page](https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/deploy-landing.yml)。

备用 [Publish desktop release](https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/publish-desktop.yml) 仅在 main 上接受本仓库成功的独立 [Tauri cross-platform](https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/tauri-cross-platform.yml) 正式源码标签 push 运行 ID，提交必须与本次 main 一致。PR、预发布标签和手动调试构建不可用于正式发布。
