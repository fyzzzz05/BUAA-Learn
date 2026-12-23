mod display;

use crate::bridge_client::{BridgeClient, BridgeError, SyncOutcome};
use buaa_core::{
    daily,
    reader::{DeadlinesFilter, Reader, ReaderError, SearchRequest},
    store::StoreError,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::json;
use std::{collections::BTreeMap, path::Path, str::FromStr};

use ReaderError::InvalidArgument;
type Result<T> = std::result::Result<T, ReaderError>;

const SEARCH_USAGE: &str = concat!(
    "<QUERY> [--course <COURSE>] [--lesson <ID>] [--type <transcript|summary|note|all>] ",
    "[--from <YYYY-MM-DD>] [--to <YYYY-MM-DD>] [--limit <N>] [--offset <N>]"
);
const COMMANDS: &[(&str, &str, &str)] = &[
    ("status", "", "账号与同步状态"),
    ("today", "[--now <RFC3339>]", "今日课程与待办"),
    (
        "timetable",
        "[--all | --week <N> | --from <YYYY-MM-DD> --to <YYYY-MM-DD>] [--now <RFC3339>]",
        "课表（默认本周或未来 7 天，起止日期可单独指定）",
    ),
    ("courses", "[--semester <ID>]", "课程列表"),
    ("digest", "<COURSE>", "整门课摘要与关键词"),
    ("lessons", "<COURSE>", "课次列表"),
    ("search", SEARCH_USAGE, "检索课堂材料"),
    ("brief", "<LESSON_ID>", "智学课堂速览与分析"),
    (
        "transcript",
        "<LESSON_ID> [--start <SEC>] [--end <SEC>] [--max-chars <N>]",
        "录播字幕（秒）",
    ),
    (
        "ppt",
        "<LESSON_ID> --at <SEC> [--previous]",
        "指定秒数的课件页",
    ),
    (
        "deadlines",
        "[--course <COURSE>] [--include-done] [--kind <KIND>] [--days <N>] [--limit <N>] [--full] [--now <RFC3339>]",
        "作业与待确认线索（默认最多 20 条精简线索）",
    ),
    ("library", "[--course <COURSE>]", "本地文件"),
    ("sync", "<courses|timetable|course|lesson> [参数] [--no-wait] [--timeout <SEC>]", "委托运行中的 BUAA Learn 桌面端同步"),
    ("mcp", "", "启动 MCP 标准输入输出服务"),
];

fn help(command: Option<&str>) -> Result<()> {
    if let Some(name) = command {
        let (_, usage, title) = COMMANDS
            .iter()
            .find(|c| c.0 == name)
            .ok_or_else(|| InvalidArgument(format!("未知命令 {name}")))?;
        println!("{title}\n用法：buaa-learn-cli {name} {usage}");
    } else {
        println!("用法：buaa-learn-cli [全局选项] <命令> [参数]");
        for (name, _, title) in COMMANDS {
            println!("  {name:12} {title}");
        }
    }
    if command == Some("sync") {
        for usage in [
            "courses",
            "timetable",
            "course <COURSE> [--materials]",
            "lesson <LESSON_ID>",
        ] {
            println!("  buaa-learn-cli sync {usage} [--no-wait] [--timeout <SEC>]");
        }
        println!(
            "默认等待完成，超时默认 90 秒（1..=600）。--materials 先等待目录同步，再批量拉取材料。"
        );
    }
    if command.is_none_or(|name| {
        matches!(
            name,
            "lessons" | "digest" | "deadlines" | "library" | "search" | "sync"
        )
    }) {
        println!("<COURSE> 可用课程 ID 或唯一匹配的课程名关键词");
    }
    println!("全局选项：--data-dir <PATH>  --json  -h, --help  -V, --version");
    Ok(())
}

#[derive(Default)]
struct Args<'a> {
    words: Vec<&'a str>,
    options: BTreeMap<&'a str, &'a str>,
}

impl<'a> Args<'a> {
    fn parse(args: &'a [String]) -> Result<Self> {
        let mut parsed = Self::default();
        let mut iter = args.iter().map(String::as_str);
        while let Some(arg) = iter.next() {
            if arg == "--" {
                parsed.words.extend(iter);
                break;
            }
            if !arg.starts_with('-') {
                parsed.words.push(arg);
                continue;
            }
            let (key, inline) = arg
                .split_once('=')
                .map_or((arg, None), |(k, v)| (k, Some(v)));
            let value = match key {
                "--all" | "--full" | "--json" | "--previous" | "--include-done" | "-h"
                | "--materials" | "--no-wait" | "--help" | "-V" | "--version"
                    if inline.is_none() =>
                {
                    ""
                }
                "--kind" | "--days" | "--data-dir" | "--now" | "--week" | "--from" | "--to"
                | "--semester" | "--course" | "--lesson" | "--type" | "--limit" | "--offset"
                | "--start" | "--end" | "--max-chars" | "--at" | "--timeout" => inline
                    .or_else(|| iter.next().filter(|v| !v.starts_with('-')))
                    .filter(|v| !v.trim().is_empty())
                    .ok_or_else(|| InvalidArgument(format!("{key} 缺少有效值")))?,
                _ => return Err(InvalidArgument(format!("未知选项 {arg}"))),
            };
            if parsed.options.insert(key, value).is_some() {
                return Err(InvalidArgument(format!("重复选项 {key}")));
            }
        }
        Ok(parsed)
    }

