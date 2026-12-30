use buaa_core::{
    store::{RecordKind as Kind, Store},
    workspace::{DB_FILENAME, SEARCH_INDEX_FILENAME},
};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "buaa-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> Store {
        Store::open(&self.0.join(DB_FILENAME)).unwrap()
    }
    fn seed(&self) -> Store {
        let mut db = self.store();
        db.set_setting(
            "profile",
            &json!({"owner":"owner_a","name":"小明","cookie":"SECRET_COOKIE"}),
        )
        .unwrap();
        db.set_setting("api_key", &json!("SECRET_KEY")).unwrap();
        for (owner, c, l, name) in [
            ("owner_a", "c", "l", "数学"),
            ("owner_a", "d", "m", "物理"),
            ("owner_b", "SECRET", "SECRET", "SECRET"),
        ] {
            db.put(
                owner,
                Kind::Course,
                c,
                &json!({"id":c,"name":name,"semester":"term"}),
            )
            .unwrap();
            db.put(
                owner,
                Kind::Lesson,
                l,
                &json!({"id":l,"course_id":c,"title":name,"date":"2026-03-08"}),
            )
            .unwrap();
            db.put(owner,Kind::Material,l,&json!({"platform_summary":{"overview":"核心概念"},"segments":[{"start":0,"end":1,"text":format!("向量{name}")},{"start":1,"end":2,"text":"字".repeat(195)},{"start":2,"end":3,"text":"后续内容"}],"slides":[{"start":1,"url":"https://example.org/1"},{"start":2,"url":"https://example.org/2"}]})).unwrap();
        }
        db.put(
            "owner_a",
            Kind::Lesson,
            "empty",
            &json!({"id":"empty","course_id":"c","title":"待同步"}),
        )
        .unwrap();
        db.put(
            "owner_a",
            Kind::Meta,
            "semester",
            &json!({"id":"2025-20262"}),
        )
        .unwrap();
        db.put("owner_a",Kind::Meta,"schedule",&json!({"semester":"2025-20262","rows":[{"date":"2026-03-08","time":"08:00-09:00","name":"数学"},{"date":"2026-03-10","name":"物理","time":"10:00-11:00"}]})).unwrap();
        db.put(
            "owner_a",
            Kind::Task,
            "t",
            &json!({"id":"t","confirmed":true,"title":"习题","course_id":"c"}),
        )
        .unwrap();
        db.put(
            "owner_a",
            Kind::Meta,
            "lesson_file:a",
            &json!({"artifact_id":"a","filename":"讲义.md","lesson_id":"l"}),
        )
        .unwrap();
        db
    }
    fn run(&self, args: &[&str], exit: i32) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_buaa-learn-cli"))
            .arg("--data-dir")
            .arg(&self.0)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(exit), "{args:?} {out:?}");
        let (data, empty) = if exit == 0 {
            (out.stdout, out.stderr)
        } else {
            (out.stderr, out.stdout)
        };
        assert!(empty.is_empty(), "{args:?}");
        let text = String::from_utf8(data).unwrap();
        assert!(!text.contains("SECRET") && !text.contains("owner_b") && !text.contains("api_key"));
        text
    }
    fn json(&self, args: &[&str], exit: i32) -> Value {
        let text = self.run(&[args, &["--json"]].concat(), exit);
        let result: Value = serde_json::from_str(&text).unwrap();
        if exit != 0 {
            assert_eq!(result["ok"], false);
            assert!(result["error"]["message"].is_string());
            assert!(result["error"]["code"].is_string());
        }
        result
    }
}

const CASES: &[(&[&str], &str, &str)] = &[
    (&["status"], "/owner", "owner_a"),
    (
        &["today", "--now", "2026-03-08T09:00:00+08:00"],
        "/date",
        "2026-03-08",
    ),
    (&["timetable", "--week", "1"], "/rows/0/time", "08:00-09:00"),
    (&["courses", "--semester", "term"], "/0/semester", "term"),
    (&["digest", "数"], "/course/id", "核心概念"),
    (&["lessons", "数"], "/0/id", "待同步"),
    (
        &["search", "向量", "--type", "all"],
        "/hits/0/lesson_id",
        "向量",
    ),
    (&["brief", "l"], "/platform_summary/overview", "核心概念"),
    (&["transcript", "l"], "/segments/0/text", "向量数学"),
    (
        &["ppt", "l", "--at", "2", "--previous"],
        "/pages/1/url",
        "https://example.org/2",
    ),
    (
        &["deadlines", "--course", "c", "--include-done"],
        "/tasks/0/title",
        "习题",
    ),
    (&["library", "--course", "c"], "/0/filename", "讲义.md"),
];

