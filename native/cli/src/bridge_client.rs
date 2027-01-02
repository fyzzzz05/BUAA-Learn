//! Synchronous desktop delegation. Never follow redirects or consult proxy settings.
use buaa_core::workspace::{self, WorkspaceError};
use serde_json::Value;
use std::{
    fmt, fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    thread,
    time::{Duration, Instant},
};

const IO_TIMEOUT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(300);

#[derive(Debug)]
pub enum BridgeError {
    Workspace(WorkspaceError),
    AppNotRunning(String),
    LoginRequired(String),
    AuthRejected(String),
    RequestFailed {
        status: u16,
        message: String,
    },
    Timeout {
        job_id: String,
        last_status: String,
        message: String,
    },
    Protocol(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Workspace(e) => e.fmt(f),
            Self::RequestFailed { status, message } => write!(f, "HTTP {status}，{message}"),
            Self::Timeout {
                job_id,
                last_status,
                message,
            } => write!(f, "等待任务 {job_id} 超时（{last_status}）{message}"),
            Self::AppNotRunning(s)
            | Self::LoginRequired(s)
            | Self::AuthRejected(s)
            | Self::Protocol(s) => f.write_str(s),
        }
    }
}
impl std::error::Error for BridgeError {}
impl From<io::Error> for BridgeError {
    fn from(e: io::Error) -> Self {
        Self::Protocol(format!("本地应用通信失败，{e}"))
    }
}

fn unavailable() -> BridgeError {
    BridgeError::AppNotRunning("BUAA Learn 桌面应用未运行，请先打开 BUAA Learn 后重试".into())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SyncOutcome {
    pub action: String,
    pub target: Option<String>,
    pub job_id: String,
    pub status: String,
    pub message: String,
    pub waited: bool,
    pub elapsed_ms: u64,
    pub jobs: Vec<Value>,
}

pub struct BridgeClient {
    port: u16,
    token: String,
}

fn segment(id: &str) -> Result<String, BridgeError> {
    if matches!(id, "" | "." | "..") {
        return Err(BridgeError::Protocol("课程或课次 ID 无效".into()));
    }
    let mut result = String::new();
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            result.push(b as char);
        } else {
            result.push_str(&format!("%{b:02X}"));
        }
    }
    Ok(result)
}

fn field<'a>(job: &'a Value, key: &str) -> Result<&'a str, BridgeError> {
    job[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BridgeError::Protocol(format!("任务缺少 {key}")))
}

fn message(value: &Value) -> Option<&str> {
    ["message", "detail", "error"]
        .iter()
        .find_map(|key| value[*key].as_str().filter(|s| !s.is_empty()))
}

impl BridgeClient {
    pub fn connect(override_dir: Option<&Path>) -> Result<Self, BridgeError> {
        let paths = workspace::resolve_data_paths(override_dir).map_err(BridgeError::Workspace)?;
        Self::from_bridge_file(&paths.bridge_file)
    }

