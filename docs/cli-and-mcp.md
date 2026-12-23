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

示例中的学期、课程和课次 ID 请替换为本机数据。课程参数支持课程 ID 或唯一匹配的课程名关键词。匹配多门时按错误消息中的候选 ID 重试。

```sh
buaa-learn-cli --json status
buaa-learn-cli today
buaa-learn-cli today --now 2026-03-08T09:00:00+08:00
buaa-learn-cli timetable
buaa-learn-cli timetable --all
buaa-learn-cli timetable --week 1
buaa-learn-cli timetable --from 2026-03-02 --to 2026-03-08
buaa-learn-cli courses --semester 2025-20262
buaa-learn-cli lessons 操作系统
buaa-learn-cli digest 操作系统 --json
buaa-learn-cli search "进程调度" --limit 10 --offset 0
buaa-learn-cli search "时间片" --course COURSE_ID --lesson LESSON_ID --type transcript --from 2026-03-02 --to 2026-03-08
buaa-learn-cli brief LESSON_ID
buaa-learn-cli transcript LESSON_ID --start 90 --end 180 --max-chars 2000 --json
buaa-learn-cli ppt LESSON_ID --at 120 --previous
buaa-learn-cli deadlines --course COURSE_ID --include-done
buaa-learn-cli deadlines --course 操作系统 --limit 10 --days 14 --kind homework --full
buaa-learn-cli library --course 线性代数
```

- `status` 和 `today` 返回教学周 `current_week` 和开学日期 `semester_start`。`timetable` 默认查本周，教学周未知时查今天起 7 天。`filtered_by` 表示筛选范围，`total_rows` 是筛选前的行数。`--all`、教学周和日期范围三选一，日期可只给一端。`today`、`timetable`、`deadlines` 均可用 `--now <RFC3339>` 回放。
- 课程列表和 `digest` 的 `catalogue_synced` 表示是否已有课次或目录同步时间。为假时，`digest.missing_reason` 提示先同步目录，此时零课次不能说明同步完成。
- `digest` 按日期列出各讲摘要、关键词和课件页数。`digest_source` 依次取智学课堂速览 `platform_summary`、平台章节 `platform_chapters`、分析 `analysis`、最多三段字幕抽样 `transcript_sample` 或仅标题 `title_only`。摘要最多 300 字。
- `digest.future_lessons_count` 统计上海当天之后没有录播的课次。`digest.unfetched_lessons_count` 仅统计其余课次中既无材料又无分析的课次。`deadlines` 的待同步数也排除未来无录播课次，但以缺少材料为准。
- `search.coverage` 保留全账号统计。`scope_coverage` 按解析后的 `course_id` 和传入的 `lesson_id` 统计，未指定的 ID 为 null，两者都省略时覆盖全账号。检查指定课程的 `catalogue_synced`、总数 `total_lessons`、有材料或分析的 `indexed_lessons`、待同步的 `unfetched_lessons` 和未来无录播的 `future_lessons`。
- `brief.slide_count` 是去重后的总页数。`slide_timestamps` 按时间排序，超过 500 页时仅保留前 499 页和末页，`slide_timestamps_truncated` 为 true。已知命中秒数时直接用 `ppt LESSON_ID --at <命中秒数> --previous --json`，从完整课件中匹配该时刻或之前的最新页。
- `deadlines` 默认按时间倒序返回最多 20 条精简线索。`--days` 按课次日期回溯，`--kind` 过滤线索类型，`--limit` 限制线索数，`--full` 保留上下文。这些选项不限制已确认作业。`total_clues` 是截断前的匹配数，`truncated` 表示是否截断。
- 搜索支持 `transcript`、`summary`、`note` 和 `all`，默认跨课查全部类型。
- 字幕和课件时间以秒计。字幕每次最多 60 段，字符预算默认 8000，范围 200–32000。若 `truncated` 为真，用 `next_start` 更新 `--start`。没有下一段时可增大预算重查。`--previous` 会同时返回前一页。
- `materials_ready: false` 表示材料未就绪，查看 `missing_reason` 并在 App 同步。作业结果里的 `clues` 仍需核实。

## 委托桌面端同步

保持 BUAA Learn App 运行并登录，CLI 通过本机回环连接提交任务。桌面端负责拉取数据并更新主库。

