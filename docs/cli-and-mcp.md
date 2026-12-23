# BUAA Learn CLI 与 MCP

先在 BUAA Learn App 登录并同步。CLI 读取当前账号的本地数据，不修改主库。检索可更新独立搜索索引，索引不可写时使用内存检索。

在仓库根目录运行以下命令，确保 Cargo 的 bin 目录在 PATH 中。

```sh
cargo install --locked --path native/cli
buaa-learn-cli status
buaa-learn-cli --help
buaa-learn-cli search --help
buaa-learn-cli --version
```

默认使用桌面应用的数据目录。可用环境变量 `BUAA_LEARN_DATA_DIR` 或优先级更高的 `--data-dir /path/to/data` 指定包含 `buaa.sqlite3` 的目录。`--data-dir=/path/to/data` 和 `--json` 均可放在查询命令前后。

## 常用查询

示例中的学期、课程和课次 ID 请替换为本机数据。教学周和日期范围二选一，日期可只给一端。

```sh
buaa-learn-cli --json status
buaa-learn-cli today
buaa-learn-cli today --now 2026-03-08T09:00:00+08:00
buaa-learn-cli timetable --week 1
buaa-learn-cli timetable --from 2026-03-02 --to 2026-03-08
buaa-learn-cli courses --semester 2025-20262
buaa-learn-cli lessons COURSE_ID
buaa-learn-cli search "进程调度" --limit 10 --offset 0
buaa-learn-cli search "时间片" --course COURSE_ID --lesson LESSON_ID --type transcript --from 2026-03-02 --to 2026-03-08
buaa-learn-cli brief LESSON_ID
buaa-learn-cli transcript LESSON_ID --start 90 --end 180 --max-chars 2000 --json
buaa-learn-cli ppt LESSON_ID --at 120 --previous
buaa-learn-cli deadlines --course COURSE_ID --include-done
buaa-learn-cli library --course COURSE_ID
```

- 搜索支持 `transcript`、`summary`、`note` 和 `all`，默认跨课查全部类型。
- 字幕和课件时间以秒计。字幕每次最多 60 段，字符预算默认 8000，范围 200–32000。若 `truncated` 为真，用 `next_start` 更新 `--start`。没有下一段时可增大预算重查。`--previous` 会同时返回前一页。
- `materials_ready: false` 表示材料未就绪，查看 `missing_reason` 并在 App 同步。作业结果里的 `clues` 仍需核实。

## 脚本调用

查询默认输出中文文本。加 `--json` 后，成功时 stdout 只有一个 JSON 对象或数组。失败时 stdout 为空，stderr 输出单个错误对象，例如 `{"ok":false,"error":{"code":"no_active_account","message":"没有当前账号"}}`。

| 退出码 | 含义 |
| --- | --- |
| 0 | 成功，包括空结果和材料未同步 |
| 1 | 其他运行时错误 |
| 2 | 命令、选项或参数无效 |
| 3 | 无法确定目录、数据库缺失或尚未初始化 |
| 4 | 没有当前登录账号 |
| 5 | 找不到课程或课次 |

## 安装 Agent Skill

在仓库根目录按客户端选择一组命令，将 [Skill](../skills/buaa-learn/SKILL.md) 放入用户技能目录。打开新会话后可询问「查一下今天的北航课表」验证。

```sh
# Claude Code
mkdir -p ~/.claude/skills/buaa-learn
cp skills/buaa-learn/SKILL.md ~/.claude/skills/buaa-learn/

# Codex
mkdir -p ~/.agents/skills/buaa-learn
cp skills/buaa-learn/SKILL.md ~/.agents/skills/buaa-learn/
```

项目级安装可参考 [Claude Code Skills](https://code.claude.com/docs/en/skills) 和 [Codex Skills](https://developers.openai.com/codex/skills/)。

## Claude Desktop 与 Cursor 的 MCP 配置

以下配置需使用已包含 M3 MCP 服务的二进制。将 `command` 换成 `command -v buaa-learn-cli` 返回的绝对路径。若已有其他服务，只合并 `buaa-learn` 条目。

- [Claude Desktop](https://modelcontextprotocol.io/docs/develop/connect-local-servers) 在设置的开发者页面编辑 `claude_desktop_config.json`。
- [Cursor](https://cursor.com/docs/context/mcp) 使用项目的 `.cursor/mcp.json` 或用户的 `~/.cursor/mcp.json`。

```json
{
  "mcpServers": {
    "buaa-learn": {
      "command": "/Users/yourname/.cargo/bin/buaa-learn-cli",
      "args": ["mcp"]
    }
  }
}
```

自定义目录时将参数改为 `["mcp", "--data-dir", "/path/to/data"]`。重启客户端并检查工具列表。MCP 使用标准输入输出通信，无需添加 `--json`。
