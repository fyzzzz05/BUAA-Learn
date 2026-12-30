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