```text
buaa-learn-cli sync courses [--no-wait] [--timeout <SEC>] [--json]
buaa-learn-cli sync timetable [--no-wait] [--timeout <SEC>] [--json]
buaa-learn-cli sync course <COURSE> [--materials] [--no-wait] [--timeout <SEC>] [--json]
buaa-learn-cli sync lesson <LESSON_ID> [--no-wait] [--timeout <SEC>] [--json]
```

前两条分别更新课程列表和课表。`course` 接受当前账号的课程 ID 或唯一匹配的课程名关键词，默认同步课次目录。加 `--materials` 后，目录同步成功才会批量拉取材料。只需一讲时用 `lesson`，传入本地已有的课次 ID。

默认等待任务结束，等待时间默认 90 秒，可设为 1 至 600 秒。两阶段共用等待时间。`--no-wait` 在提交后返回（`waited: false`），与 `--materials` 合用时仍会先等目录同步完成。

拿到任务结果时退出码为 0，`--json` 将完整结果写入 stdout。检查 `status`，只有 `completed` 表示完成，此时可重新查询。`queued` 和 `running` 表示尚未结束。`failed` 表示任务失败，查看 `job_id` 和 `message`。结果还包含 `action`、`target`、`elapsed_ms` 和按阶段排列的 `jobs`。

## 脚本调用

查询默认输出中文文本。加 `--json` 后，成功时 stdout 只有一个 JSON 对象或数组。非零退出时 stdout 为空，stderr 输出单个错误对象，例如 `{"ok":false,"error":{"code":"no_active_account","message":"没有当前账号"}}`。

| 退出码 | 含义 |
| --- | --- |
| 0 | 取得查询或任务结果，包括空结果、材料未同步和任务状态 `failed` |
| 1 | 其他运行时错误，包括 `bridge_error` |
| 2 | 命令、选项或参数无效，或课程名有歧义（`ambiguous_course`） |
| 3 | 无法确定目录、数据库缺失或尚未初始化 |
| 4 | 没有当前登录账号，或需在 App 重新登录（`login_required`） |
| 5 | 找不到课程或课次 |
| 6 | 请打开 App（`app_not_running`）或检查桌面端会话（`auth_rejected`） |
| 7 | 等待同步超时（`sync_timeout`），桌面端任务可能仍在运行 |

## 安装 Agent Skill

在仓库根目录按客户端选择一组命令，将 [Skill](../skills/buaa-learn/SKILL.md) 放入用户技能目录。打开新会话后可询问「查一下今天的北航课表」验证。

```sh
# Claude Code
mkdir -p ~/.claude/skills/buaa-learn
cp skills/buaa-learn/SKILL.md ~/.claude/skills/buaa-learn/

# Codex（软链随仓库更新，目标路径需空出）
mkdir -p ~/.agents/skills
ln -s "$PWD/skills/buaa-learn" ~/.agents/skills/buaa-learn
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

## 12 个只读 MCP 工具

| 工具 | 用途 |
| --- | --- |
| `get_status` | 查看账号、同步进度和教学周 |
| `get_today` | 查看今日课程和待办 |
| `get_timetable` | 查询本周、指定周、日期范围或整学期课表 |
| `list_courses` | 按学期列出课程 |
| `list_lessons` | 列出课程的课次和材料状态 |
| `get_course_digest` | 汇总整门课各讲摘要和关键词 |
| `search_materials` | 检索字幕、摘要和笔记 |
| `get_lesson_brief` | 查看智学课堂速览、分析和课件切换时间 |
| `get_transcript_window` | 按秒读取一段字幕 |
| `get_ppt_at` | 定位指定时刻的课件页，可同时取前一页 |
| `get_deadlines` | 查询已确认作业和待核实线索 |
| `list_library_files` | 查找已导出的本地文件 |

## 4 个 MCP 同步工具

以下工具会委托运行中的桌面端更新数据。完成后重新调用只读工具获取最新内容。

| 工具 | 用途 |
| --- | --- |
| `sync_courses` | 更新课程列表 |
| `sync_timetable` | 更新课表 |
| `sync_course` | 更新指定课程目录，可同时拉取材料 |
| `sync_lesson` | 拉取指定课次材料 |
