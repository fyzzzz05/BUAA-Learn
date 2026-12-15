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

`.github/workflows/tauri-cross-platform.yml` 负责 macOS（arm64 / x64）、Windows（x64）与 Android（arm64）三端自动测试与打包，测试包保留 14 天。当前默认产物未配置 Apple Developer ID 或 Windows 代码签名证书，属于未签名测试版。
