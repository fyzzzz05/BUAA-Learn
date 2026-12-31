//! Synchronous school transport. Construct and use on a blocking worker.
use buaa_core::network::{Method, NetworkError, Request, Response, Transport};
use reqwest::{blocking::Client, redirect::Policy};
use std::time::Duration;

pub struct ReqwestTransport {
    client: Client,
}

impl ReqwestTransport {
    pub fn new() -> Result<Self, NetworkError> {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| NetworkError::Transport)?;
        Ok(Self { client })
    }
}

impl Transport for ReqwestTransport {
    fn send(&self, request: &Request) -> Result<Response, NetworkError> {
        let mut outgoing = match request.method {
            Method::Get => self.client.get(&request.url),
            Method::Post => self.client.post(&request.url),
        };
        for (name, value) in &request.headers {
            outgoing = outgoing.header(name, value);
        }
        if let Some(body) = &request.body {
            outgoing = outgoing.json(body);
        }
        let response = outgoing.send().map_err(|_| NetworkError::Transport)?;
        if response.status().is_redirection() {
            if request
                .headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("Authorization"))
                && response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| response.url().join(v).ok())
                    .is_some_and(|url| crate::sso::valid_entry(&url) && login_url(&url))
            {
                return Err(NetworkError::RecordingAuth);
            }
            return Err(NetworkError::Transport);
        }
        Ok(Response {
            status: response.status().as_u16(),
            body: response.text().map_err(|_| NetworkError::Transport)?,
        })
    }
}