    fn take(&mut self, key: &str) -> Option<&'a str> {
        self.options.remove(key)
    }
    fn number<T: FromStr>(&mut self, key: &str) -> Result<Option<T>> {
        self.take(key)
            .map(|v| {
                v.parse()
                    .map_err(|_| InvalidArgument(format!("{key} 数字无效")))
            })
            .transpose()
    }
    fn date(&mut self, key: &str) -> Result<Option<&'a str>> {
        let value = self.take(key);
        if value.is_some_and(|s| s.len() != 10 || NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err())
        {
            return Err(InvalidArgument(format!("{key} 需要 YYYY-MM-DD")));
        }
        Ok(value)
    }
    fn now(&mut self) -> Result<daily::InstantLocal> {
        match self.take("--now") {
            Some(v) => DateTime::parse_from_rfc3339(v)
                .map_err(|_| InvalidArgument("--now 需要 RFC3339 时间".into())),
            None => Ok(daily::local(Utc::now().fixed_offset())),
        }
    }
    // Check unused options before touching the workspace.
    fn data_dir(&mut self) -> Result<Option<&'a Path>> {
        let path = self.take("--data-dir").map(Path::new);
        if let Some(key) = self.options.keys().next() {
            return Err(InvalidArgument(format!("此命令不支持 {key}")));
        }
        Ok(path)
    }
    fn open(mut self) -> Result<Reader> {
        Reader::open(self.data_dir()?)
    }
}

enum CliError {
    Reader(ReaderError),
    Bridge(BridgeError),
}
impl From<ReaderError> for CliError {
    fn from(err: ReaderError) -> Self {
        Self::Reader(err)
    }
}
impl From<BridgeError> for CliError {
    fn from(err: BridgeError) -> Self {
        Self::Bridge(err)
    }
}
type CliResult<T> = std::result::Result<T, CliError>;

fn sync(mut args: Args<'_>) -> CliResult<SyncOutcome> {
    let wait = args.take("--no-wait").is_none();
    let timeout = args.number::<u64>("--timeout")?.unwrap_or(90);
    if !(1..=600).contains(&timeout) {
        return Err(InvalidArgument("--timeout 需要 1..=600 秒".into()).into());
    }
    let materials = args.words.get(1) == Some(&"course") && args.take("--materials").is_some();
    let dir = args.data_dir()?;
    let connect = || BridgeClient::connect(dir);
    Ok(match args.words.as_slice() {
        ["sync", "courses"] => connect()?.sync_courses(wait, timeout)?,
        ["sync", "timetable"] => connect()?.sync_timetable(wait, timeout)?,
        ["sync", "course", query] if !query.trim().is_empty() => {
            let id = Reader::open(dir)?.resolve_course(query)?;
            connect()?.sync_course(&id, materials, wait, timeout)?
        }
        ["sync", "lesson", id] if !id.trim().is_empty() => {
            Reader::open(dir)?.lesson_brief(id)?;
            connect()?.sync_lesson(id, wait, timeout)?
        }
        _ => return Err(InvalidArgument("请查看 sync --help".into()).into()),
    })
}