#[test]
fn help_and_version_without_workspace() {
    let d = Dir::new();
    assert!(d.run(&["--help"], 0).contains("mcp"));
    for (args, _, _) in CASES {
        assert!(d.run(&[args[0], "--help"], 0).contains(args[0]));
    }
    assert_eq!(
        d.run(&["-V"], 0).trim(),
        concat!("buaa-learn-cli ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn all_commands_are_account_bound_in_both_modes() {
    let d = Dir::new();
    d.seed();
    for (args, pointer, expected) in CASES {
        let data = d.json(args, 0);
        assert!(
            data.pointer(pointer).is_some_and(Value::is_string),
            "{args:?} {data}"
        );
        let text = d.run(args, 0);
        assert!(text.contains(expected), "{args:?} {text}");
    }
    assert_eq!(d.json(&["courses"], 0).as_array().unwrap().len(), 2);
}

#[test]
fn missing_materials_are_successful_and_explicit() {
    let d = Dir::new();
    d.seed();
    for args in [
        &["brief", "empty"][..],
        &["transcript", "empty"],
        &["ppt", "empty", "--at", "0"],
    ] {
        let data = d.json(args, 0);
        assert_eq!(data["materials_ready"], false);
        let reason = data["missing_reason"].as_str().unwrap();
        assert!(reason.contains("同步") && d.run(args, 0).contains(reason));
    }
}

#[test]
fn unicode_pagination_resumes_without_repeating() {
    let d = Dir::new();
    d.seed();
    let args = ["transcript", "l", "--max-chars", "200"];
    let page = d.json(&args, 0);
    assert_eq!(page["segments"].as_array().unwrap().len(), 2);
    assert_eq!(page["truncated"], true);
    assert!(d.run(&args, 0).contains("--start 2"));
    let next = d.json(
        &[
            "transcript",
            "l",
            "--start",
            &page["next_start"].to_string(),
            "--end",
            "3",
        ],
        0,
    );
    assert_eq!(next["segments"][0]["text"], "后续内容");
    assert_eq!(next["truncated"], false);
}

#[test]
fn search_falls_back_and_filters() {
    let d = Dir::new();
    d.seed();
    fs::create_dir(d.0.join(SEARCH_INDEX_FILENAME)).unwrap();
    let all = d.json(&["search", "向量"], 0);
    assert_eq!(all["total"], 2);
    assert_ne!(all["hits"][0]["course_id"], all["hits"][1]["course_id"]);
    let filtered = d.json(
        &[
            "search",
            "向量",
            "--course",
            "数学",
            "--lesson",
            "l",
            "--type",
            "transcript",
            "--from",
            "2026-03-08",
            "--to",
            "2026-03-08",
            "--limit",
            "1",
            "--offset",
            "0",
        ],
        0,
    );
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["hits"][0]["lesson_id"], "l");
}

#[test]
fn failures_use_stderr_and_distinct_exit_codes() {
    let d = Dir::new();
    for args in [
        &["unknown"][..],
        &["ppt", "l"],
        &["brief"],
        &["today", "--now", "bad"],
        &["timetable", "--all", "--week", "1"],
        &["timetable", "--all", "--from", "2026-03-02"],
        &["timetable", "--all", "--to", "2026-03-08"],
        &["timetable", "--from", "2026-02-29"],
        &["search", "x", "--limit", "oops"],
        &["search", "x", "--type", "pdf"],
        &["status", "--course", "c"],
    ] {
        d.json(args, 2);
    }
    d.json(&["status"], 3);
    assert!(!d.0.join(DB_FILENAME).exists());
    drop(d.store());
    d.json(&["status"], 4);
    d.seed();
    d.json(&["transcript", "l", "--end", "NaN"], 2);
    d.json(&["timetable", "--week", "0"], 2);
    d.json(&["lessons", "bad"], 5);
    d.json(&["brief", "bad"], 5);
    assert!(d.run(&["brief", "bad"], 5).contains("课次不存在"));
}

#[test]
fn concurrent_writer_and_trailing_directory() {
    let d = Dir::new();
    let mut writer = d.seed();
    let out = Command::new(env!("CARGO_BIN_EXE_buaa-learn-cli"))
        .args(["--json", "status"])
        .arg(format!("--data-dir={}", d.0.display()))
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["owner"],
        "owner_a"
    );
    writer
        .put("owner_a", Kind::Course, "e", &json!({"id":"e"}))
        .unwrap();
    drop(writer);
    assert_eq!(d.json(&["status"], 0)["courses_count"], 3);
    assert_eq!(
        d.json(&["brief", "l"], 0)["platform_summary"]["overview"],
        "核心概念"
    );
}

