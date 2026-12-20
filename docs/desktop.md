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
| 推送版本标签或手动运行 Tauri cross-platform | 完整构建 macOS 两种架构的 DMG、Windows NSIS 和 MSI、Android arm64 APK | 是，保留 14 天 |

修改共享 Rust 核心、原生客户端、Windows 工作区或其共享依赖时，还会验证 C# 和 Swift 调用。需要验证旧版 WinUI 安装程序时，手动运行 `windows-native.yml` 并勾选 `verify_windows`。

### 发布步骤

1. 向 `dev` 提交版本准备 PR。核对 Tauri 配置、Cargo 清单及锁文件、Python 包版本、更新日志和下载链接。
2. 创建 `dev` → `main` 的整合 PR。对已通过检查的待发布提交创建 `vX.Y.Z` 标签，确认 [Tauri cross-platform](https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/tauri-cross-platform.yml) 生成四份平台构建产物。标签构建要求 Android 签名配置齐全。macOS 采用本地签名，未公证。Windows 安装包未做发行证书签名。
3. 整合 PR 检查通过后使用合并提交。发布前确认 `git diff --exit-code vX.Y.Z origin/main` 没有差异。如果官网链接随合并切换，应及时发布安装包。
4. 在 `main` 手动运行 [Publish desktop release](https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/publish-desktop.yml)，传入第 2 步的标签构建运行 ID。该流程复用已有安装包，生成 SHA-256 清单，并创建应用更新识别的 `desktop-vX.Y.Z` Release。核对四个公开下载链接及校验值。

[手动构建](https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/tauri-cross-platform.yml)可用于发版前验证。分支手动构建缺少签名配置时会生成 Android 调试包，仅用于测试。