fn execute(args: &[String], json_mode: bool) -> CliResult<()> {
    let mut a = Args::parse(args)?;
    a.take("--json");
    if a.take("--version").is_some() || a.take("-V").is_some() {
        println!("buaa-learn-cli {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if a.take("--help").is_some() || a.take("-h").is_some() {
        return Ok(help(a.words.first().copied())?);
    }
    let Some(&cmd) = a.words.first() else {
        return Err(InvalidArgument("缺少命令，请查看 --help".into()).into());
    };
    let result = if cmd == "sync" {
        json!(sync(a)?)
    } else {
        query(cmd, a)?
    };
    if json_mode {
        println!("{result}");
    } else {
        display::print(cmd, &result);
    }
    Ok(())
}

fn query(cmd: &str, mut a: Args<'_>) -> Result<serde_json::Value> {
    let needs_arg = matches!(
        cmd,
        "digest" | "lessons" | "search" | "brief" | "transcript" | "ppt"
    );
    let id = a.words.get(1).copied().unwrap_or_default();
    if a.words.len() != 1 + usize::from(needs_arg) || (needs_arg && id.trim().is_empty()) {
        return Err(InvalidArgument(format!("请查看 {cmd} --help")));
    }
    let result = match cmd {
        "status" => json!(a.open()?.status()?),
        "today" => {
            let now = a.now()?;
            a.open()?.today(now)?
        }
        "timetable" => {
            let week = a.number("--week")?;
            let from = a.date("--from")?;
            let to = a.date("--to")?;
            let all = a.take("--all").is_some();
            if all && (week.is_some() || from.is_some() || to.is_some()) {
                return Err(InvalidArgument(
                    "--all 不能与 --week、--from 或 --to 同时使用".into(),
                ));
            }
            let now = a.now()?;
            json!(a.open()?.timetable_filtered(week, from, to, all, now)?)
        }
        "courses" => {
            let semester = a.take("--semester");
            json!(a.open()?.list_courses(semester)?)
        }
        "digest" => json!(a.open()?.course_digest(id)?),
        "lessons" => json!(a.open()?.list_lessons(id)?),
        "search" => {
            let kind = a.take("--type");
            if !matches!(kind, None | Some("transcript" | "summary" | "note" | "all")) {
                return Err(InvalidArgument(
                    "--type 需要 transcript、summary、note 或 all".into(),
                ));
            }
            let request = SearchRequest {
                query: id.into(),
                course_id: a.take("--course").map(str::to_owned),
                lesson_id: a.take("--lesson").map(str::to_owned),
                material_type: kind.filter(|v| *v != "all").map(str::to_owned),
                date_from: a.date("--from")?.map(str::to_owned),
                date_to: a.date("--to")?.map(str::to_owned),
                limit: a.number("--limit")?,
                offset: a.number("--offset")?.unwrap_or_default(),
            };
            a.open()?.search(request)?
        }
        "brief" => json!(a.open()?.lesson_brief(id)?),
        "transcript" => {
            let start = a.number("--start")?.unwrap_or(0.);
            let end = a.number("--end")?.unwrap_or(f64::MAX);
            let cap = a.number("--max-chars")?;
            json!(a.open()?.transcript_window(id, start, end, cap)?)
        }
        "ppt" => {
            let at = a
                .number("--at")?
                .ok_or_else(|| InvalidArgument("缺少 --at <SEC>".into()))?;
            let previous = a.take("--previous").is_some();
            json!(a.open()?.ppt_at(id, at, previous)?)
        }
        "deadlines" => {
            let filter = DeadlinesFilter {
                course: a.take("--course").map(str::to_owned),
                include_done: a.take("--include-done").is_some(),
                kind: a.take("--kind").map(str::to_owned),
                days: a.number("--days")?,
                limit: Some(a.number("--limit")?.unwrap_or(20)),
                compact: a.take("--full").is_none(),
            };
            let now = a.now()?;
            json!(a.open()?.deadlines_filtered(filter, now)?)
        }
        "library" => {
            let course = a.take("--course");
            json!(a.open()?.library_files(course)?)
        }
        _ => return Err(InvalidArgument(format!("未知命令 {cmd}"))),
    };
    Ok(result)
}

pub fn run(args: &[String]) -> i32 {
    let json_mode = args
        .iter()
        .take_while(|s| s.as_str() != "--")
        .any(|s| s == "--json");
    let Err(err) = execute(args, json_mode) else {
        return 0;
    };
    let (exit, code, message) = match err {
        CliError::Bridge(err) => {
            let (exit, code) = match err {
                BridgeError::AppNotRunning(_) => (6, "app_not_running"),
                BridgeError::LoginRequired(_) => (4, "login_required"),
                BridgeError::AuthRejected(_) => (6, "auth_rejected"),
                BridgeError::Timeout { .. } => (7, "sync_timeout"),
                BridgeError::Workspace(_) => (3, "workspace"),
                _ => (1, "bridge_error"),
            };
            (exit, code, err.to_string())
        }
        CliError::Reader(err) => {
            let (exit, code) = match err {
                InvalidArgument(_) => (2, "invalid_argument"),
                ReaderError::AmbiguousCourse { .. } => (2, "ambiguous_course"),
                ReaderError::Workspace(_) => (3, "workspace"),
                ReaderError::Store(StoreError::NotFound) => (3, "database_not_found"),
                ReaderError::Store(StoreError::NotInitialized) => (3, "database_not_initialized"),
                ReaderError::NoActiveAccount => (4, "no_active_account"),
                ReaderError::CourseNotFound(_) => (5, "course_not_found"),
                ReaderError::LessonNotFound(_) => (5, "lesson_not_found"),
                _ => (1, "runtime_error"),
            };
            (exit, code, err.to_string())
        }
    };
    if json_mode {
        eprintln!(
            "{}",
            json!({"ok":false,"error":{"code":code,"message":message}})
        );
    } else {
        eprintln!("{message}");
    }
    exit
}