#[test]
fn empty_and_corrupt_databases_are_distinct() {
    let d = Dir::new();
    let path = d.0.join(DB_FILENAME);
    fs::write(&path, []).unwrap();
    assert_eq!(
        d.json(&["status"], 3)["error"]["code"],
        "database_not_initialized"
    );
    fs::write(&path, b"invalid sqlite database").unwrap();
    assert_eq!(d.json(&["status"], 1)["error"]["code"], "runtime_error");
}

const NOW: &str = "2026-03-08T09:00:00+08:00";

#[test]
fn course_digest_and_ambiguous_keyword() {
    let d = Dir::new();
    let mut db = d.seed();
    let digest = d.json(&["digest", "数"], 0);
    assert_eq!(digest["course"]["id"], "c");
    assert_eq!(digest["unfetched_lessons_count"], 1);
    assert_eq!(digest["lessons"].as_array().unwrap().len(), 2);
    assert_eq!(digest["lessons"][1]["digest"], "核心概念");
    db.put(
        "owner_a",
        Kind::Course,
        "e",
        &json!({"id":"e","name":"代数"}),
    )
    .unwrap();
    let error = d.json(&["digest", "数"], 2);
    assert_eq!(error["error"]["code"], "ambiguous_course");
    let message = error["error"]["message"].as_str().unwrap();
    assert!(message.contains("数学 (c)") && message.contains("代数 (e)"));
}

