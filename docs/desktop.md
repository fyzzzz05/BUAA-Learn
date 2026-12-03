# 桌面版构建

桌面版使用 Electron 窗口和本地 Python 服务。安装包内置 Python 运行环境和登录用 Chromium。Windows 构建 x64 安装 EXE，macOS 分别构建 Apple Silicon 和 Intel DMG。

[安装和使用桌面版](getting-started.md) · [本地开发指南](development.md)

## 本机构建

macOS 本机可以运行 `python scripts/build_local_desktop.py`，从当前源码构建并安装到 `/Applications/BUAA Learn.app`。通过桌面冒烟测试后，命令会退出正在运行的 BUAA Learn，用新版替换原应用，并将旧版移入废纸篓。

### 生成分发安装包

在**目标系统及目标架构**运行，使用 Python 3.12+、Node.js 24+：

```sh
python -m venv .venv
# 激活虚拟环境后：
python -m pip install -e ".[dev,replay]" pyinstaller==6.22.3
python scripts/build_desktop_backend.py
python scripts/smoke_desktop_backend.py
cd desktop
npm ci
npm test
npm run pack
cd ..
python scripts/smoke_desktop_app.py
cd desktop
npm run dist:mac
# Windows 改为 npm run dist:win
```

产物位于 `dist/desktop/`。GitHub Actions 的 **Desktop installers** 可手动运行三平台构建，安装包和实际窗口截图附在构建结果中。发布 tag 也会触发构建。

构建全部通过后，可运行 **Publish desktop release**，填写成功构建的 run ID。发布流程校验来源与构建状态，收齐三个安装包后附上 SHA-256 校验值，发布为 `desktop-v版本号` 测试版。

## 配置与数据

通过菜单 **文件 → 打开配置目录** 找到 `.env.local`，填写 `BUAA_LLM_BASE_URL`、`BUAA_LLM_MODEL`、`BUAA_LLM_API_KEY` 后重启。已设置的系统环境变量优先。首次启动自动创建空模板；不会复制开发者的密钥或账户。

- macOS：`~/Library/Application Support/BUAA Learn/`
- Windows：`%APPDATA%\BUAA Learn\`

数据位于其 `data/` 子目录，诊断记录位于 `desktop.log`。在 **模型与设置 → 本地数据与诊断** 可以直接打开数据目录和日志。也可在应用 **模型与设置** 中配置；桌面版将模型密钥按服务地址保存，macOS 使用钥匙串，Windows 使用当前用户的 DPAPI。旧 Web 版用户如需迁移，退出两个版本后，将旧 `data/` 内容复制至上述 `data/`，再把自己的 `.env.local` 模型配置复制到配置目录。

macOS 关闭窗口后应用仍运行，自动化可继续；使用菜单退出或 ⌘Q 才会停止服务。Windows 关闭最后一个窗口即退出。学校登录仍需用户在独立 Chromium 窗口完成，重启后重新登录。

## 构建与分发边界

打包仅包含应用代码、静态资源和运行环境，排除源码根目录 `.env.local`、数据库和课堂材料。启动时使用随机端口和随机会话令牌；渲染页面无 Node.js 权限，服务仅接受本次桌面进程的令牌。开发版 Web 启动方式保持不变。

当前构建未配置 Apple Developer ID、公证或 Windows 代码签名证书，属于未签名测试版。系统可能显示来源或信誉提示；面向广泛分发前需要维护者配置自己的签名身份。在 **模型与设置 → 应用更新** 手动检查 GitHub Releases 的对应平台安装包。应用校验 SHA-256 后，Windows 可退出并启动安装程序，macOS 可退出并打开 DMG，随后在 Finder 中替换应用。卸载默认保留本机学习数据。

macOS 的最低系统要求由 Electron 及随附 Chromium 决定；构建与冒烟测试不等同于每个系统版本的实机兼容测试。Windows 暂提供 x64，暂不提供 Windows ARM64 原生包。

## 试用 Pi 学习助手

退出正在运行的桌面应用，然后在 macOS 终端启动：

```sh
open -a "BUAA Learn" --args --pi-assistant
```

Windows Electron 版可在可执行文件后追加 `--pi-assistant`。在「模型与设置」配置模型后，就可以在学习助手里问整门课的问题，也可以从课次详情点「向学习助手提问」。Pi 会按问题选择读提纲、课件、字幕、学校摘要或附件，工具过程和出处沿用现有界面。

试用支持跨讲问答、追问、课堂分段、小测和已选定的回放时段。问整门课讲了什么时，Pi 按课次读取智学北航的内容摘要。缺摘要时会使用当前学校登录补取，已取回的摘要保存在本机。需要审批补取字幕或 PPT 时，可以退出后普通启动，使用默认学习助手。

运行源码时，可先执行 `npm ci --prefix pi-runtime --ignore-scripts`，再为 Python 服务设置 `BUAA_ASSISTANT_ENGINE=pi`。
