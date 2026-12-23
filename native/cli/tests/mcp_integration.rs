use base64::{engine::general_purpose::STANDARD, Engine};
use buaa_core::{
    store::{RecordKind::*, Store},
    workspace::DB_FILENAME,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const BIN: &str = env!("CARGO_BIN_EXE_buaa-learn-cli");

struct Client {
    dir: PathBuf,
    child: Child,
    stdout: BufReader<ChildStdout>,
    id: u64,
}

impl Client {
    fn start() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "buaa-mcp-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let mut child = Command::new(BIN)
            .args(["mcp", "--data-dir"])
            .arg(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            dir,
            child,
            stdout,
            id: 0,
        }
    }
    fn seed(&self) -> Store {
        let mut db = Store::open(&self.dir.join(DB_FILENAME)).unwrap();
        db.set_setting("profile", &json!({"owner":"alice","cookie":"SECRET"}))
            .unwrap();
        for (kind, key, value) in [
            (
                Course,
                "c",
                json!({"id":"c","name":"数学","semester":"term"}),
            ),
            (
                Lesson,
                "l",
                json!({"id":"l","course_id":"c","title":"矩阵","date":"2026-03-08"}),
            ),
            (
                Lesson,
                "u",
                json!({"id":"u","course_id":"c","date":"2026-03-09"}),
            ),
            (
                Material,
                "l",
                json!({"segments":[{"text":"线性代数","start":1,"end":3}],"slides":[{"start":1,"url":"https://a"}],"platform_summary":{"overview":"矩阵运算"}}),
            ),
            (Meta, "semester", json!({"id":"2025-20262"})),
            (
                Meta,
                "schedule",
                json!({"semester":"2025-20262","rows":[{"date":"2026-03-08","time":"08:00-09:00"}]}),
            ),
            (
                Task,
                "t",
                json!({"id":"t","course_id":"c","confirmed":true}),
            ),
            (
                Meta,
                "pack_artifact:p",
                json!({"artifact_id":"p","course_id":"c","filename":"数学.pdf"}),
            ),
        ] {
            db.put("alice", kind, key, &value).unwrap();
        }
        db.put("bob", Course, "b", &json!({"id":"b","name":"SECRET"}))
            .unwrap();
        db.put(
            "bob",
            Material,
            "u",
            &json!({"segments":[{"text":"SECRET"}]}),
        )
        .unwrap();
        db
    }
    fn send(&mut self, line: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
    }
    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        assert!(line.ends_with('\n') && !line.contains("SECRET"), "{line}");
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["jsonrpc"], "2.0");
        assert_ne!(
            response.get("result").is_some(),
            response.get("error").is_some()
        );
        response
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(
            &json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}).to_string(),
        );
        let response = self.read();
        assert_eq!(response["id"], self.id);
        response
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name":name,"arguments":args}))["result"].take()
    }
    fn data(&mut self, name: &str, args: Value) -> Value {
        let result = self.call(name, args);
        assert_eq!(result["isError"], false, "{result}");
        assert_eq!(result["content"][0]["type"], "text");
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, result["structuredContent"]);
        text
    }
    fn failure(&mut self, name: &str, args: Value, code: &str) {
        let result = self.call(name, args);
        assert_eq!(result["isError"], true, "{result}");
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(code),
            "{result}"
        );
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.child.stdin.take();
        let status = self.child.wait().unwrap();
        fs::remove_dir_all(&self.dir).unwrap();
        if !std::thread::panicking() {
            assert!(status.success());
            assert!(self.stdout.fill_buf().unwrap().is_empty());
        }
    }
}