    pub fn from_bridge_file(path: &Path) -> Result<Self, BridgeError> {
        let bytes = fs::read(path).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                unavailable()
            } else {
                e.into()
            }
        })?;
        #[derive(serde::Deserialize)]
        struct Connection {
            port: u16,
            token: String,
        }
        let Connection { port, token } =
            serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        let client = Self { port, token };
        if client.port == 0
            || client.token.is_empty()
            || !client.token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(unavailable());
        }
        Ok(client)
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
        timeout: Duration,
    ) -> Result<Value, BridgeError> {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| {
            if e.kind() == io::ErrorKind::ConnectionRefused {
                unavailable()
            } else {
                e.into()
            }
        })?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let mut request=format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nX-Buaa-Desktop: {}\r\nX-Buaa-Local: 1\r\nConnection: close\r\n",self.token);
        if let Some(body) = body {
            request.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        request.push_str("\r\n");
        request.push_str(body.unwrap_or_default());
        stream.write_all(request.as_bytes())?;
        let (status, bytes) = read_response(BufReader::new(stream))?;
        let value = serde_json::from_slice::<Value>(&bytes);
        let detail = value.as_ref().ok().and_then(message);
        match status {
            200..=299 => {
                value.map_err(|_| BridgeError::Protocol("本地应用返回了无效的 JSON".into()))
            }
            401 => Err(BridgeError::LoginRequired(
                detail
                    .unwrap_or("学校登录已过期，请在 BUAA Learn 中重新登录")
                    .into(),
            )),
            403 => Err(BridgeError::AuthRejected(
                "本地应用会话已失效，请确认 BUAA Learn 正在运行后重试".into(),
            )),
            _ => Err(BridgeError::RequestFailed {
                status,
                message: detail.unwrap_or("本地应用请求失败").into(),
            }),
        }
    }

    pub(crate) fn study_memory(&self, append: Option<&Value>) -> Result<Value, BridgeError> {
        let body = append.map(Value::to_string);
        self.request(
            if body.is_some() { "POST" } else { "GET" },
            "/api/study-memory/shared",
            body.as_deref(),
            IO_TIMEOUT,
        )
    }
    pub fn sync_courses(&self, wait: bool, timeout_secs: u64) -> Result<SyncOutcome, BridgeError> {
        self.sync("courses", None, "/api/sync", None, wait, timeout_secs)
    }
    pub fn sync_timetable(
        &self,
        wait: bool,
        timeout_secs: u64,
    ) -> Result<SyncOutcome, BridgeError> {
        self.sync(
            "timetable",
            None,
            "/api/timetable/sync",
            None,
            wait,
            timeout_secs,
        )
    }
    pub fn sync_lesson(
        &self,
        lesson_id: &str,
        wait: bool,
        timeout_secs: u64,
    ) -> Result<SyncOutcome, BridgeError> {
        self.sync(
            "lesson",
            Some(lesson_id),
            &format!("/api/lessons/{}/materials", segment(lesson_id)?),
            None,
            wait,
            timeout_secs,
        )
    }
    pub fn sync_course(
        &self,
        course_id: &str,
        include_materials: bool,
        wait: bool,
        timeout_secs: u64,
    ) -> Result<SyncOutcome, BridgeError> {
        let base = format!("/api/courses/{}", segment(course_id)?);
        let batch = include_materials.then(|| format!("{base}/batch-fetch"));
        self.sync(
            "course",
            Some(course_id),
            &format!("{base}/sync"),
            batch.as_deref(),
            wait,
            timeout_secs,
        )
    }

    fn sync(
        &self,
        action: &str,
        target: Option<&str>,
        path: &str,
        batch: Option<&str>,
        wait: bool,
        timeout_secs: u64,
    ) -> Result<SyncOutcome, BridgeError> {
        let start = Instant::now();
        let budget = Duration::from_secs(timeout_secs);
        let mut jobs = Vec::new();
        let mut job = self.request("POST", path, None, IO_TIMEOUT)?;
        if wait || batch.is_some() {
            job = self.poll(job, start, budget)?;
        }
        if let Some(batch) = batch {
            if job["status"] == "completed" {
                let remaining = budget.saturating_sub(start.elapsed());
                if remaining.is_zero() {
                    return Err(timeout_error(&job));
                }
                jobs.push(job);
                job = self.request(
                    "POST",
                    batch,
                    Some(r#"{"scope":"all"}"#),
                    remaining.min(IO_TIMEOUT),
                )?;
                if wait {
                    job = self.poll(job, start, budget)?;
                }
            }
        }
        let job_id = field(&job, "id")?.to_owned();
        let status = field(&job, "status")?.to_owned();
        let message = message(&job).unwrap_or_default().to_owned();
        jobs.push(job);
        Ok(SyncOutcome {
            action: action.into(),
            target: target.map(String::from),
            job_id,
            status,
            message,
            waited: wait,
            elapsed_ms: start.elapsed().as_millis() as u64,
            jobs,
        })
    }

    pub fn poll_job(&self, job_id: &str, timeout_secs: u64) -> Result<Value, BridgeError> {
        self.poll(
            serde_json::json!({"id":job_id,"status":"queued"}),
            Instant::now(),
            Duration::from_secs(timeout_secs),
        )
    }

    fn poll(&self, mut job: Value, start: Instant, budget: Duration) -> Result<Value, BridgeError> {
        let id = field(&job, "id")?.to_owned();
        let remaining = || budget.saturating_sub(start.elapsed());
        loop {
            match field(&job, "status")? {
                "completed" | "failed" => return Ok(job),
                "running" | "queued" => (),
                _ => return Err(BridgeError::Protocol("未知任务状态".into())),
            }
            let time = remaining();
            if time.is_zero() {
                return Err(timeout_error(&job));
            }
            let mut response = self
                .request("GET", "/api/jobs", None, time.min(IO_TIMEOUT))
                .map_err(|e| {
                    if remaining().is_zero() {
                        timeout_error(&job)
                    } else {
                        e
                    }
                })?;
            let jobs = response["jobs"]
                .as_array_mut()
                .ok_or_else(|| BridgeError::Protocol("缺少任务列表".into()))?;
            if let Some(current) = jobs.iter_mut().find(|v| v["id"] == id) {
                job = current.take();
                if matches!(job["status"].as_str(), Some("completed" | "failed")) {
                    return Ok(job);
                }
            }
            thread::sleep(POLL_INTERVAL.min(remaining()));
        }
    }
}