#[test]
fn calendar_and_slide_navigation() {
    let d = Dir::new();
    d.seed();
    let status = d.json(&["status"], 0);
    assert!(status.get("current_week").is_some());
    assert_eq!(status["semester_start"], "2026-03-02");
    assert_eq!(d.json(&["today", "--now", NOW], 0)["current_week"], 1);
    let week = d.json(&["timetable", "--now", NOW], 0);
    assert_eq!(week["filtered_by"], "current_week:1");
    assert_eq!(week["rows"].as_array().unwrap().len(), 1);
    assert_eq!(week["total_rows"], 2);
    assert_eq!(
        d.json(&["timetable", "--all"], 0)["rows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let brief = d.json(&["brief", "l"], 0);
    assert_eq!(brief["slide_count"], 2);
    assert_eq!(brief["slide_timestamps"], json!([1.0, 2.0]));
}

#[test]
fn compact_deadlines_and_full_context() {
    let d = Dir::new();
    let mut db = d.seed();
    for id in ["l", "m"] {
        db.put("owner_a",Kind::Material,id,&json!({"segments":[{"start":0,"end":1,"text":"课堂小结"},{"start":5,"end":10,"text":"本周五提交第一次实验作业，不能迟交。"}]})).unwrap();
    }
    let args = ["deadlines", "--limit", "1", "--days", "14", "--now", NOW];
    let compact = d.json(&args, 0);
    assert_eq!(compact["total_clues"], 2);
    assert_eq!(compact["truncated"], true);
    assert_eq!(compact["clues"].as_array().unwrap().len(), 1);
    assert!(compact["clues"][0].get("context_before").is_none());
    let text = d.run(&args, 0);
    assert!(text.contains("共 2 条") && text.contains("--limit") && text.contains("--course"));
    let full = d.json(
        &[
            "deadlines",
            "--course",
            "数学",
            "--kind",
            "homework",
            "--full",
        ],
        0,
    );
    assert_eq!(full["total_clues"], 1);
    assert!(full["clues"][0]["context_before"].is_string());
}

fn mock_bridge(dir: &Dir, steps: Vec<(&'static str, u16, Value)>) -> std::thread::JoinHandle<()> {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    fs::write(
        dir.0.join("runtime-bridge.json"),
        json!({"port": listener.local_addr().unwrap().port(), "token":"SECRET"}).to_string(),
    )
    .unwrap();
    std::thread::spawn(move || {
        for (request, code, response) in steps {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = reader.by_ref().lines().map(Result::unwrap);
            assert_eq!(headers.next().unwrap(), format!("{request} HTTP/1.1"));
            let headers: Vec<_> = headers.take_while(|line| !line.is_empty()).collect();
            assert!(headers.iter().any(|h| h == "X-Buaa-Desktop: SECRET"));
            if request.ends_with("/batch-fetch") {
                const EXPECTED: &[u8] = br#"{"scope":"all"}"#;
                let mut body = [0; EXPECTED.len()];
                reader.read_exact(&mut body).unwrap();
                assert_eq!(&body, EXPECTED);
            }
            let body = response.to_string();
            write!(
                socket,
                "HTTP/1.1 {code} Mock\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    })
}

#[test]
fn sync_course_resolves_keyword_and_waits_for_both_jobs() {
    let dir = Dir::new();
    dir.seed()
        .put(
            "owner_a",
            Kind::Course,
            "c",
            &json!({"id":"c","name":"线性代数基础"}),
        )
        .unwrap();
    let server = mock_bridge(
        &dir,
        vec![
            (
                "POST /api/courses/c/sync",
                200,
                json!({"id":"a","status":"queued"}),
            ),
            (
                "GET /api/jobs",
                200,
                json!({"jobs":[{"id":"a","status":"completed"}]}),
            ),
            (
                "POST /api/courses/c/batch-fetch",
                200,
                json!({"id":"b","status":"running"}),
            ),
            (
                "GET /api/jobs",
                200,
                json!({"jobs":[{"id":"b","status":"completed"}]}),
            ),
        ],
    );
    let result = dir.json(&["sync", "course", "线性代数", "--materials"], 0);
    assert_eq!(result["status"], "completed");
    assert_eq!(result["target"], "c");
    assert_eq!(result["waited"], true);
    assert_eq!(result["jobs"][0]["id"], "a");
    assert_eq!(result["jobs"][1]["id"], "b");
    assert_eq!(result["job_id"], "b");
    server.join().unwrap();
}

#[test]
fn sync_lesson_no_wait_and_failed_timetable_return_outcomes() {
    let dir = Dir::new();
    dir.seed();
    let server = mock_bridge(
        &dir,
        vec![
            (
                "POST /api/lessons/l/materials",
                200,
                json!({"id":"j","status":"queued"}),
            ),
            (
                "POST /api/timetable/sync",
                200,
                json!({"id":"t","status":"failed","message":"同步失败"}),
            ),
        ],
    );
    let result = dir.json(&["sync", "lesson", "l", "--no-wait"], 0);
    assert_eq!(result["waited"], false);
    assert_eq!(result["job_id"], "j");
    let failed = dir.json(&["sync", "timetable", "--timeout", "600"], 0);
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["job_id"], "t");
    assert_eq!(failed["message"], "同步失败");
    server.join().unwrap();
}

#[test]
fn sync_help_validation_and_bridge_errors() {
    let dir = Dir::new();
    let help = dir.run(&["sync", "--help"], 0);
    for usage in [
        "courses",
        "timetable",
        "course <COURSE> [--materials]",
        "lesson <LESSON_ID>",
        "--timeout",
        "--no-wait",
    ] {
        assert!(help.contains(usage));
    }
    for invalid in ["0", "601", "abc"] {
        dir.json(&["sync", "courses", "--timeout", invalid], 2);
    }
    dir.json(&["sync", "courses", "--materials"], 2);
    dir.seed();
    dir.json(&["sync", "lesson", "unknown"], 5);
    assert_eq!(
        dir.json(&["sync", "courses"], 6)["error"]["code"],
        "app_not_running"
    );
    for (status, exit, code) in [
        (401, 4, "login_required"),
        (403, 6, "auth_rejected"),
        (500, 1, "bridge_error"),
    ] {
        let server = mock_bridge(&dir, vec![("POST /api/sync", status, json!({}))]);
        assert_eq!(dir.json(&["sync", "courses"], exit)["error"]["code"], code);
        server.join().unwrap();
    }
}
