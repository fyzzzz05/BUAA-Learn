# 学习助手的本机模型来源

桌面端打开「设置 → 模型服务」，在「学习助手 · 本机模型」中查看检测结果。登录北航后选定模型，点击「用于问答」。在「学习助手」中选课提问。「切回 API」恢复使用下方的服务配置。每个北航账号分别保存选择。摘要和线索精修仍使用原有 API。

| 来源 | 检测方式 | 问答 |
| --- | --- | --- |
| Codex | 通过 App Server 的 account/read 和 model/list 确认 ChatGPT 登录及模型目录 | 使用 Codex CLI 的临时只读会话，需要支持项目所用参数的版本 |
| Ollama | 查询本机 127.0.0.1 的 11434 端口下的 /v1/models | 模型需支持工具调用和结构化回答 |
| Claude Code、Gemini CLI | 检查 claude、gemini 可执行文件 | 仅检测安装状态 |

检测不会发送课堂材料。模型列表只说明服务公布了这些模型，实际可用性还取决于额度、版本和权限。变更登录账号或安装模型后请重新检测并保存。问答失败不会自动改用另一来源。

Codex 通过云端推理。问题、所选课程上下文、历史消息、检索结果和所附材料可能发往当前 Codex 账号。仅提交允许发送的内容。每次检索往返都可能消耗额度。Codex 的用量未计入应用的 API token 统计。Ollama 的本机端点也可能提供云模型，使用前请核对模型。

## 扩展与测试

检测思路参考 [Orca 的 installed-agent-detection](https://github.com/stablyai/orca/blob/main/src/main/preflight/installed-agent-detection.ts)。在 src-tauri/src/local_providers.rs 的 CATALOG 注册固定命令，在 probe 返回真实可用的模型 ID，再在 LocalClient 中实现消息和工具调用转换。只检测到可执行文件时不开放问答。不要接受前端提交的任意命令或脚本。

在 src-tauri 下运行 cargo test --lib。四个忽略的集成测试需要本机 Codex。live_discovery_and_selection 在临时数据库验证来源切换，live_codex、live_course_map 和 live_codex_fixture_qa 会用虚构资料发送真实请求并消耗额度。单独运行示例为 cargo test --lib live_codex_fixture_qa -- --ignored。

## 课程学习记忆

![本机检测与学习记忆演示](images/local-study-memory.gif)

1. 在学习助手中选一门课，点击「学习记忆」，记录学到哪一讲、需要复习的概念和偏好的讲解方式。保存后，本课程的新提问会把这段文字发给选中的问答模型。学习记忆不作为引用证据。
2. 如需与独立的 Codex 会话交换进度，先注册下方的专用 MCP 服务。打开 BUAA Learn 并登录，在需要共享的课程中开启「允许 Codex 通过 MCP 读取和追加」后保存。默认关闭，每门课独立设置。
3. 在已加载 MCP 的 Codex 会话中说「读取我共享的课程学习记忆，接着讲速度瞬心」。完成练习后可说「把今天的薄弱点追加到这门课的学习记忆」。回到学习助手，点击学习记忆面板的刷新按钮查看追加结果。
4. 关闭共享并保存，可阻止该接口继续访问这门课。「清空并关闭共享」同时清除当前笔记。已经发送到模型、历史消息或外部客户端的内容不受影响。

### 独立的记忆接口

macOS 示例，其他平台请将可执行文件路径替换为本机安装路径。已配置后无需重复添加。可用 `codex mcp remove buaa-study` 移除此连接。

```sh
codex mcp add buaa-study -- "/Applications/BUAA Learn.app/Contents/MacOS/buaa-learn-cli" mcp --study-memory
```

此模式只暴露两个工具。普通 `mcp` 模式的工具列表保持不变。接口使用运行中桌面端的当前账号，不能自动获取 Codex 历史或内部记忆。

- `read_study_memory` 只返回已共享课程的课程名、笔记和版本号。
- `append_study_memory` 需要刚读取的版本号，只能追加。任何保存或撤销都会使旧版本号失效。发生冲突时先重新读取，检查是否已写入，避免重复。每门课最多 2000 字。

演示使用测试账号与虚构课程，展示真实模型检测和 Codex 通过 MCP 写回的结果。动图压缩了等待时间。