fn timeout_error(job: &Value) -> BridgeError {
    BridgeError::Timeout {
        job_id: job["id"].as_str().unwrap_or_default().into(),
        last_status: job["status"].as_str().unwrap_or_default().into(),
        message: message(job).unwrap_or_default().into(),
    }
}

fn malformed() -> BridgeError {
    BridgeError::Protocol("本地应用返回了无效的 HTTP 响应".into())
}

fn line(reader: &mut impl BufRead) -> Result<String, BridgeError> {
    let mut line = String::new();
    reader.take(8192).read_line(&mut line)?;
    if !line.ends_with("\r\n") {
        return Err(malformed());
    }
    line.truncate(line.len() - 2);
    Ok(line)
}

fn read_response(mut reader: impl BufRead) -> Result<(u16, Vec<u8>), BridgeError> {
    // Bound the entire reply, including chunk metadata, even for a stale port.
    let mut reader = reader.by_ref().take(32 * 1024 * 1024);
    let first = line(&mut reader)?;
    let mut parts = first.split_ascii_whitespace();
    if !matches!(parts.next(), Some("HTTP/1.1" | "HTTP/1.0")) {
        return Err(malformed());
    }
    let status = parts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|v| (100..600).contains(v))
        .ok_or_else(malformed)?;
    let mut length = None;
    let mut chunked = false;
    loop {
        let header = line(&mut reader)?;
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').ok_or_else(malformed)?;
        if name.eq_ignore_ascii_case("transfer-encoding") {
            if !value.trim().eq_ignore_ascii_case("chunked") {
                return Err(malformed());
            }
            chunked = true;
        } else if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() {
                return Err(malformed());
            }
            length = Some(value.trim().parse::<u64>().map_err(|_| malformed())?);
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            let size = line(&mut reader)?;
            let size = u64::from_str_radix(size.split(';').next().unwrap_or_default().trim(), 16)
                .map_err(|_| malformed())?;
            if size == 0 {
                while !line(&mut reader)?.is_empty() {}
                break;
            }
            if io::copy(&mut reader.by_ref().take(size), &mut body)? != size
                || !line(&mut reader)?.is_empty()
            {
                return Err(malformed());
            }
        }
    } else if let Some(size) = length {
        if io::copy(&mut reader.take(size), &mut body)? != size {
            return Err(malformed());
        }
    } else {
        reader.read_to_end(&mut body)?;
        if reader.limit() == 0 {
            return Err(malformed());
        }
    }
    Ok((status, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn server(
        steps: Vec<(&'static str, u16, &'static str)>,
    ) -> (BridgeClient, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            for (expected, status, body) in steps {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut input = BufReader::new(&socket);
                assert_eq!(line(&mut input).unwrap(), format!("{expected} HTTP/1.1"));
                let mut headers = Vec::new();
                loop {
                    let h = line(&mut input).unwrap();
                    if h.is_empty() {
                        break;
                    }
                    headers.push(h);
                }
                for h in [
                    "X-Buaa-Local: 1",
                    "X-Buaa-Desktop: test",
                    "Connection: close",
                    &format!("Host: 127.0.0.1:{port}"),
                ] {
                    assert!(headers.iter().any(|v| v == h));
                }
                if expected.ends_with("/batch-fetch") {
                    let data = br#"{"scope":"all"}"#;
                    assert!(headers.contains(&format!("Content-Length: {}", data.len())));
                    assert!(headers.contains(&"Content-Type: application/json".to_string()));
                    let mut sent = [0; 15];
                    input.read_exact(&mut sent).unwrap();
                    assert_eq!(&sent, data);
                }
                if expected == "GET /api/jobs" {
                    write!(socket,"HTTP/1.1 {status} OK\r\ntRaNsFeR-EnCoDiNg: Chunked\r\n\r\n1\r\n{}\r\n{:x};x=y\r\n{}\r\n0\r\nX-End: yes\r\n\r\n",&body[..1],body.len()-1,&body[1..]).unwrap();
                } else {
                    write!(
                        socket,
                        "HTTP/1.1 {status} OK\r\ncontent-length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                }
            }
        });
        (
            BridgeClient {
                port,
                token: "test".into(),
            },
            handle,
        )
    }

    #[test]
    fn bridge_discovery_and_stale_port() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let dir = std::env::temp_dir().join(format!("bridge-{}-{port}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join(workspace::BRIDGE_FILENAME);
        assert!(matches!(
            BridgeClient::connect(Some(&dir)),
            Err(BridgeError::AppNotRunning(_))
        ));
        fs::write(&path, r#"{"port":123,"token":"a\r\nb"}"#).unwrap();
        assert!(matches!(
            BridgeClient::from_bridge_file(&path),
            Err(BridgeError::AppNotRunning(_))
        ));
        fs::write(
            &path,
            serde_json::json!({"port":port,"token":"test","pid":1}).to_string(),
        )
        .unwrap();
        let client = BridgeClient::connect(Some(&dir)).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
        drop(listener);
        assert!(matches!(
            client.sync_courses(false, 1),
            Err(BridgeError::AppNotRunning(_))
        ));
    }

    #[test]
    fn status_errors() {
        let (client, handle) = server(vec![
            ("POST /api/sync", 401, r#"{"detail":"登录失效"}"#),
            ("POST /api/timetable/sync", 403, ""),
            ("POST /api/sync", 500, r#"{"message":"错误"}"#),
        ]);
        assert!(
            matches!(client.sync_courses(false,1),Err(BridgeError::LoginRequired(s)) if s=="登录失效")
        );
        assert!(matches!(
            client.sync_timetable(false, 1),
            Err(BridgeError::AuthRejected(_))
        ));
        assert!(matches!(
            client.sync_courses(false, 1),
            Err(BridgeError::RequestFailed { status: 500, .. })
        ));
        handle.join().unwrap();
    }

    const QUEUED: &str = r#"{"id":"a","status":"queued"}"#;
    const COMPLETE: &str = r#"{"jobs":[{"id":"a","status":"completed"}]}"#;
    #[test]
    fn course_stages_share_a_deadline() {
        let (client, handle) = server(vec![
            ("POST /api/courses/c%2Fd/sync", 202, QUEUED),
            (
                "GET /api/jobs",
                200,
                r#"{"jobs":[{"id":"b","status":"failed"},{"id":"a","status":"running"}]}"#,
            ),
            ("GET /api/jobs", 200, COMPLETE),
            (
                "POST /api/courses/c%2Fd/batch-fetch",
                202,
                r#"{"id":"b","status":"queued"}"#,
            ),
            (
                "GET /api/jobs",
                200,
                r#"{"jobs":[{"id":"b","status":"completed","message":"完成"}]}"#,
            ),
        ]);
        let result = client.sync_course("c/d", true, true, 5).unwrap();
        assert_eq!(result.jobs.len(), 2);
        assert_eq!(result.jobs[0]["status"], "completed");
        assert_eq!(result.job_id, "b");
        assert_eq!(result.status, "completed");
        assert_eq!(result.message, "完成");
        handle.join().unwrap();
    }

    #[test]
    fn failed_catalogue_skips_materials_even_in_no_wait_mode() {
        let (client, handle) = server(vec![
            ("POST /api/courses/c/sync", 202, QUEUED),
            (
                "GET /api/jobs",
                200,
                r#"{"jobs":[{"id":"a","status":"failed","message":"课程不存在"}]}"#,
            ),
        ]);
        let result = client.sync_course("c", true, false, 2).unwrap();
        assert_eq!(result.status, "failed");
        assert_eq!(result.message, "课程不存在");
        handle.join().unwrap();
    }

    #[test]
    fn no_wait_still_finishes_catalogue_before_submitting_materials() {
        let (client, handle) = server(vec![
            ("POST /api/courses/c/sync", 202, QUEUED),
            ("GET /api/jobs", 200, COMPLETE),
            (
                "POST /api/courses/c/batch-fetch",
                202,
                r#"{"id":"b","status":"queued"}"#,
            ),
        ]);
        let result = client.sync_course("c", true, false, 2).unwrap();
        assert_eq!(result.jobs.len(), 2);
        assert_eq!(result.jobs[0]["status"], "completed");
        assert_eq!(result.status, "queued");
        assert!(!result.waited);
        handle.join().unwrap();
    }

    #[test]
    fn timeout_preserves_job() {
        let (client, handle) = server(vec![("POST /api/lessons/l/materials", 202, QUEUED)]);
        assert!(
            matches!(client.sync_lesson("l",true,0),Err(BridgeError::Timeout{job_id,last_status,..}) if job_id=="a" && last_status=="queued")
        );
        handle.join().unwrap();
    }

    #[test]
    fn eof_and_truncation() {
        assert_eq!(
            read_response(&b"HTTP/1.1 200 OK\r\n\r\n{}"[..]).unwrap().1,
            b"{}"
        );
        assert!(read_response(&b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n{}"[..]).is_err());
    }
}
