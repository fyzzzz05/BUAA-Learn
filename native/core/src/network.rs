//! Platform-independent school request policy. The host supplies the HTTPS transport.
//! Requests must never follow redirects: a transport must reject all 3xx responses.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex};
use thiserror::Error;

use crate::{
    materials::{self, Segment, Slide},
    Course, Lesson,
};

fn endpoint_action(path: &'static str) -> &'static str {
    match path {
        "/spocnewht/sys/refreshToken" | "refreshToken" => "刷新登录状态",
        "/spocnewht/component/queryXnxq" | "queryXnxq" => "获取学期列表",
        "/spocnewht/jxkj/queryKclb" | "queryKclb" => "获取课程列表",
        "/spocnewht/kc/queryYhSflx" | "queryYhSflx" => "查询课程身份",
        "/spocnewht/lbsp/queryRwhList" | "queryRwhList" => "查询录播教学班",
        "/spocnewht/yun/getHxyTimestampAndSignature2" | "getHxyTimestampAndSignature2" => {
            "获取录播入口"
        }
        "/spocnewht/jxkj/queryRlData" | "queryRlData" => "获取课程表",
        "/courseapi/v2/course/catalogue" | "catalogue" => "加载课次目录",
        "/courseapi/v3/portal-home-setting/get-sub-info" | "get-sub-info" => "获取课次资源",
        "/courseapi/v3/web-socket/search-trans-result" | "search-trans-result" => "获取课堂字幕",
        "/pptnote/v1/schedule/search-ppt" | "search-ppt" => "获取 PPT 截图",
        "/courseapi/v2/intelligent-summary/detail" | "intelligent-summary" => "获取智学摘要",
        "materials" => "处理课堂材料",
        "recording-entry" => "打开录播课程",
        other => other,
    }
}

fn endpoint_label(path: &'static str) -> &'static str {
    match path {
        "/spocnewht/sys/refreshToken" => "refreshToken",
        "/spocnewht/component/queryXnxq" => "queryXnxq",
        "/spocnewht/jxkj/queryKclb" => "queryKclb",
        "/spocnewht/kc/queryYhSflx" => "queryYhSflx",
        "/spocnewht/lbsp/queryRwhList" => "queryRwhList",
        "/spocnewht/yun/getHxyTimestampAndSignature2" => "getHxyTimestampAndSignature2",
        "/spocnewht/jxkj/queryRlData" => "queryRlData",
        "/courseapi/v2/course/catalogue" => "catalogue",
        "/courseapi/v3/portal-home-setting/get-sub-info" => "get-sub-info",
        "/courseapi/v3/web-socket/search-trans-result" => "search-trans-result",
        "/pptnote/v1/schedule/search-ppt" => "search-ppt",
        "/courseapi/v2/intelligent-summary/detail" => "intelligent-summary",
        _ => path,
    }
}

fn format_api_business_error(
    endpoint: &'static str,
    code: &Option<i64>,
    detail: Option<&str>,
) -> String {
    let action = endpoint_action(endpoint);
    match (detail.filter(|s| !s.is_empty()), code) {
        (Some(reason), Some(value)) => format!("{action}失败：{reason}（错误码 {value}）"),
        (Some(reason), None) => format!("{action}失败：{reason}"),
        (None, Some(value)) => format!("{action}失败：学校服务返回错误码 {value}"),
        (None, None) => format!("{action}失败：学校服务返回异常"),
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum NetworkError {
    #[error("无法连接学校网络，请确认已接入校园网或北航 VPN 后重试")]
    Transport,
    #[error("学校登录已过期，请重新登录")]
    LoginRequired,
    #[error("录播授权已过期，请重新登录")]
    RecordingAuth,
    #[error("这门课程未开通课堂录播")]
    NoRecordingEntry,
    #[error(
        "{}失败：学校接口返回了异常页面（HTTP {status}）",
        endpoint_action(endpoint)
    )]
    NonJsonResponse { endpoint: &'static str, status: u16 },
    #[error("{}", format_api_business_error(endpoint, code, detail.as_deref()))]
    ApiBusinessError {
        endpoint: &'static str,
        code: Option<i64>,
        detail: Option<String>,
    },
    #[error("{}失败：{stage}", endpoint_action(endpoint))]
    ParseError {
        endpoint: &'static str,
        stage: &'static str,
    },
    #[error("学校接口返回异常")]
    InvalidResponse,
    #[error("本节暂无课堂材料")]
    MissingMaterials,
}

/// Sanitized school API failure record held in memory only (max 20 entries).
/// Never stores tokens, cookies, signed URLs, student IDs, or raw response bodies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SchoolDiagnosticEvent {
    pub timestamp: String,
    pub endpoint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub business_code: Option<i64>,
    pub error_kind: String,
    pub shape: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

pub const MAX_SCHOOL_DIAGNOSTICS: usize = 20;

#[derive(Default)]
struct DiagnosticRing {
    events: VecDeque<SchoolDiagnosticEvent>,
}

impl DiagnosticRing {
    fn push(&mut self, event: SchoolDiagnosticEvent) {
        if self.events.len() >= MAX_SCHOOL_DIAGNOSTICS {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    fn recent(&self) -> Vec<SchoolDiagnosticEvent> {
        self.events.iter().rev().cloned().collect()
    }

    fn clear(&mut self) {
        self.events.clear();
    }
}

static SCHOOL_DIAGNOSTICS: LazyLock<Mutex<DiagnosticRing>> =
    LazyLock::new(|| Mutex::new(DiagnosticRing::default()));

pub fn redact_diagnostic_text(raw: &str) -> String {
    let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return String::new();
    }
    let lower = normalized.to_ascii_lowercase();
    if ["<html", "<!doctype"].iter().any(|tag| lower.contains(tag)) {
        return "[html]".into();
    }
    let mut out = String::with_capacity(normalized.len());
    for (idx, word) in normalized.split(' ').enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let wlower = word.to_ascii_lowercase();
        let redacted_word = if wlower.contains("http://")
            || wlower.contains("https://")
            || [
                "bearer",
                "token=",
                "signature=",
                "ticket=",
                "cookie=",
                "password=",
                "access_token",
                "sessionid",
            ]
            .iter()
            .any(|k| wlower.contains(k))
            || word.contains('<')
        {
            "[redacted]".to_owned()
        } else {
            redact_identifiers_in_token(word)
        };
        out.push_str(&redacted_word);
    }
    out.chars().take(160).collect()
}

fn redact_identifiers_in_token(token: &str) -> String {
    let mut out = String::with_capacity(token.len());
    let chars: Vec<char> = token.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '-') {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '-'))
            {
                i += 1;
            }
            let run: String = chars[start..i].iter().collect();
            let digit_count = run.chars().filter(|c| c.is_ascii_digit()).count();
            let max_digit_run = run
                .split(|c: char| !c.is_ascii_digit())
                .map(str::len)
                .max()
                .unwrap_or(0);
            if run.len() >= 24 || max_digit_run >= 7 || (digit_count >= 7 && run.len() <= 14) {
                out.push_str("[redacted]");
            } else {
                out.push_str(&run);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn sanitize_diagnostic_detail(raw: &str) -> Option<String> {
    let sanitized = sanitize_school_message(raw)?;
    // Guard against student IDs or long numeric/opaque identifiers slipping through.
    if sanitized
        .split(|c: char| !c.is_ascii_digit())
        .any(|digits| digits.len() >= 7)
    {
        return None;
    }
    if sanitized
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .any(|part| part.len() >= 24)
    {
        return None;
    }
    Some(sanitized)
}

fn safe_key_label(key: &str) -> &str {
    if !key.is_empty()
        && key.len() <= 32
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        key
    } else {
        "<key>"
    }
}

fn summarize_json_node(value: &Value, depth: usize) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(_) => "num".into(),
        Value::String(s) => {
            if s.trim().is_empty() {
                "empty_str".into()
            } else {
                "str".into()
            }
        }
        Value::Array(items) => format!("arr[{}]", items.len()),
        Value::Object(map) => {
            if map.is_empty() {
                return "obj{}".into();
            }
            if depth == 0 {
                return format!("obj[{}]", map.len());
            }
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort_unstable();
            let shown = keys.len().min(8);
            let mut parts = Vec::with_capacity(shown + 1);
            for key in keys.into_iter().take(shown) {
                let label = safe_key_label(key);
                let child = &map[key];
                let child_depth = if matches!(key, "data" | "result" | "content") {
                    depth - 1
                } else {
                    0
                };
                parts.push(format!(
                    "{label}:{}",
                    summarize_json_node(child, child_depth)
                ));
            }
            if map.len() > shown {
                parts.push(format!("+{}", map.len() - shown));
            }
            format!("obj{{{}}}", parts.join(","))
        }
    }
}

pub fn summarize_json_shape(value: &Value) -> String {
    summarize_json_node(value, 2)
}

pub fn summarize_raw_shape(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "empty".into();
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return summarize_json_shape(&value);
    }
    if trimmed.starts_with('<') {
        return format!("html({}B)", raw.len());
    }
    format!("non_json({}B)", raw.len())
}

pub fn record_school_diagnostic(
    endpoint: &str,
    http_status: Option<u16>,
    business_code: Option<i64>,
    error_kind: &str,
    shape: String,
    detail: Option<&str>,
) {
    let event = SchoolDiagnosticEvent {
        timestamp: chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339(),
        endpoint: endpoint.to_owned(),
        http_status,
        business_code,
        error_kind: error_kind.to_owned(),
        shape,
        detail: detail.and_then(sanitize_diagnostic_detail),
    };
    if let Ok(mut guard) = SCHOOL_DIAGNOSTICS.lock() {
        guard.push(event);
    }
}

pub fn recent_school_diagnostics() -> Vec<SchoolDiagnosticEvent> {
    SCHOOL_DIAGNOSTICS
        .lock()
        .map(|guard| guard.recent())
        .unwrap_or_default()
}

pub fn clear_school_diagnostics() {
    if let Ok(mut guard) = SCHOOL_DIAGNOSTICS.lock() {
        guard.clear();
    }
}