#[test]
fn handshake_notifications_and_catalog() {
    let mut client = Client::start();
    for (version, expected) in [
        ("2024-11-05", "2024-11-05"),
        ("2025-03-26", "2025-03-26"),
        ("future", "2025-03-26"),
    ] {
        let init = client.rpc("initialize", json!({"protocolVersion":version}));
        assert_eq!(init["result"]["protocolVersion"], expected);
        assert_eq!(
            init["result"]["capabilities"]["tools"]["listChanged"],
            false
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "buaa-learn");
    }
    client.send("");
    for method in [
        "notifications/initialized",
        "notifications/cancelled",
        "unknown",
    ] {
        client.send(&json!({"jsonrpc":"2.0","method":method}).to_string());
    }
    assert_eq!(client.rpc("ping", json!({}))["result"], json!({}));
    let list = client.rpc("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 11);
    for (name, required) in [
        ("get_status", json!([])),
        ("get_today", json!([])),
        ("get_timetable", json!([])),
        ("list_courses", json!([])),
        ("list_lessons", json!(["course_id"])),
        ("search_materials", json!(["query"])),
        ("get_lesson_brief", json!(["lesson_id"])),
        ("get_transcript_window", json!(["lesson_id"])),
        ("get_ppt_at", json!(["lesson_id", "seconds"])),
        ("get_deadlines", json!([])),
        ("list_library_files", json!([])),
    ] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(
            tool["annotations"],
            json!({"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false})
        );
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["required"], required);
        assert!(schema["properties"].is_object());
        for key in required.as_array().unwrap() {
            assert!(schema["properties"][key.as_str().unwrap()]["type"].is_string());
        }
    }
}

#[test]
fn reads_all_tools_for_active_account() {
    let mut c = Client::start();
    let _db = c.seed();
    assert_eq!(c.data("get_status", json!({}))["owner"], "alice");
    assert_eq!(
        c.data("get_today", json!({"now":"2026-03-08T00:30:00Z"}))["today_classes"][0]["status"],
        "ongoing"
    );
    assert_eq!(
        c.data("get_timetable", json!({"week":1}))["rows"][0]["date"],
        "2026-03-08"
    );
    assert_eq!(
        c.data("list_courses", json!({}))["courses"][0]["name"],
        "数学"
    );
    assert_eq!(
        c.data("list_lessons", json!({"course_id":"c"}))["lessons"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        c.data(
            "search_materials",
            json!({"query":"线性代数","material_type":"transcript"})
        )["hits"][0]["lesson_id"],
        "l"
    );
    let lesson = json!({"lesson_id":"l"});
    assert_eq!(
        c.data("get_lesson_brief", lesson.clone())["platform_summary"]["overview"],
        "矩阵运算"
    );
    assert_eq!(
        c.data("get_transcript_window", lesson)["segments"][0]["text"],
        "线性代数"
    );
    assert_eq!(
        c.data("get_ppt_at", json!({"lesson_id":"l","seconds":2}))["pages"][0]["url"],
        "https://a"
    );
    assert_eq!(c.data("get_deadlines", json!({}))["tasks"][0]["id"], "t");
    assert_eq!(
        c.data("list_library_files", json!({}))["files"][0]["filename"],
        "数学.pdf"
    );
    assert_eq!(
        c.data("get_lesson_brief", json!({"lesson_id":"u"}))["materials_ready"],
        false
    );
    c.failure("list_lessons", json!({"course_id":"b"}), "COURSE_NOT_FOUND");
}

#[test]
fn observes_commits_and_profile_changes() {
    let mut c = Client::start();
    let mut db = c.seed();
    assert_eq!(
        c.data("list_courses", json!({}))["courses"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    db.put("alice", Course, "new", &json!({"id":"new","name":"物理"}))
        .unwrap();
    db.put("alice", Lesson, "n", &json!({"id":"n","course_id":"new"}))
        .unwrap();
    let data = c.data("list_courses", json!({}));
    assert!(data["courses"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["id"] == "new"));
    assert_eq!(
        c.data("list_lessons", json!({"course_id":"new"}))["lessons"][0]["id"],
        "n"
    );
    db.set_setting("profile", &json!({})).unwrap();
    c.failure("get_status", json!({}), "NO_ACTIVE_ACCOUNT");
}

#[test]
fn images_are_opt_in_and_bounded() {
    let mut c = Client::start();
    let _db = c.seed();
    let dir = c.dir.join("slide-cache/alice");
    fs::create_dir_all(&dir).unwrap();
    // SHA-256 of https://a
    let path = dir.join("44f833239a3830c06cd05a0469cc989dd02c561f2fd1be7c5379b74ccfa78ad6");
    let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    fs::write(&path, STANDARD.decode(png).unwrap()).unwrap();
    let mut args = json!({"lesson_id":"l","seconds":2});
    let plain = c.call("get_ppt_at", args.clone());
    assert_eq!(plain["content"].as_array().unwrap().len(), 1);
    args["include_image"] = json!(true);
    let img = c.call("get_ppt_at", args.clone());
    assert_eq!(
        img["content"][1],
        json!({"type":"image","mimeType":"image/png","data":png})
    );
    for bytes in [vec![0; 512 * 1024 + 1], b"invalid".to_vec()] {
        fs::write(&path, bytes).unwrap();
        let result = c.call("get_ppt_at", args.clone());
        assert_eq!(result["content"].as_array().unwrap().len(), 1);
        assert!(result["structuredContent"]["pages"][0]["image_omitted_reason"].is_string());
    }
}

#[test]
fn recoverable_protocol_and_business_errors() {
    let mut c = Client::start();
    for (line, code) in [("{", -32700), ("[]", -32600), ("{}", -32600)] {
        c.send(line);
        assert_eq!(c.read()["error"]["code"], code);
    }
    assert_eq!(c.rpc("unknown", json!({}))["error"]["code"], -32601);
    assert_eq!(
        c.rpc("tools/call", json!({"name":"unknown"}))["error"]["code"],
        -32602
    );
    c.failure("get_status", json!({}), "DB_NOT_INITIALIZED");
    assert!(!c.dir.join(DB_FILENAME).exists());
    let _db = c.seed();
    c.failure(
        "get_lesson_brief",
        json!({"lesson_id":"missing"}),
        "LESSON_NOT_FOUND",
    );
    for (name, args) in [
        ("get_ppt_at", json!({"lesson_id":"l","seconds":-1})),
        ("list_lessons", json!({})),
        ("get_today", json!({"now":"wrong"})),
        ("search_materials", json!({"query":"a","limit":101})),
        (
            "search_materials",
            json!({"query":"a","material_type":"bad"}),
        ),
        ("get_deadlines", json!({"include_done":"true"})),
    ] {
        c.failure(name, args, "INVALID_ARGUMENT");
    }
    assert_eq!(c.rpc("ping", json!({}))["result"], json!({}));
}

#[test]
fn local_directory_overrides_global_and_help_keeps_stdout_clean() {
    for flag in ["-h", "--help"] {
        let output = Command::new(BIN).args(["mcp", flag]).output().unwrap();
        assert!(output.status.success() && output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--data-dir"));
    }
    let c = Client::start();
    let _db = c.seed();
    let mut child = Command::new(BIN)
        .arg("--data-dir")
        .arg(c.dir.join("unused"))
        .arg("mcp")
        .arg(format!("--data-dir={}", c.dir.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request =
        json!({"jsonrpc":"2.0","id":"status","method":"tools/call","params":{"name":"get_status"}});
    writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["id"], "status");
    assert_eq!(response["result"]["structuredContent"]["owner"], "alice");
}