pub trait SchoolTransport: Transport + Send {
    fn recording_id(&self, entry: url::Url) -> Result<String, NetworkError>;
}
fn find_id(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Object(m) => match m.get("course_id") {
            Some(serde_json::Value::String(s)) if valid_course_id(s) => Some(s.clone()),
            Some(serde_json::Value::Number(n)) if n.as_u64().is_some_and(|n| n > 0) => {
                Some(n.to_string())
            }
            _ => m.values().find_map(find_id),
        },
        serde_json::Value::Array(a) => a.iter().find_map(find_id),
        _ => None,
    }
}
pub(crate) fn valid_course_id(id: &str) -> bool {
    !id.is_empty()
        && id != "0"
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn login_url(url: &url::Url) -> bool {
    matches!(url.path().trim_end_matches('/'), "/login" | "/cas/login")
}

fn entry_body(raw: &str, status: u16) -> Result<String, NetworkError> {
    use buaa_core::network::{
        check_recording_response, record_school_diagnostic, recording_login_page,
        summarize_json_shape, summarize_raw_shape,
    };
    use NetworkError::*;
    let endpoint = "recording-entry";
    let unavailable = |s: &str| {
        [
            "未开通录播",
            "未开通课堂录播",
            "未开通课程录播",
            "暂无录播",
            "没有开通录播",
        ]
        .iter()
        .any(|m| s.contains(m))
    };
    if let Ok(body) = serde_json::from_str::<serde_json::Value>(raw) {
        match check_recording_response(&body, endpoint) {
            Err(ApiBusinessError {
                code,
                detail: Some(ref text),
                ..
            }) if unavailable(text) => {
                record_school_diagnostic(
                    endpoint,
                    Some(status),
                    code,
                    "no_recording_entry",
                    summarize_json_shape(&body),
                    Some(text),
                );
                return Err(NoRecordingEntry);
            }
            Err(err) => {
                let (code, kind, detail) = match &err {
                    RecordingAuth => (None, "auth", None),
                    ApiBusinessError { code, detail, .. } => (*code, "business", detail.as_deref()),
                    ParseError { stage, .. } => (None, "parse", Some(*stage)),
                    _ => (None, "invalid", None),
                };
                record_school_diagnostic(
                    endpoint,
                    Some(status),
                    code,
                    kind,
                    summarize_json_shape(&body),
                    detail,
                );
                return Err(err);
            }
            Ok(()) => {}
        }
        return find_id(&body).ok_or_else(|| {
            if ["msg", "message", "errMsg"]
                .iter()
                .any(|k| body[*k].as_str().is_some_and(unavailable))
            {
                record_school_diagnostic(
                    endpoint,
                    Some(status),
                    None,
                    "no_recording_entry",
                    summarize_json_shape(&body),
                    Some("这门课程未开通课堂录播"),
                );
                NoRecordingEntry
            } else {
                record_school_diagnostic(
                    endpoint,
                    Some(status),
                    None,
                    "parse",
                    summarize_json_shape(&body),
                    Some("录播入口缺少课程标识"),
                );
                ParseError {
                    endpoint,
                    stage: "录播入口缺少课程标识",
                }
            }
        });
    }
    if recording_login_page(raw) {
        record_school_diagnostic(
            endpoint,
            Some(status),
            None,
            "auth",
            summarize_raw_shape(raw),
            Some("录播入口返回登录页"),
        );
        return Err(RecordingAuth);
    }
    if unavailable(raw) {
        record_school_diagnostic(
            endpoint,
            Some(status),
            None,
            "no_recording_entry",
            summarize_raw_shape(raw),
            Some("这门课程未开通课堂录播"),
        );
        return Err(NoRecordingEntry);
    }
    // Read only literal numeric identifiers, never execute scripts or follow embedded URLs.
    static ID: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"["']course_id["']\s*:\s*["']?([1-9][0-9]{0,18})["']?\s*[,}]"#).unwrap()
    });
    if raw.trim_start().starts_with('<') {
        let mut ids = ID.captures_iter(raw);
        if let Some(first) = ids.next() {
            if ids.all(|v| v[1] == first[1]) {
                return Ok(first[1].into());
            }
        }
    }
    record_school_diagnostic(
        endpoint,
        Some(status),
        None,
        "non_json",
        summarize_raw_shape(raw),
        None,
    );
    Err(NonJsonResponse { endpoint, status })
}
impl SchoolTransport for ReqwestTransport {
    fn recording_id(&self, mut entry: url::Url) -> Result<String, NetworkError> {
        use buaa_core::network::record_school_diagnostic;
        use NetworkError::{NonJsonResponse, ParseError, RecordingAuth, Transport};
        for _ in 0..10 {
            if !crate::sso::valid_entry(&entry) {
                record_school_diagnostic(
                    "recording-entry",
                    None,
                    None,
                    "parse",
                    "redirect_host".into(),
                    Some("录播跳转地址不受信任"),
                );
                return Err(ParseError {
                    endpoint: "recording-entry",
                    stage: "录播跳转地址不受信任",
                });
            }
            if login_url(&entry) {
                record_school_diagnostic(
                    "recording-entry",
                    None,
                    None,
                    "auth",
                    "redirect_login".into(),
                    Some("录播跳转至登录页"),
                );
                return Err(RecordingAuth);
            }
            if let Some((_, id)) = entry
                .query_pairs()
                .find(|(k, v)| k == "course_id" && valid_course_id(v))
            {
                return Ok(id.into_owned());
            }
            let r = self.client.get(entry.clone()).send().map_err(|_| {
                record_school_diagnostic(
                    "recording-entry",
                    None,
                    None,
                    "transport",
                    "transport_error".into(),
                    None,
                );
                Transport
            })?;
            let status = r.status().as_u16();
            if matches!(status, 401 | 403 | 419 | 440) {
                record_school_diagnostic(
                    "recording-entry",
                    Some(status),
                    None,
                    "auth",
                    "http_auth".into(),
                    None,
                );
                return Err(RecordingAuth);
            }
            if status >= 500 {
                record_school_diagnostic(
                    "recording-entry",
                    Some(status),
                    None,
                    "transport",
                    "http_5xx".into(),
                    None,
                );
                return Err(Transport);
            }
            if !r.status().is_redirection() {
                if !r.status().is_success() {
                    record_school_diagnostic(
                        "recording-entry",
                        Some(status),
                        None,
                        "non_json",
                        "http_error".into(),
                        None,
                    );
                    return Err(NonJsonResponse {
                        endpoint: "recording-entry",
                        status,
                    });
                }
                return entry_body(&r.text().map_err(|_| Transport)?, status);
            }
            let next = entry
                .join(
                    r.headers()
                        .get("location")
                        .and_then(|s| s.to_str().ok())
                        .ok_or_else(|| {
                            record_school_diagnostic(
                                "recording-entry",
                                Some(status),
                                None,
                                "parse",
                                "redirect_missing_location".into(),
                                Some("录播入口缺少跳转地址"),
                            );
                            ParseError {
                                endpoint: "recording-entry",
                                stage: "录播入口缺少跳转地址",
                            }
                        })?,
                )
                .map_err(|_| {
                    record_school_diagnostic(
                        "recording-entry",
                        Some(status),
                        None,
                        "parse",
                        "redirect_bad_location".into(),
                        Some("录播入口跳转地址格式异常"),
                    );
                    ParseError {
                        endpoint: "recording-entry",
                        stage: "录播入口跳转地址格式异常",
                    }
                })?;
            entry = crate::sso::upgrade_recording_url(&next).unwrap_or(next);
        }
        record_school_diagnostic(
            "recording-entry",
            None,
            None,
            "parse",
            "redirect_limit".into(),
            Some("录播入口重定向次数过多"),
        );
        Err(ParseError {
            endpoint: "recording-entry",
            stage: "录播入口重定向次数过多",
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn sends_get_and_post_json_with_custom_headers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/school", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for method in ["GET", "POST"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut input = BufReader::new(&stream);
                let mut lines = input.by_ref().lines().map(Result::unwrap);
                assert_eq!(lines.next().unwrap(), format!("{method} /school HTTP/1.1"));
                let headers = lines
                    .take_while(|line| !line.is_empty())
                    .map(|s| s.to_ascii_lowercase())
                    .collect::<Vec<_>>();
                assert!(headers.contains(&"x-course: abc".into()));
                if method == "POST" {
                    assert!(headers.contains(&"content-type: application/json".into()));
                    let expected = json!({"name":"课程"}).to_string();
                    let mut body = vec![0; expected.len()];
                    input.read_exact(&mut body).unwrap();
                    assert_eq!(body, expected.as_bytes());
                }
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}",
                    )
                    .unwrap();
            }
        });
        let transport = ReqwestTransport::new().unwrap();
        for method in [Method::Get, Method::Post] {
            let response = transport
                .send(&Request {
                    url: url.clone(),
                    method,
                    headers: vec![("X-Course".into(), "abc".into())],
                    body: (method == Method::Post).then(|| json!({"name":"课程"})),
                })
                .unwrap();
            assert_eq!((response.status, response.body.as_str()), (200, "{}"));
        }
        server.join().unwrap();
    }

    #[test]
    fn rejects_redirect_without_contacting_location() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let destination = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let location = destination.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for line in BufReader::new(&stream).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: http://{location}/\r\nContent-Length: 0\r\n\r\n"
            )
            .unwrap();
        });
        let result = ReqwestTransport::new().unwrap().send(&Request {
            url,
            method: Method::Get,
            headers: vec![],
            body: None,
        });
        assert!(matches!(result, Err(NetworkError::Transport)));
        server.join().unwrap();
        destination.set_nonblocking(true).unwrap();
        assert_eq!(
            destination.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    #[test]
    fn entry_distinguishes_login_unavailable_and_unknown_html() {
        use NetworkError::*;
        assert_eq!(
            entry_body("<form action='/cas/login'>", 200),
            Err(RecordingAuth)
        );
        assert_eq!(
            entry_body("<p>本课程未开通录播</p>", 200),
            Err(NoRecordingEntry)
        );
        assert_eq!(
            entry_body(r#"<script>var data={"course_id":"456"}</script>"#, 200),
            Ok("456".into())
        );
        for raw in [
            "<html>gateway</html>",
            r#"<a href="https://evil.example/?course_id=77">"#,
            r#"<script>[{"course_id":12},{"course_id":34}]</script>"#,
        ] {
            assert!(matches!(entry_body(raw, 200), Err(NonJsonResponse { .. })));
        }
        assert!(matches!(
            entry_body(r#"{"code":5009,"course_id":17}"#, 200),
            Err(ApiBusinessError {
                code: Some(5009),
                ..
            })
        ));
        assert!(matches!(
            entry_body(r#"{"course_id":0}"#, 200),
            Err(ParseError { .. })
        ));
    }
}