fn error_kind_label(error: &NetworkError) -> &'static str {
    match error {
        NetworkError::Transport => "transport",
        NetworkError::LoginRequired | NetworkError::RecordingAuth => "auth",
        NetworkError::NoRecordingEntry => "no_recording_entry",
        NetworkError::NonJsonResponse { .. } => "non_json",
        NetworkError::ApiBusinessError { .. } => "business",
        NetworkError::ParseError { .. } => "parse",
        NetworkError::InvalidResponse => "invalid",
        NetworkError::MissingMaterials => "missing_materials",
    }
}

fn extract_video_url_from_row(row: &Value) -> Option<&str> {
    [
        "preview_url",
        "url",
        "play_url",
        "video_url",
        "file_url",
        "src",
    ]
    .iter()
    .find_map(|key| {
        row.get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

fn push_dropped_origin(dropped: &mut Vec<String>, raw_url: &str) {
    if let Some(origin) = materials::extract_url_origin(raw_url) {
        if !dropped.contains(&origin) && dropped.len() < 4 {
            dropped.push(origin);
        }
    }
}

fn collect_fallback_video_urls<'a>(value: &'a Value, out: &mut Vec<(&'static str, &'a str)>) {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.contains("://") || trimmed.starts_with("//") {
                out.push(("教师", trimmed));
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_fallback_video_urls(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(url) = extract_video_url_from_row(value) {
                let kind = if value.get("type").is_some_and(|v| v == "2" || v == 2) {
                    "PPT"
                } else {
                    "教师"
                };
                out.push((kind, url));
                return;
            }
            for (k, v) in map {
                let kind = if k.to_ascii_lowercase().contains("ppt") {
                    "PPT"
                } else {
                    "教师"
                };
                match v {
                    Value::String(s) => {
                        let trimmed = s.trim();
                        if trimmed.contains("://") || trimmed.starts_with("//") {
                            out.push((kind, trimmed));
                        }
                    }
                    Value::Array(_) | Value::Object(_) => collect_fallback_video_urls(v, out),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn summarize_empty_materials_shape(
    info: &serde_json::Map<String, Value>,
    has_guid: bool,
    video_row_count: usize,
    dropped_video_hosts: &[String],
    ppt_raw_count: usize,
    dropped_ppt_hosts: &[String],
) -> String {
    let mut parts = vec![
        format!("guid={}", if has_guid { "yes" } else { "no" }),
        format!("vrows={video_row_count}"),
        format!("ppt_rows={ppt_raw_count}"),
    ];
    if let Some(content) = info.get("content") {
        parts.push(format!("content={}", summarize_json_node(content, 1)));
    }
    if !dropped_video_hosts.is_empty() {
        parts.push(format!("v_drop=[{}]", dropped_video_hosts.join(",")));
    }
    if !dropped_ppt_hosts.is_empty() {
        parts.push(format!("ppt_drop=[{}]", dropped_ppt_hosts.join(",")));
    }
    parts.join(",")
}

/// Contains sensitive session headers: never format, persist, or log this type.
pub struct Request {
    pub url: String,
    pub method: Method,
    pub headers: Vec<(String, String)>,
    pub body: Option<Value>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}
pub struct Response {
    pub status: u16,
    pub body: String,
}

/// Transports must use TLS verification, reject redirects, and never log headers,
/// bodies or signed URLs. Host methods are synchronous; invoke off the UI thread.
pub trait Transport {
    fn send(&self, request: &Request) -> Result<Response, NetworkError>;
}

fn encoded(value: &str) -> String {
    let mut output = String::new();
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'.' | b'_' | b'~') {
            output.push(*byte as char);
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}
fn endpoint(host: &str, path: &str, params: &[(&str, String)]) -> String {
    let mut result = format!("https://{host}{path}");
    if !params.is_empty() {
        result.push('?');
        result.push_str(
            &params
                .iter()
                .map(|(key, value)| format!("{}={}", encoded(key), encoded(value)))
                .collect::<Vec<_>>()
                .join("&"),
        );
    }
    result
}
fn json_int(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn json_code(body: &Value) -> Option<i64> {
    json_int(body.get("code"))
}

fn recording_status_codes(body: &Value) -> [Option<i64>; 4] {
    let result = body.get("result");
    [
        json_int(body.get("code")),
        json_int(body.get("err")),
        result.and_then(|v| json_int(v.get("code"))),
        result.and_then(|v| json_int(v.get("err"))),
    ]
}

fn recording_business_error(body: &Value) -> Option<Option<i64>> {
    for code in recording_status_codes(body).into_iter().flatten() {
        if !matches!(code, 0 | 200) {
            return Some(Some(code));
        }
    }
    if body.get("success") == Some(&Value::Bool(false)) || body["result"]["success"] == false {
        return Some(None);
    }
    None
}

fn looks_like_recording_auth_error(body: &Value) -> bool {
    let result = body.get("result");
    [
        body.get("msg"),
        body.get("message"),
        body.get("errMsg"),
        result.and_then(|v| v.get("msg")),
        result.and_then(|v| v.get("message")),
        result.and_then(|v| v.get("errMsg")),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .any(|raw| {
        let text = raw.to_ascii_lowercase();
        !text.is_empty()
            && [
                "未登录",
                "请登录",
                "请先登录",
                "重新登录",
                "登录过期",
                "登录已过期",
                "登录状态失效",
                "登录已失效",
                "会话过期",
                "会话已过期",
                "会话失效",
                "鉴权失败",
                "请登陆",
                "未登陆",
                "重新登陆",
                "not logged in",
                "please login",
                "session expired",
                "登录失效",
                "登录超时",
                "认证失败",
                "用户认证失败",
                "身份认证失败",
                "身份认证已过期",
                "认证过期",
                "认证失效",
                "token过期",
                "token已过期",
                "token失效",
                "token无效",
                "token异常",
                "token错误",
                "token expired",
                "invalid token",
                "token 已过期",
                "token is invalid",
                "token has expired",
                "unauth",
                "auth fail",
                "auth error",
                "authorization",
                "not authenticated",
                "授权过期",
                "授权失效",
                "授权失败",
            ]
            .iter()
            .any(|needle| text.contains(needle))
    })
}

fn looks_like_empty_material_result(body: &Value, endpoint: &str) -> bool {
    if matches!(endpoint, "search-trans-result" | "search-ppt")
        && recording_business_error(body) == Some(Some(10002))
        && extract_school_message(body).is_none()
    {
        return true;
    }
    let result = body.get("result");
    [
        body.get("msg"),
        body.get("message"),
        body.get("errMsg"),
        result.and_then(|v| v.get("msg")),
        result.and_then(|v| v.get("message")),
        result.and_then(|v| v.get("errMsg")),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .any(|raw| {
        let text = raw.trim();
        !text.is_empty()
            && [
                "未查询到语音",
                "未查询到数据",
                "未查询到字幕",
                "暂无数据",
                "暂无材料",
                "暂无课堂材料",
                "暂无摘要",
                "暂无字幕",
                "暂无课件",
                "暂无PPT",
                "无语音数据",
                "无字幕",
                "无数据",
                "没有数据",
            ]
            .iter()
            .any(|needle| text.contains(needle))
    })
}

fn sanitize_school_message(raw: &str) -> Option<String> {
    let normalized = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return None;
    }
    let lower = normalized.to_ascii_lowercase();
    if [
        "fail", "failed", "error", "err", "unknown", "internal", "ok", "success", "null",
    ]
    .contains(&lower.as_str())
    {
        return None;
    }
    if [
        "http://",
        "https://",
        "<html",
        "<!doctype",
        "bearer ",
        "token",
        "signature",
        "password",
        "ticket=",
        "authorization",
        "access_token",
        "sessionid",
        "<",
        "cookie",
    ]
    .iter()
    .any(|blocked| lower.contains(blocked))
    {
        return None;
    }
    // Avoid exposing opaque tokens or long hex digests.
    if normalized
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .any(|part| part.len() >= 32)
    {
        return None;
    }
    let truncated: String = normalized.chars().take(60).collect();
    (!truncated.is_empty()).then_some(truncated)
}

fn extract_school_message(body: &Value) -> Option<String> {
    let result = body.get("result");
    [
        body.get("msg"),
        body.get("message"),
        body.get("errMsg"),
        result.and_then(|v| v.get("msg")),
        result.and_then(|v| v.get("message")),
        result.and_then(|v| v.get("errMsg")),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .find_map(sanitize_school_message)
}

pub fn recording_login_page(raw: &str) -> bool {
    let page = raw.to_ascii_lowercase();
    page.contains('<')
        && [
            "type=\"password\"",
            "type='password'",
            "/cas/login",
            "统一身份认证",
            "请先登录",
            "请重新登录",
            "登录已过期",
        ]
        .iter()
        .any(|m| page.contains(m))
}

/// Validate both v2 (result) and v3 envelopes before consuming their payloads.
pub fn check_recording_response(body: &Value, endpoint: &'static str) -> Result<(), NetworkError> {
    let codes = recording_status_codes(body);
    if codes
        .iter()
        .flatten()
        .any(|code| matches!(code, 401 | 403 | 419 | 440 | 5002))
        || looks_like_recording_auth_error(body)
    {
        return Err(NetworkError::RecordingAuth);
    }
    if let Some(code) = recording_business_error(body) {
        if matches!(
            endpoint,
            "search-trans-result" | "search-ppt" | "intelligent-summary" | "get-sub-info"
        ) && looks_like_empty_material_result(body, endpoint)
        {
            return Err(NetworkError::MissingMaterials);
        }
        return Err(NetworkError::ApiBusinessError {
            endpoint,
            code,
            detail: extract_school_message(body),
        });
    }
    if [body, &body["result"]].iter().any(|v| {
        ["code", "err"].iter().any(|k| {
            v.get(*k)
                .is_some_and(|c| !c.is_null() && json_int(Some(c)).is_none())
        })
    }) || !body.is_object()
        || (matches!(
            endpoint,
            "search-trans-result" | "search-ppt" | "get-sub-info"
        ) && json_code(body).is_none())
    {
        return Err(NetworkError::ParseError {
            endpoint,
            stage: "响应状态结构异常",
        });
    }
    Ok(())
}

fn non_empty_id(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            (!trimmed.is_empty() && trimmed != "0").then(|| trimmed.to_owned())
        }
        Some(Value::Number(n)) => {
            let s = n.to_string();
            (s != "0").then_some(s)
        }
        _ => None,
    }
}

// LoginRequired can delete the saved session. Only use it for explicit
// authentication failures, never a server error or an incomplete response.
fn portal_response(path: &'static str, response: &Response) -> Result<Value, NetworkError> {
    let endpoint = endpoint_label(path);
    match response.status {
        401 | 403 => {
            record_school_diagnostic(
                endpoint,
                Some(response.status),
                None,
                "auth",
                summarize_raw_shape(&response.body),
                None,
            );
            return Err(NetworkError::LoginRequired);
        }
        200 => {}
        status => {
            record_school_diagnostic(
                endpoint,
                Some(status),
                None,
                "transport",
                summarize_raw_shape(&response.body),
                None,
            );
            return Err(NetworkError::Transport);
        }
    }
    let body: Value = serde_json::from_str(&response.body).map_err(|_| {
        record_school_diagnostic(
            endpoint,
            Some(response.status),
            None,
            "non_json",
            summarize_raw_shape(&response.body),
            None,
        );
        NetworkError::NonJsonResponse {
            endpoint,
            status: response.status,
        }
    })?;
    match json_code(&body) {
        Some(code @ (1 | 401 | 403)) => {
            let detail = extract_school_message(&body);
            record_school_diagnostic(
                endpoint,
                Some(response.status),
                Some(code),
                "auth",
                summarize_json_shape(&body),
                detail.as_deref(),
            );
            Err(NetworkError::LoginRequired)
        }
        Some(200) => Ok(body),
        code => {
            let detail = extract_school_message(&body);
            record_school_diagnostic(
                endpoint,
                Some(response.status),
                code,
                "business",
                summarize_json_shape(&body),
                detail.as_deref(),
            );
            Err(NetworkError::ApiBusinessError {
                endpoint,
                code,
                detail,
            })
        }
    }
}

/// Credentials are held in memory only. Do not derive Debug, Clone or Serialize.
pub struct SchoolSession<T: Transport> {
    transport: T,
    portal_token: String,
    refresh_token: String,
    role: String,
    recording_token: Option<String>,
}

impl<T: Transport> SchoolSession<T> {
    /// Sensitive: hosts may save this only in the OS credential store, never logs or SQLite.
    pub fn credentials(&self) -> Value {
        json!({"token":self.portal_token,"refresh":self.refresh_token,"role":self.role,"recording":self.recording_token})
    }
    pub fn new(
        transport: T,
        portal_token: String,
        refresh_token: String,
        role: String,
    ) -> Result<Self, NetworkError> {
        if portal_token.is_empty() || role != "01" {
            return Err(NetworkError::LoginRequired);
        }
        Ok(Self {
            transport,
            portal_token,
            refresh_token,
            role,
            recording_token: None,
        })
    }
    pub fn clear_recording_token(&mut self) {
        self.recording_token = None;
    }
    pub fn set_recording_token(&mut self, token: String) -> Result<(), NetworkError> {
        if token.trim().is_empty() {
            return Err(NetworkError::RecordingAuth);
        }
        self.recording_token = Some(token);
        Ok(())
    }
    fn portal_headers(&self) -> Vec<(String, String)> {
        vec![
            ("Token".into(), format!("Inco-{}", self.portal_token)),
            ("RoleCode".into(), self.role.clone()),
            ("X-Requested-With".into(), "XMLHttpRequest".into()),
            ("Referer".into(), "https://spoc.buaa.edu.cn/spocnew/".into()),
        ]
    }
    fn refresh(&mut self) -> Result<(), NetworkError> {
        if self.refresh_token.is_empty() {
            return Err(NetworkError::LoginRequired);
        }
        let request = Request {
            url: endpoint("spoc.buaa.edu.cn", "/spocnewht/sys/refreshToken", &[]),
            method: Method::Post,
            headers: self.portal_headers(),
            body: Some(json!({"refreshToken":self.refresh_token})),
        };
        let raw_response = self.transport.send(&request).inspect_err(|err| {
            record_school_diagnostic(
                "refreshToken",
                None,
                None,
                error_kind_label(err),
                "transport_error".into(),
                None,
            );
        })?;
        let response = portal_response("/spocnewht/sys/refreshToken", &raw_response)?;
        let data =
            response
                .get("content")
                .and_then(Value::as_object)
                .ok_or(NetworkError::ParseError {
                    endpoint: "refreshToken",
                    stage: "刷新令牌字段缺失",
                })?;
        let token = data
            .get("token")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .ok_or(NetworkError::ParseError {
                endpoint: "refreshToken",
                stage: "刷新令牌字段缺失",
            })?;
        self.portal_token = token.into();
        if let Some(refresh) = data
            .get("refreshToken")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            self.refresh_token = refresh.into();
        }
        Ok(())
    }
    fn portal(
        &mut self,
        path: &'static str,
        params: &[(&str, String)],
        method: Method,
    ) -> Result<String, NetworkError> {
        for retry in [true, false] {
            let request = Request {
                url: endpoint("spoc.buaa.edu.cn", path, params),
                method,
                headers: self.portal_headers(),
                body: if method == Method::Post {
                    Some(json!({}))
                } else {
                    None
                },
            };
            let response = self.transport.send(&request).inspect_err(|err| {
                record_school_diagnostic(
                    endpoint_label(path),
                    None,
                    None,
                    error_kind_label(err),
                    "transport_error".into(),
                    None,
                );
            })?;
            match portal_response(path, &response) {
                Ok(_) => return Ok(response.body),
                Err(NetworkError::LoginRequired) if retry => self.refresh()?,
                Err(error) => return Err(error),
            }
        }
        Err(NetworkError::LoginRequired)
    }
    pub fn semesters(&mut self) -> Result<Vec<String>, NetworkError> {
        let body = self.portal("/spocnewht/component/queryXnxq", &[], Method::Post)?;
        crate::parse_semesters(&body).map_err(|_| NetworkError::ParseError {
            endpoint: "queryXnxq",
            stage: "学期列表解析失败",
        })
    }
    pub fn courses(&mut self, semester: &str) -> Result<Vec<Course>, NetworkError> {
        if semester.trim().is_empty() {
            return Err(NetworkError::InvalidResponse);
        }
        let body = self.portal(
            "/spocnewht/jxkj/queryKclb",
            &[("xnxq", semester.into()), ("lx", "1".into())],
            Method::Get,
        )?;
        crate::parse_courses(&body, semester).map_err(|_| NetworkError::ParseError {
            endpoint: "queryKclb",
            stage: "课程列表解析失败",
        })
    }
    /// Obtain the short-lived signed entry using the same refreshable portal session.
    /// The result is sensitive and must not be logged or persisted.
    pub fn recording_signature(&mut self, course: &str, task: &str) -> Result<Value, NetworkError> {
        if course.trim().is_empty() {
            return Err(NetworkError::InvalidResponse);
        }
        let parse = |endpoint: &'static str, body: &str| -> Result<Value, NetworkError> {
            serde_json::from_str::<Value>(body)
                .ok()
                .and_then(|v| v.get("content").cloned())
                .ok_or(NetworkError::ParseError {
                    endpoint,
                    stage: "响应内容字段缺失",
                })
        };
        let role = parse(
            "queryYhSflx",
            &self.portal(
                "/spocnewht/kc/queryYhSflx",
                &[("kcid", course.into())],
                Method::Get,
            )?,
        )?;
        let role = match role {
            Value::String(s) => s,
            Value::Number(n) => n.to_string(),
            _ => {
                return Err(NetworkError::ParseError {
                    endpoint: "queryYhSflx",
                    stage: "角色字段格式异常",
                })
            }
        };
        let student = !["1", "3", "6"].contains(&role.as_str());
        let mut params = vec![
            ("kcid", course.to_string()),
            ("type", String::new()),
            ("isxs", if student { "1" } else { "0" }.into()),
        ];
        if !student {
            let rows = parse(
                "queryRwhList",
                &self.portal(
                    "/spocnewht/lbsp/queryRwhList",
                    &[("kcid", course.into())],
                    Method::Get,
                )?,
            )?;
            let rows = rows.as_array().ok_or(NetworkError::ParseError {
                endpoint: "queryRwhList",
                stage: "教学班列表格式异常",
            })?;
            let value = |row: &Value| match row.get("RWH") {
                Some(Value::String(s)) => Some(s.clone()),
                Some(Value::Number(n)) => Some(n.to_string()),
                _ => None,
            };
            let selected = rows
                .iter()
                .filter_map(value)
                .find(|v| v == task)
                .or_else(|| rows.first().and_then(value))
                .filter(|s| !s.is_empty())
                .ok_or(NetworkError::NoRecordingEntry)?;
            params.push(("rwh", selected));
        }
        let signature_body = self.portal(
            "/spocnewht/yun/getHxyTimestampAndSignature2",
            &params,
            Method::Get,
        )?;
        let signature = serde_json::from_str::<Value>(&signature_body)
            .ok()
            .and_then(|v| v.get("content").cloned())
            .filter(|v| !v.is_null())
            .ok_or(NetworkError::NoRecordingEntry)?;
        let present = |key: &str| match signature.get(key) {
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Number(_)) => true,
            _ => false,
        };
        if !present("bind_id") || !present("ktsl_url") {
            return Err(NetworkError::NoRecordingEntry);
        }
        Ok(signature)
    }
    pub fn schedule(&mut self, start: &str, end: &str) -> Result<Vec<ScheduleRow>, NetworkError> {
        let start_date = chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d")
            .map_err(|_| NetworkError::InvalidResponse)?;
        let end_date = chrono::NaiveDate::parse_from_str(end, "%Y-%m-%d")
            .map_err(|_| NetworkError::InvalidResponse)?;
        if end_date < start_date {
            return Err(NetworkError::InvalidResponse);
        }
        let body = self.portal(
            "/spocnewht/jxkj/queryRlData",
            &[
                ("zksrq", start.into()),
                ("zjsrq", end.into()),
                ("rllx", "1".into()),
            ],
            Method::Get,
        )?;
        let root: Value = serde_json::from_str(&body).map_err(|_| NetworkError::ParseError {
            endpoint: "queryRlData",
            stage: "课表 JSON 解析失败",
        })?;
        let rows =
            root.get("content")
                .and_then(Value::as_array)
                .ok_or(NetworkError::ParseError {
                    endpoint: "queryRlData",
                    stage: "课表列表字段缺失",
                })?;
        let value = |row: &Value, key: &str| -> Result<String, NetworkError> {
            match row.get(key) {
                None | Some(Value::Null) => Ok(String::new()),
                Some(Value::String(text)) => Ok(text.clone()),
                Some(Value::Number(number)) => Ok(number.to_string()),
                _ => Err(NetworkError::ParseError {
                    endpoint: "queryRlData",
                    stage: "课表字段类型异常",
                }),
            }
        };
        rows.iter()
            .map(|row| {
                Ok(ScheduleRow {
                    course_id: value(row, "kcid")?,
                    name: value(row, "kcmc")?,
                    date: value(row, "rq")?,
                    time: value(row, "strkcsj")?,
                    room: value(row, "skdd")?,
                    teachers: value(row, "jsxm")?,
                    binding: value(row, "zjdm")?,
                })
            })
            .collect()
    }
    fn recording(
        &self,
        host: &'static str,
        path: &'static str,
        params: &[(&str, String)],
    ) -> Result<String, NetworkError> {
        let label = endpoint_label(path);
        let token = self
            .recording_token
            .as_ref()
            .ok_or(NetworkError::RecordingAuth)?;
        let request = Request {
            url: endpoint(host, path, params),
            method: Method::Get,
            headers: vec![("Authorization".into(), format!("Bearer {token}"))],
            body: None,
        };
        let response = self.transport.send(&request).inspect_err(|err| {
            record_school_diagnostic(
                label,
                None,
                None,
                error_kind_label(err),
                "transport_error".into(),
                None,
            );
        })?;
        if [401, 403, 419, 440].contains(&response.status) {
            record_school_diagnostic(
                label,
                Some(response.status),
                None,
                "auth",
                summarize_raw_shape(&response.body),
                None,
            );
            return Err(NetworkError::RecordingAuth);
        }
        let status = response.status;
        let body: Value = match serde_json::from_str(&response.body) {
            Ok(value) => value,
            Err(_) => {
                if recording_login_page(&response.body) {
                    record_school_diagnostic(
                        label,
                        Some(status),
                        None,
                        "auth",
                        summarize_raw_shape(&response.body),
                        Some("录播登录页"),
                    );
                    return Err(NetworkError::RecordingAuth);
                }
                if status >= 500 {
                    record_school_diagnostic(
                        label,
                        Some(status),
                        None,
                        "transport",
                        summarize_raw_shape(&response.body),
                        None,
                    );
                    return Err(NetworkError::Transport);
                }
                record_school_diagnostic(
                    label,
                    Some(status),
                    None,
                    "non_json",
                    summarize_raw_shape(&response.body),
                    None,
                );
                return Err(NetworkError::NonJsonResponse {
                    endpoint: label,
                    status,
                });
            }
        };
        match check_recording_response(&body, label) {
            Err(NetworkError::MissingMaterials) if status != 200 => {
                record_school_diagnostic(
                    label,
                    Some(status),
                    recording_business_error(&body).flatten(),
                    "transport",
                    summarize_json_shape(&body),
                    extract_school_message(&body).as_deref(),
                );
                return Err(NetworkError::Transport);
            }
            Err(err) => {
                let code = match &err {
                    NetworkError::ApiBusinessError { code, .. } => *code,
                    _ => recording_business_error(&body)
                        .flatten()
                        .or_else(|| json_code(&body)),
                };
                let detail = match &err {
                    NetworkError::ApiBusinessError { detail, .. } => detail.clone(),
                    NetworkError::ParseError { stage, .. } => Some((*stage).to_owned()),
                    _ => extract_school_message(&body),
                };
                record_school_diagnostic(
                    label,
                    Some(status),
                    code,
                    error_kind_label(&err),
                    summarize_json_shape(&body),
                    detail.as_deref(),
                );
                return Err(err);
            }
            Ok(()) => {}
        }
        if status != 200 {
            record_school_diagnostic(
                label,
                Some(status),
                json_code(&body),
                "transport",
                summarize_json_shape(&body),
                extract_school_message(&body).as_deref(),
            );
            return Err(NetworkError::Transport);
        }
        Ok(response.body)
    }
    pub fn catalogue(&self, course_id: &str) -> Result<Vec<Lesson>, NetworkError> {
        let body = self.recording(
            "yjapi.msa.buaa.edu.cn",
            "/courseapi/v2/course/catalogue",
            &[("course_id", course_id.into())],
        )?;
        crate::parse_catalogue(&body).map_err(|_| {
            record_school_diagnostic(
                "catalogue",
                Some(200),
                None,
                "parse",
                summarize_raw_shape(&body),
                Some("课次目录结构解析失败"),
            );
            NetworkError::ParseError {
                endpoint: "catalogue",
                stage: "课次目录结构解析失败",
            }
        })
    }
    pub fn materials(
        &self,
        course_id: &str,
        lesson_id: &str,
    ) -> Result<MaterialData, NetworkError> {
        self.materials_with_duration(course_id, lesson_id, 0.0)
    }
    pub fn materials_with_duration(
        &self,
        course_id: &str,
        lesson_id: &str,
        lesson_duration: f64,
    ) -> Result<MaterialData, NetworkError> {
        if !lesson_duration.is_finite() || lesson_duration < 0.0 {
            return Err(NetworkError::InvalidResponse);
        }
        let params = [
            ("course_id", course_id.into()),
            ("sub_id", lesson_id.into()),
        ];
        let info_root: Value = serde_json::from_str(&self.recording(
            "classroom.msa.buaa.edu.cn",
            "/courseapi/v3/portal-home-setting/get-sub-info",
            &params,
        )?)
        .map_err(|_| NetworkError::ParseError {
            endpoint: "get-sub-info",
            stage: "课次资源 JSON 解析失败",
        })?;
        let info_code = json_code(&info_root);
        let info_msg = extract_school_message(&info_root);
        let info = match info_root.get("data") {
            Some(Value::Object(data)) => data,
            Some(Value::Null) => {
                record_school_diagnostic(
                    "get-sub-info",
                    Some(200),
                    info_code,
                    "missing_materials",
                    summarize_json_shape(&info_root),
                    info_msg.as_deref().or(Some("课次资源为空")),
                );
                return Err(NetworkError::MissingMaterials);
            }
            Some(Value::Array(a)) if a.is_empty() => {
                record_school_diagnostic(
                    "get-sub-info",
                    Some(200),
                    info_code,
                    "missing_materials",
                    summarize_json_shape(&info_root),
                    info_msg.as_deref().or(Some("课次资源列表为空")),
                );
                return Err(NetworkError::MissingMaterials);
            }
            _ => {
                record_school_diagnostic(
                    "get-sub-info",
                    Some(200),
                    info_code,
                    "parse",
                    summarize_json_shape(&info_root),
                    Some("课次资源结构异常"),
                );
                return Err(NetworkError::ParseError {
                    endpoint: "get-sub-info",
                    stage: "课次资源结构异常",
                });
            }
        };
        if info
            .get("resource_guid")
            .is_some_and(|g| !g.is_null() && !g.is_string() && !g.is_number())
            || (!info.is_empty()
                && !info.contains_key("resource_guid")
                && !info.contains_key("video_list"))
        {
            record_school_diagnostic(
                "get-sub-info",
                Some(200),
                info_code,
                "parse",
                summarize_json_shape(&info_root),
                Some("课次资源字段异常"),
            );
            return Err(NetworkError::ParseError {
                endpoint: "get-sub-info",
                stage: "课次资源字段异常",
            });
        }
        let video_rows: Vec<&Value> = match info.get("video_list") {
            Some(Value::Array(rows)) => rows.iter().collect(),
            Some(Value::Object(rows)) => rows.values().collect(),
            None | Some(Value::Null) => vec![],
            _ => {
                record_school_diagnostic(
                    "get-sub-info",
                    Some(200),
                    info_code,
                    "parse",
                    summarize_json_shape(&info_root),
                    Some("视频列表结构异常"),
                );
                return Err(NetworkError::ParseError {
                    endpoint: "get-sub-info",
                    stage: "视频列表结构异常",
                });
            }
        };
        let mut videos: Vec<Video> = Vec::new();
        let mut seen_video_urls = std::collections::HashSet::new();
        let mut dropped_video_hosts = Vec::new();
        for row in &video_rows {
            let Some(raw_url) = extract_video_url_from_row(row) else {
                continue;
            };
            let Some(url) = materials::clean_school_url(raw_url) else {
                push_dropped_origin(&mut dropped_video_hosts, raw_url);
                continue;
            };
            if !seen_video_urls.insert(url.clone()) {
                continue;
            }
            let duration = row
                .get("duration")
                .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
                .filter(|value| value.is_finite() && *value >= 0.0)
                .unwrap_or(0.0);
            let kind = if row.get("type").map(|v| v == "2" || v == 2).unwrap_or(false) {
                "PPT"
            } else {
                "教师"
            };
            videos.push(Video {
                kind: kind.into(),
                url,
                duration,
            });
        }
        if videos.is_empty() {
            let mut fallback_candidates = Vec::new();
            let parsed_content: Option<Value> = match info.get("content") {
                Some(Value::String(s)) if !s.trim().is_empty() => serde_json::from_str(s).ok(),
                Some(v @ Value::Object(_)) => Some(v.clone()),
                _ => None,
            };
            if let Some(ref content) = parsed_content {
                if let Some(spb) = content.get("save_playback") {
                    if let Some(c) = spb.get("contents") {
                        collect_fallback_video_urls(c, &mut fallback_candidates);
                    }
                    if let Some(arr) = spb.get("play_addres_arr") {
                        collect_fallback_video_urls(arr, &mut fallback_candidates);
                    }
                }
                if let Some(pb) = content.get("playback").and_then(|v| v.get("url")) {
                    collect_fallback_video_urls(pb, &mut fallback_candidates);
                }
            }
            if let Some(playurl) = info.get("playurl") {
                collect_fallback_video_urls(playurl, &mut fallback_candidates);
            }
            for (kind, raw_url) in fallback_candidates {
                let Some(url) = materials::clean_school_url(raw_url) else {
                    push_dropped_origin(&mut dropped_video_hosts, raw_url);
                    continue;
                };
                if seen_video_urls.insert(url.clone()) {
                    videos.push(Video {
                        kind: kind.into(),
                        url,
                        duration: lesson_duration,
                    });
                }
            }
        }
        let guid = non_empty_id(info.get("resource_guid")).or_else(|| {
            video_rows
                .iter()
                .find_map(|row| non_empty_id(row.get("resource_guid")))
        });
        let has_guid = guid.is_some();
        let duration = info
            .get("duration")
            .and_then(|value| match value {
                Value::Number(value) => value.as_f64(),
                Value::String(value) => value.parse().ok(),
                _ => None,
            })
            .filter(|value| value.is_finite() && *value >= 0.0)
            .filter(|duration| *duration > 0.0)
            .or_else(|| {
                videos
                    .iter()
                    .map(|v| v.duration)
                    .filter(|d| *d > 0.0)
                    .max_by(|a, b| a.total_cmp(b))
            })
            .unwrap_or(lesson_duration);
        let mut warning = None;
        let mut ppt_raw_count = 0usize;
        let mut dropped_ppt_hosts = Vec::new();
        let (segments, slides, platform_chapters, platform_summary) = if let Some(guid) = guid {
            let segments = match self.recording(
                "yjapi.msa.buaa.edu.cn",
                "/courseapi/v3/web-socket/search-trans-result",
                &[
                    ("sub_id", lesson_id.into()),
                    ("format", "json".into()),
                    ("resource_guid", guid.clone()),
                ],
            ) {
                Ok(transcript) => materials::parse_segments(&transcript).map_err(|_| {
                    record_school_diagnostic(
                        "search-trans-result",
                        Some(200),
                        None,
                        "parse",
                        summarize_raw_shape(&transcript),
                        Some("字幕结构解析失败"),
                    );
                    NetworkError::ParseError {
                        endpoint: "search-trans-result",
                        stage: "字幕结构解析失败",
                    }
                })?,
                Err(NetworkError::MissingMaterials) => vec![],
                Err(e) => return Err(e),
            };
            let mut rows = Vec::new();
            for page in 1..=100 {
                let body = match self.recording(
                    "classroom.msa.buaa.edu.cn",
                    "/pptnote/v1/schedule/search-ppt",
                    &[
                        ("course_id", course_id.into()),
                        ("sub_id", lesson_id.into()),
                        ("resource_guid", guid.clone()),
                        ("page", page.to_string()),
                        ("per_page", "100".into()),
                    ],
                ) {
                    Ok(body) => body,
                    Err(NetworkError::MissingMaterials) => break,
                    Err(e) => return Err(e),
                };
                let json: Value =
                    serde_json::from_str(&body).map_err(|_| NetworkError::ParseError {
                        endpoint: "search-ppt",
                        stage: "PPT JSON 解析失败",
                    })?;
                let page_rows = match json.get("list") {
                    Some(Value::Null) => Vec::new(),
                    Some(Value::Array(values)) => values.clone(),
                    _ => {
                        record_school_diagnostic(
                            "search-ppt",
                            Some(200),
                            json_code(&json),
                            "parse",
                            summarize_json_shape(&json),
                            Some("PPT 列表结构异常"),
                        );
                        return Err(NetworkError::ParseError {
                            endpoint: "search-ppt",
                            stage: "PPT 列表结构异常",
                        });
                    }
                };
                let done = page_rows.is_empty();
                rows.extend(page_rows);
                let total = json_int(json.get("total"))
                    .and_then(|v| usize::try_from(v).ok())
                    .unwrap_or(rows.len());
                if done || rows.len() >= total {
                    break;
                }
                if page == 100 {
                    return Err(NetworkError::ParseError {
                        endpoint: "search-ppt",
                        stage: "PPT 分页超出上限",
                    });
                }
            }
            ppt_raw_count = rows.len();
            let (slides, dropped_ppt) =
                materials::parse_slides_with_dropped(&rows).map_err(|_| {
                    NetworkError::ParseError {
                        endpoint: "search-ppt",
                        stage: "PPT 条目解析失败",
                    }
                })?;
            dropped_ppt_hosts = dropped_ppt;
            // Some recordings never receive an intelligent summary.
            let summary_result = self
                .recording(
                    "classroom.msa.buaa.edu.cn",
                    "/courseapi/v2/intelligent-summary/detail",
                    &[("sub_id", lesson_id.into()), ("resource_guid", guid)],
                )
                .and_then(|body| {
                    let chapters =
                        materials::parse_platform_chapters(&body, duration).ok_or_else(|| {
                            record_school_diagnostic(
                                "intelligent-summary",
                                Some(200),
                                None,
                                "parse",
                                summarize_raw_shape(&body),
                                Some("智学摘要结构异常"),
                            );
                            NetworkError::ParseError {
                                endpoint: "intelligent-summary",
                                stage: "智学摘要结构异常",
                            }
                        })?;
                    Ok((Some(chapters), materials::parse_platform_summary(&body)))
                });
            let (platform_chapters, platform_summary) = match summary_result {
                Ok(pair) => pair,
                Err(NetworkError::MissingMaterials) => (None, None),
                Err(e @ (NetworkError::RecordingAuth | NetworkError::LoginRequired)) => {
                    return Err(e)
                }
                Err(e) if segments.is_empty() && slides.is_empty() => return Err(e),
                Err(e) => {
                    warning = Some(e.to_string());
                    (None, None)
                }
            };
            (segments, slides, platform_chapters, platform_summary)
        } else if !videos.is_empty() {
            (Vec::new(), Vec::new(), None, None)
        } else {
            record_school_diagnostic(
                "get-sub-info",
                Some(200),
                info_code,
                "missing_materials",
                summarize_empty_materials_shape(
                    info,
                    has_guid,
                    video_rows.len(),
                    &dropped_video_hosts,
                    0,
                    &[],
                ),
                info_msg
                    .as_deref()
                    .or(Some("缺少 resource_guid 与可用视频")),
            );
            return Err(NetworkError::MissingMaterials);
        };
        let has_chapters = platform_chapters
            .as_ref()
            .is_some_and(|rows| !rows.is_empty());
        if segments.is_empty()
            && slides.is_empty()
            && videos.is_empty()
            && !has_chapters
            && platform_summary.is_none()
        {
            record_school_diagnostic(
                "materials",
                Some(200),
                info_code,
                "missing_materials",
                summarize_empty_materials_shape(
                    info,
                    has_guid,
                    video_rows.len(),
                    &dropped_video_hosts,
                    ppt_raw_count,
                    &dropped_ppt_hosts,
                ),
                Some("字幕、课件、视频与摘要均为空"),
            );
            return Err(NetworkError::MissingMaterials);
        }
        let coverage =
            materials::coverage(&segments, duration).map_err(|_| NetworkError::ParseError {
                endpoint: "materials",
                stage: "材料覆盖率计算失败",
            })?;
        use sha2::{Digest, Sha256};
        let fingerprint = serde_json::to_vec(
            &serde_json::json!({"segments":segments,"slides":slides}),
        )
        .map_err(|_| NetworkError::ParseError {
            endpoint: "materials",
            stage: "材料指纹计算失败",
        })?;
        let digest = format!("{:x}", Sha256::digest(fingerprint));
        Ok(MaterialData {
            lesson_id: lesson_id.into(),
            segments,
            slides,
            platform_chapters,
            platform_summary,
            videos,
            duration,
            coverage,
            digest,
            fetched_at: chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now())
                .to_rfc3339(),
            limitations: [
                "自动识别存在错词与漏字。".into(),
                "当前未对 PPT 图像做 OCR，也未自动核听原声。".into(),
            ]
            .into_iter()
            .chain(warning)
            .collect(),
        })
    }
}

#[derive(Serialize)]
pub struct MaterialData {
    pub lesson_id: String,
    pub segments: Vec<Segment>,
    pub slides: Vec<Slide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_chapters: Option<Vec<materials::PlatformChapter>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_summary: Option<materials::PlatformSummary>,
    pub videos: Vec<Video>,
    pub duration: f64,
    pub coverage: materials::Coverage,
    pub digest: String,
    pub fetched_at: String,
    pub limitations: Vec<String>,
}

#[derive(Serialize)]
pub struct Video {
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub duration: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScheduleRow {
    pub course_id: String,
    pub name: String,
    pub date: String,
    pub time: String,
    pub room: String,
    pub teachers: String,
    pub binding: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    struct Stub {
        requests: RefCell<Vec<(String, bool, bool)>>,
        responses: RefCell<Vec<Response>>,
    }
    #[test]
    fn recording_signature_uses_refreshable_portal_and_selects_matching_class() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":200,"content":"1"}"#),
                response(r#"{"code":200,"content":[{"RWH":"first"},{"RWH":"chosen"}]}"#),
                response(
                    r#"{"code":200,"content":{"bind_id":"id","ktsl_url":"https://classroom.msa.buaa.edu.cn/entry"}}"#,
                ),
            ]),
        };
        let mut session = SchoolSession::new(stub, "token".into(), "".into(), "01".into()).unwrap();
        let result = session.recording_signature("course", "chosen").unwrap();
        assert_eq!(result["bind_id"], "id");
        let requests = session.transport.requests.borrow();
        assert!(requests[2].0.contains("rwh=chosen"));
        assert!(requests
            .iter()
            .all(|(_, portal, recording)| *portal && !recording));
    }
    impl Transport for Stub {
        fn send(&self, req: &Request) -> Result<Response, NetworkError> {
            self.requests.borrow_mut().push((
                req.url.clone(),
                req.headers.iter().any(|h| h.0 == "Token"),
                req.headers.iter().any(|h| h.0 == "Authorization"),
            ));
            if self.responses.borrow().is_empty() {
                return Err(NetworkError::Transport);
            }
            Ok(self.responses.borrow_mut().remove(0))
        }
    }
    fn response(body: &str) -> Response {
        Response {
            status: 200,
            body: body.into(),
        }
    }
    #[test]
    fn portal_and_recording_credentials_never_cross_hosts() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":200,"content":[{"xnxq":"term"}]}"#),
                response(r#"{"code":0,"result":{"data":[]}}"#),
            ]),
        };
        let mut session =
            SchoolSession::new(stub, "portal".into(), "".into(), "01".into()).unwrap();
        assert_eq!(session.semesters().unwrap(), vec!["term"]);
        session.set_recording_token("recording".into()).unwrap();
        assert!(session.catalogue("id").unwrap().is_empty());
        let requests = session.transport.requests.borrow();
        assert!(requests[0].0.starts_with("https://spoc.buaa.edu.cn/"));
        assert_eq!((requests[0].1, requests[0].2), (true, false));
        assert!(requests[1].0.starts_with("https://yjapi.msa.buaa.edu.cn/"));
        assert_eq!((requests[1].1, requests[1].2), (false, true));
    }
    #[test]
    fn expired_portal_token_refreshes_once_then_retries() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":401}"#),
                response(r#"{"code":200,"content":{"token":"new"}}"#),
                response(r#"{"code":200,"content":[{"xnxq":"term"}]}"#),
            ]),
        };
        let mut session =
            SchoolSession::new(stub, "old".into(), "refresh".into(), "01".into()).unwrap();
        assert_eq!(session.semesters().unwrap(), vec!["term"]);
        assert_eq!(session.transport.requests.borrow().len(), 3);
        assert_eq!(session.portal_token, "new");
    }
    #[test]
    fn refresh_only_expires_on_an_auth_rejection() {
        for (body, expected) in [
            (
                r#"{"code":500}"#,
                NetworkError::ApiBusinessError {
                    endpoint: "refreshToken",
                    code: Some(500),
                    detail: None,
                },
            ),
            (
                r#"{"code":200,"content":{}}"#,
                NetworkError::ParseError {
                    endpoint: "refreshToken",
                    stage: "刷新令牌字段缺失",
                },
            ),
            (
                r#"{"code":200,"content":{"token":"  "}}"#,
                NetworkError::ParseError {
                    endpoint: "refreshToken",
                    stage: "刷新令牌字段缺失",
                },
            ),
            (r#"{"code":1}"#, NetworkError::LoginRequired),
            (r#"{"code":401}"#, NetworkError::LoginRequired),
            (r#"{"code":403}"#, NetworkError::LoginRequired),
        ] {
            let stub = Stub {
                requests: RefCell::new(Vec::new()),
                responses: RefCell::new(vec![response(r#"{"code":403}"#), response(body)]),
            };
            let mut session =
                SchoolSession::new(stub, "old".into(), "refresh".into(), "01".into()).unwrap();
            assert_eq!(session.semesters().unwrap_err(), expected);
            assert_eq!(session.portal_token, "old");
            assert_eq!(session.refresh_token, "refresh");
            assert_eq!(session.transport.requests.borrow().len(), 2);
        }
    }
    #[test]
    fn portal_server_error_does_not_trigger_a_refresh() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![Response {
                status: 503,
                body: r#"{"code":1}"#.into(),
            }]),
        };
        let mut session =
            SchoolSession::new(stub, "old".into(), "refresh".into(), "01".into()).unwrap();
        assert_eq!(session.semesters().unwrap_err(), NetworkError::Transport);
        assert_eq!(session.transport.requests.borrow().len(), 1);
    }
    #[test]
    fn temporary_refresh_failure_does_not_become_login_expiry() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":401}"#),
                Response {
                    status: 503,
                    body: String::new(),
                },
            ]),
        };
        let mut session =
            SchoolSession::new(stub, "old".into(), "refresh".into(), "01".into()).unwrap();
        assert_eq!(session.semesters().unwrap_err(), NetworkError::Transport);
        assert_eq!(session.portal_token, "old");
    }
    #[test]
    fn recording_requires_own_authorization_and_rejects_failure() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![response(r#"{"code":5002}"#)]),
        };
        let mut session =
            SchoolSession::new(stub, "portal".into(), "".into(), "01".into()).unwrap();
        assert!(matches!(
            session.catalogue("1"),
            Err(NetworkError::RecordingAuth)
        ));
        session.set_recording_token("recording".into()).unwrap();
        assert!(matches!(
            session.catalogue("1"),
            Err(NetworkError::RecordingAuth)
        ));
    }
    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(
            endpoint("spoc.buaa.edu.cn", "/x", &[("id", "a&b 中文".into())]),
            "https://spoc.buaa.edu.cn/x?id=a%26b%20%E4%B8%AD%E6%96%87"
        );
    }

    #[test]
    fn timetable_reads_real_date_fields_and_rejects_invalid_range() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![response(
                r#"{"code":200,"content":[{"kcid":"c","kcmc":"课程","rq":"2026-10-21","strkcsj":"08:00-09:35","skdd":"教室"}]}"#,
            )]),
        };
        let mut session =
            SchoolSession::new(stub, "portal".into(), "".into(), "01".into()).unwrap();
        assert!(matches!(
            session.schedule("2026-10-22", "2026-10-21"),
            Err(NetworkError::InvalidResponse)
        ));
        let rows = session.schedule("2026-10-21", "2026-10-27").unwrap();
        assert_eq!(rows[0].course_id, "c");
        assert_eq!(rows[0].date, "2026-10-21");
        assert_eq!(rows[0].room, "教室");
        assert!(session.transport.requests.borrow()[0]
            .0
            .contains("zksrq=2026-10-21"));
    }

    #[test]
    fn materials_fetches_transcript_and_all_slide_pages() {
        let responses = vec![
            response(
                r#"{"code":0,"data":{"resource_guid":"g","duration":120,"video_list":[{"type":"2","preview_url":"https://resource.msa.buaa.edu.cn/video?token=secret","duration":120},{"preview_url":"https://evil.example/video"}]}}"#,
            ),
            response(
                r#"{"code":0,"list":[{"all_content":[{"Text":"课堂","BeginSec":1,"EndSec":2}]}]}"#,
            ),
            response(
                r#"{"code":0,"total":2,"list":[{"content":{"pptimgurl":"https://resource.msa.buaa.edu.cn/a.png?token=x"},"created_sec":1}]}"#,
            ),
            response(
                r#"{"code":0,"total":2,"list":[{"content":{"pptimgurl":"https://resource.msa.buaa.edu.cn/b.png"},"created_sec":2}]}"#,
            ),
        ];
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(responses),
        };
        let mut session =
            SchoolSession::new(stub, "portal".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("recording".into()).unwrap();
        let material = session.materials("course", "lesson").unwrap();
        assert_eq!(material.segments.len(), 1);
        assert_eq!(material.slides.len(), 2);
        assert_eq!(material.lesson_id, "lesson");
        assert_eq!(material.duration, 120.0);
        assert_eq!(material.videos.len(), 1);
        assert_eq!(
            material.videos[0].url,
            "https://resource.msa.buaa.edu.cn/video"
        );
        assert_eq!(material.videos[0].kind, "PPT");
        assert_eq!(material.digest.len(), 64);
        assert!(material.coverage.ratio.is_some());
        assert_eq!(material.limitations.len(), 3);
        assert_eq!(
            material.slides[0].url,
            "https://resource.msa.buaa.edu.cn/a.png"
        );
        assert_eq!(session.transport.requests.borrow().len(), 5);
        assert!(material.platform_chapters.is_none());
        assert!(material.platform_summary.is_none());
        assert!(session
            .transport
            .requests
            .borrow()
            .iter()
            .all(|(_, portal, recording)| !portal && *recording));
    }
    #[test]
    fn material_coverage_uses_lesson_duration_when_school_omits_it() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g"}}"#),
                response(
                    r#"{"code":0,"list":[{"all_content":[{"Text":"课","BeginSec":1,"EndSec":2}]}]}"#,
                ),
                response(r#"{"code":0,"total":0,"list":[]}"#),
                response(
                    r#"{"success":true,"result":{"code":200,"data":[
                    {"type":"AutoChapters","content":[{"start":500,"end":110000,"headline":"标题","summary":"摘要"}]},
                    {"type":"Summarization","content":{"summary":"课堂概览"}}
                ]}}"#,
                ),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        let result = session.materials_with_duration("c", "l", 100.0).unwrap();
        assert_eq!(result.duration, 100.0);
        assert_eq!(result.coverage.ratio, Some(0.01));
        let chapter = &result.platform_chapters.unwrap()[0];
        assert_eq!((chapter.start, chapter.end), (0.5, 100.0));
        assert_eq!(
            result.platform_summary.unwrap().overview.as_deref(),
            Some("课堂概览")
        );
        assert_eq!(session.transport.requests.borrow()[3].0,
            "https://classroom.msa.buaa.edu.cn/courseapi/v2/intelligent-summary/detail?sub_id=l&resource_guid=g");
        assert!(session.materials_with_duration("c", "l", -1.0).is_err());
    }

    #[test]
    fn optional_summary_errors_do_not_discard_materials() {
        for last in [
            response(""),
            response("{}"),
            Response {
                status: 403,
                body: String::new(),
            },
        ] {
            let expired = last.status == 403;
            let stub = Stub {
                requests: RefCell::new(Vec::new()),
                responses: RefCell::new(vec![
                    response(r#"{"code":0,"data":{"resource_guid":"g"}}"#),
                    response(
                        r#"{"code":0,"list":[{"all_content":[{"Text":"课","BeginSec":1,"EndSec":2}]}]}"#,
                    ),
                    response(r#"{"code":0,"list":[]}"#),
                    last,
                ]),
            };
            let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
            session.set_recording_token("r".into()).unwrap();
            let result = session.materials_with_duration("c", "l", 100.0);
            if expired {
                assert_eq!(result.err(), Some(NetworkError::RecordingAuth));
                continue;
            }
            let result = result.unwrap();
            assert_eq!(result.limitations.len(), 3);
            assert_eq!(result.segments[0].text, "课");
            assert!(result.platform_chapters.is_none() && result.platform_summary.is_none());
            let json = serde_json::to_value(result).unwrap();
            assert!(
                json.get("platform_chapters").is_none() && json.get("platform_summary").is_none()
            );
        }
    }

    #[test]
    fn get_sub_info_handles_video_only_string_codes_and_auth_errors() {
        // Video-only lesson without resource_guid still succeeds with playable video.
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![response(
                r#"{"code":"0","data":{"resource_guid":"","video_list":[{"type":2,"preview_url":"https://resource.msa.buaa.edu.cn/only.mp4?sign=1","duration":90}]}}"#,
            )]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        let material = session.materials("c", "l").unwrap();
        assert!(material.segments.is_empty());
        assert!(material.slides.is_empty());
        assert_eq!(material.videos.len(), 1);
        assert_eq!(
            material.videos[0].url,
            "https://resource.msa.buaa.edu.cn/only.mp4"
        );
        assert_eq!(material.duration, 90.0);

        // Auth-like non-zero code in get-sub-info maps to RecordingAuth, not MissingMaterials.
        for auth_body in [
            r#"{"code":10001,"msg":"用户未登录或token已过期"}"#,
            r#"{"code":500,"data":{},"message":"请求用户接口错误,用户认证失败！","msg":"请求用户接口错误,用户认证失败！"}"#,
        ] {
            let stub = Stub {
                requests: RefCell::new(Vec::new()),
                responses: RefCell::new(vec![response(auth_body)]),
            };
            let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
            session.set_recording_token("r".into()).unwrap();
            assert_eq!(
                session.materials("c", "l").err(),
                Some(NetworkError::RecordingAuth)
            );
        }

        // Truly missing data without video still reports MissingMaterials.
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![response(r#"{"code":0,"data":{"resource_guid":""}}"#)]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        assert_eq!(
            session.materials("c", "l").err(),
            Some(NetworkError::MissingMaterials)
        );
    }

    #[test]
    fn double_empty_segments_and_slides_distinguishes_missing_from_video_or_summary() {
        // Double-empty transcript & PPT with NO video/summary -> MissingMaterials (not InvalidResponse).
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g","duration":2933}}"#),
                response(r#"{"code":0,"list":[]}"#),
                response(r#"{"code":0,"list":[]}"#),
                response(r#"{"success":true,"result":{"code":200,"data":[]}}"#),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        assert_eq!(
            session.materials("c", "l").err(),
            Some(NetworkError::MissingMaterials)
        );

        // Double-empty transcript & PPT WITH summary key_points still succeeds.
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g","duration":2933}}"#),
                response(r#"{"code":"0","list":[]}"#),
                response(r#"{"code":200,"list":[]}"#),
                response(
                    r#"{"success":true,"result":{"code":200,"data":[{"type":"MeetingAssistance","content":{"KeySentences":[{"Text":"重点一：柯西积分公式"}]}}]}}"#,
                ),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        let material = session.materials("c", "l").unwrap();
        assert!(material.segments.is_empty());
        assert!(material.slides.is_empty());
        assert_eq!(
            material.platform_summary.unwrap().key_points,
            vec!["重点一：柯西积分公式"]
        );
    }

    #[test]
    fn material_errors_report_endpoint_code_and_stage() {
        // Non-JSON HTML response on search-trans-result
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g"}}"#),
                response("<html>gateway</html>"),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        let err = session.materials("c", "l").err().unwrap();
        assert_eq!(
            err,
            NetworkError::NonJsonResponse {
                endpoint: "search-trans-result",
                status: 200
            }
        );
        assert_eq!(
            err.to_string(),
            "获取课堂字幕失败：学校接口返回了异常页面（HTTP 200）"
        );

        // Business code error on search-ppt (generic "internal" filtered out)
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g"}}"#),
                response(r#"{"code":0,"list":[]}"#),
                response(r#"{"code":5009,"msg":"internal"}"#),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        let err = session.materials("c", "l").err().unwrap();
        assert_eq!(
            err,
            NetworkError::ApiBusinessError {
                endpoint: "search-ppt",
                code: Some(5009),
                detail: None,
            }
        );
        assert_eq!(
            err.to_string(),
            "获取 PPT 截图失败：学校服务返回错误码 5009"
        );

        // Business code error with meaningful Chinese reason preserves reason and redacts secrets.
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g"}}"#),
                response(r#"{"code":0,"list":[]}"#),
                response(r#"{"code":5009,"msg":"系统繁忙，请稍后再试"}"#),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        let err = session.materials("c", "l").err().unwrap();
        assert_eq!(
            err.to_string(),
            "获取 PPT 截图失败：系统繁忙，请稍后再试（错误码 5009）"
        );

        // Malformed transcript structure
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g"}}"#),
                response(r#"{"code":0,"list":"not-an-array"}"#),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        let err = session.materials("c", "l").err().unwrap();
        assert_eq!(
            err,
            NetworkError::ParseError {
                endpoint: "search-trans-result",
                stage: "字幕结构解析失败"
            }
        );
        assert_eq!(err.to_string(), "获取课堂字幕失败：字幕结构解析失败");

        // Missing recording entry maps to NoRecordingEntry instead of generic parse error.
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":200,"content":"2"}"#),
                response(r#"{"code":200,"content":{}}"#),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        let err = session.recording_signature("course", "").unwrap_err();
        assert_eq!(err, NetworkError::NoRecordingEntry);
        assert_eq!(err.to_string(), "这门课程未开通课堂录播");
    }

    #[test]
    fn catalogue_accepts_v2_envelopes_without_top_level_code() {
        for body in [
            r#"{"success":true,"result":{"err":0,"errMsg":"success","data":[{"sub_id":"10","title":"现代仪器分析"}]}}"#,
            r#"{"success":true,"result":{"code":200,"data":[{"sub_id":10,"title":"现代仪器分析"}]}}"#,
            r#"{"result":{"data":[{"sub_id":"10","title":"现代仪器分析"}]}}"#,
            r#"{"code":"0","result":{"data":[{"sub_id":"10","title":"现代仪器分析"}]}}"#,
        ] {
            let stub = Stub {
                requests: RefCell::new(Vec::new()),
                responses: RefCell::new(vec![response(body)]),
            };
            let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
            session.set_recording_token("r".into()).unwrap();
            let lessons = session.catalogue("course").unwrap();
            assert_eq!(lessons.len(), 1);
            assert_eq!(lessons[0].id, "10");
            assert_eq!(lessons[0].title, "现代仪器分析");
        }
    }

    #[test]
    fn catalogue_classifies_v2_auth_business_and_parse_errors() {
        for (body, expected) in [
            (
                r#"{"success":false,"result":{"code":401,"msg":"未登录"}}"#,
                NetworkError::RecordingAuth,
            ),
            (
                r#"{"success":false,"result":{"err":10001,"errMsg":"token 已过期"}}"#,
                NetworkError::RecordingAuth,
            ),
            (
                r#"{"success":true,"result":{"err":5009,"data":[]}}"#,
                NetworkError::ApiBusinessError {
                    endpoint: "catalogue",
                    code: Some(5009),
                    detail: None,
                },
            ),
            (
                r#"{"success":false,"result":{"code":500,"msg":"internal"}}"#,
                NetworkError::ApiBusinessError {
                    endpoint: "catalogue",
                    code: Some(500),
                    detail: None,
                },
            ),
            (
                r#"{"success":false}"#,
                NetworkError::ApiBusinessError {
                    endpoint: "catalogue",
                    code: None,
                    detail: None,
                },
            ),
            (
                r#"{"success":true,"result":{"err":0}}"#,
                NetworkError::ParseError {
                    endpoint: "catalogue",
                    stage: "课次目录结构解析失败",
                },
            ),
        ] {
            let stub = Stub {
                requests: RefCell::new(Vec::new()),
                responses: RefCell::new(vec![response(body)]),
            };
            let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
            session.set_recording_token("r".into()).unwrap();
            assert_eq!(session.catalogue("course").unwrap_err(), expected);
        }
    }

    #[test]
    fn empty_transcript_code_10002_keeps_video_slides_and_summary() {
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(
                    r#"{"code":0,"data":{"resource_guid":"g","duration":5939,"video_list":[{"type":1,"preview_url":"https://resource.msa.buaa.edu.cn/t.mp4?sign=1","duration":5939},{"type":2,"preview_url":"https://resource.msa.buaa.edu.cn/p.mp4?sign=2","duration":5939}]}}"#,
                ),
                response(r#"{"code":10002,"msg":"未查询到语音数据","list":[],"total":0}"#),
                response(
                    r#"{"code":0,"total":"1","list":[{"content":{"pptimgurl":"https://resource.msa.buaa.edu.cn/s1.png"},"created_sec":12}]}"#,
                ),
                response(r#"{"success":true,"result":{"code":200,"data":[]}}"#),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        let material = session.materials("c", "l").unwrap();
        assert!(material.segments.is_empty());
        assert_eq!(material.videos.len(), 2);
        assert_eq!(material.slides.len(), 1);

        // When transcript returns 10002, PPT returns empty and there is NO video/summary -> MissingMaterials.
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g","duration":5939}}"#),
                response(r#"{"code":10002,"msg":"未查询到语音数据","list":[],"total":0}"#),
                response(r#"{"code":10002,"msg":"未查询到数据","list":[],"total":0}"#),
                response(r#"{"success":true,"result":{"code":200,"data":[]}}"#),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        assert_eq!(
            session.materials("c", "l").err(),
            Some(NetworkError::MissingMaterials)
        );

        // Unrelated words like "author" must not be misclassified as RecordingAuth.
        let stub = Stub {
            requests: RefCell::new(Vec::new()),
            responses: RefCell::new(vec![
                response(r#"{"code":0,"data":{"resource_guid":"g"}}"#),
                response(r#"{"code":5009,"msg":"author metadata missing"}"#),
            ]),
        };
        let mut session = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        session.set_recording_token("r".into()).unwrap();
        assert_eq!(
            session.materials("c", "l").err(),
            Some(NetworkError::ApiBusinessError {
                endpoint: "search-trans-result",
                code: Some(5009),
                detail: Some("author metadata missing".into()),
            })
        );
    }
    #[test]
    fn resource_errors_are_not_empty_results() {
        use NetworkError::*;
        for (raw, want) in [
            (
                r#"{"code":"5009","message":"暂无权限"}"#,
                ApiBusinessError {
                    endpoint: "get-sub-info",
                    code: Some(5009),
                    detail: Some("暂无权限".into()),
                },
            ),
            (
                r#"{"code":0,"result":{"err":501,"msg":"signature=secret"}}"#,
                ApiBusinessError {
                    endpoint: "get-sub-info",
                    code: Some(501),
                    detail: None,
                },
            ),
            (
                r#"{"code":0,"data":"bad"}"#,
                ParseError {
                    endpoint: "get-sub-info",
                    stage: "课次资源结构异常",
                },
            ),
            (r#"{"code":0,"data":null}"#, MissingMaterials),
            (r#"{"code":10002,"msg":"登录已过期"}"#, RecordingAuth),
            ("<html>统一身份认证</html>", RecordingAuth),
        ] {
            let stub = Stub {
                requests: RefCell::new(vec![]),
                responses: RefCell::new(vec![response(raw)]),
            };
            let mut s = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
            s.set_recording_token("r".into()).unwrap();
            assert_eq!(s.materials("c", "l").err(), Some(want));
        }
    }
    #[test]
    fn summary_only_failures_preserve_the_actual_cause() {
        for (raw, want) in [
            (
                r#"{"success":false,"result":{"code":5009,"msg":"服务繁忙"}}"#,
                NetworkError::ApiBusinessError {
                    endpoint: "intelligent-summary",
                    code: Some(5009),
                    detail: Some("服务繁忙".into()),
                },
            ),
            (
                r#"{"success":true,"result":{"code":200,"data":{}}}"#,
                NetworkError::ParseError {
                    endpoint: "intelligent-summary",
                    stage: "智学摘要结构异常",
                },
            ),
            (
                r#"{"success":true,"result":{"code":"200","data":[]}}"#,
                NetworkError::MissingMaterials,
            ),
        ] {
            let stub = Stub {
                requests: RefCell::new(vec![]),
                responses: RefCell::new(vec![
                    response(r#"{"code":0,"data":{"resource_guid":"g"}}"#),
                    response(r#"{"code":0,"list":[]}"#),
                    response(r#"{"code":0,"list":[]}"#),
                    response(raw),
                ]),
            };
            let mut s = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
            s.set_recording_token("r".into()).unwrap();
            assert_eq!(s.materials("c", "l").err(), Some(want));
        }
    }

    #[test]
    fn diagnostic_ring_caps_at_twenty_and_orders_newest_first() {
        let mut ring = DiagnosticRing::default();
        for idx in 0..25 {
            ring.push(SchoolDiagnosticEvent {
                timestamp: format!("2026-12-31T00:00:{idx:02}Z"),
                endpoint: format!("ep-{idx}"),
                http_status: Some(200),
                business_code: Some(idx as i64),
                error_kind: "business".into(),
                shape: "obj{code:num}".into(),
                detail: None,
            });
        }
        let recent = ring.recent();
        assert_eq!(recent.len(), MAX_SCHOOL_DIAGNOSTICS);
        assert_eq!(recent[0].endpoint, "ep-24");
        assert_eq!(recent[MAX_SCHOOL_DIAGNOSTICS - 1].endpoint, "ep-5");
    }

    #[test]
    fn diagnostic_shape_and_detail_never_leak_values_tokens_urls_or_student_ids() {
        let payload = json!({
            "code": 4001,
            "msg": "Bearer secret_token_1234567890123456789012345678",
            "data": {
                "resource_guid": "guid-secret-99999999999999999999",
                "video_list": [{"preview_url": "https://resource.msa.buaa.edu.cn/private?token=abc"}],
                "student_id": "23371234"
            },
            "中文动态键": "secret"
        });
        let shape = summarize_json_shape(&payload);
        assert!(shape.contains("code:num"));
        assert!(shape.contains("data:obj{"));
        assert!(shape.contains("video_list:arr[1]"));
        assert!(shape.contains("<key>:str"));
        for forbidden in [
            "secret",
            "Bearer",
            "https://",
            "23371234",
            "guid-secret",
            "中文动态键",
        ] {
            assert!(
                !shape.contains(forbidden),
                "shape leaked {forbidden}: {shape}"
            );
        }
        assert_eq!(
            summarize_raw_shape("<html><title>23371234</title></html>"),
            "html(36B)"
        );
        assert_eq!(sanitize_diagnostic_detail("学号 23371234 无权限"), None);
        assert_eq!(
            sanitize_diagnostic_detail("https://spoc.buaa.edu.cn/secret"),
            None
        );
        assert_eq!(
            sanitize_diagnostic_detail("课程未开放回放权限"),
            Some("课程未开放回放权限".into())
        );
        let redacted_job = redact_diagnostic_text(
            "获取课次资源失败：学号 23371234 / SY2306123 无权限（错误码 4003）",
        );
        assert!(!redacted_job.contains("23371234"));
        assert!(!redacted_job.contains("SY2306123"));
        assert!(redacted_job.contains("4003"));
        assert!(redacted_job.contains("[redacted]"));
    }

    #[test]
    fn school_errors_record_sanitized_diagnostics_in_memory() {
        let stub = Stub {
            requests: RefCell::new(vec![]),
            responses: RefCell::new(vec![response(
                r#"{"code":4003,"msg":"当前课程未开放学生回放","data":{"video_list":[]}}"#,
            )]),
        };
        let mut s = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        s.set_recording_token("r-secret-token-value".into())
            .unwrap();
        let err = s.materials("c", "l").err();
        assert_eq!(
            err,
            Some(NetworkError::ApiBusinessError {
                endpoint: "get-sub-info",
                code: Some(4003),
                detail: Some("当前课程未开放学生回放".into()),
            })
        );
        let events = recent_school_diagnostics();
        let hit = events
            .iter()
            .find(|ev| ev.endpoint == "get-sub-info" && ev.business_code == Some(4003))
            .expect("expected sanitized diagnostic event for get-sub-info");
        assert_eq!(hit.http_status, Some(200));
        assert_eq!(hit.error_kind, "business");
        assert_eq!(hit.detail.as_deref(), Some("当前课程未开放学生回放"));
        assert!(hit.shape.contains("video_list:arr[0]"));
        assert!(!hit.shape.contains("r-secret"));
    }

    #[test]
    fn hangzhou_campus_hzresource_videos_and_slides_survive_empty_transcript() {
        let stub = Stub {
            requests: RefCell::new(vec![]),
            responses: RefCell::new(vec![
                response(
                    r#"{"code":0,"msg":"success","data":{"resource_guid":"98acbd9f2fdf46e6a5d346f7937abe13","duration":"5967","video_list":{"0":{"type":"2","duration":"5964","preview_url":"https://hzresource.msa.buaa.edu.cn/play/ppt.mp4?t=1"},"1":{"type":"3","duration":"5967","preview_url":"https://hzresource.msa.buaa.edu.cn/play/teacher.mp4?t=2"}}}}"#,
                ),
                response(r#"{"code":10002,"msg":"未查询到语音数据","list":[],"total":0}"#),
                response(
                    r#"{"code":0,"msg":"success","total":2,"list":[{"created_sec":0,"content":"{\"pptimgurl\":\"https://hzresource.msa.buaa.edu.cn/play/ai3/ppt/0.jpg\"}"},{"created_sec":56,"content":"{\"pptimgurl\":\"https://hzresource.msa.buaa.edu.cn/play/ai3/ppt/1.jpg\"}"}]}"#,
                ),
                response(
                    r#"{"success":true,"result":{"code":200,"msg":"没有相应数据","data":[]}}"#,
                ),
            ]),
        };
        let mut s = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        s.set_recording_token("r".into()).unwrap();
        let data = s.materials("144922", "5928794").unwrap();
        assert_eq!(data.videos.len(), 2);
        assert!(data.videos.iter().any(|v| {
            v.kind == "PPT" && v.url == "https://hzresource.msa.buaa.edu.cn/play/ppt.mp4"
        }));
        assert!(data.videos.iter().any(|v| {
            v.kind == "教师" && v.url == "https://hzresource.msa.buaa.edu.cn/play/teacher.mp4"
        }));
        assert_eq!(data.slides.len(), 2);
        assert_eq!(
            data.slides[0].url,
            "https://hzresource.msa.buaa.edu.cn/play/ai3/ppt/0.jpg"
        );
        assert!(data.segments.is_empty());
    }

    #[test]
    fn content_save_playback_fallback_recovers_video_when_video_list_is_empty() {
        let stub = Stub {
            requests: RefCell::new(vec![]),
            responses: RefCell::new(vec![response(
                r#"{"code":0,"msg":"success","data":{"resource_guid":"","video_list":[],"content":{"save_playback":{"contents":"http://hzresource.msa.buaa.edu.cn/play/fallback.mp4?sign=abc","contents_duration":3600}}}}"#,
            )]),
        };
        let mut s = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        s.set_recording_token("r".into()).unwrap();
        let data = s
            .materials_with_duration("144922", "5928794", 3600.0)
            .unwrap();
        assert_eq!(data.videos.len(), 1);
        assert_eq!(
            data.videos[0].url,
            "https://hzresource.msa.buaa.edu.cn/play/fallback.mp4"
        );
    }

    #[test]
    fn video_row_skips_blank_preview_url_to_use_alternate_url_field() {
        let stub = Stub {
            requests: RefCell::new(vec![]),
            responses: RefCell::new(vec![response(
                r#"{"code":0,"msg":"success","data":{"resource_guid":"","video_list":[{"type":"2","preview_url":"   ","play_url":"https://hzresource.msa.buaa.edu.cn/play/alt.mp4?t=1","duration":120}]}}"#,
            )]),
        };
        let mut s = SchoolSession::new(stub, "p".into(), "".into(), "01".into()).unwrap();
        s.set_recording_token("r".into()).unwrap();
        let data = s.materials("144922", "5928794").unwrap();
        assert_eq!(data.videos.len(), 1);
        assert_eq!(
            data.videos[0].url,
            "https://hzresource.msa.buaa.edu.cn/play/alt.mp4"
        );
    }
}
