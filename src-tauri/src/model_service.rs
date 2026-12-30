//! Per-account model settings and transport shared by notes, clues and course Q&A.
use super::*;
use buaa_core::assistant::ChatCompletionClient;
use std::{path::Path as FsPath, time::Duration};

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/model", put(save).delete(clear))
        .route("/api/model/test", post(test_model))
        .route("/api/model/models", post(list_models))
}
const DEFAULT: &str = "https://api.openai.com/v1";
const INVALID: ApiError = ApiError(StatusCode::BAD_REQUEST, "参数无效");
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn key_path(root: &FsPath) -> PathBuf {
    root.join("sessions/model-api-key.json")
}
fn key(root: &FsPath, owner: &str, model: &Value) -> String {
    if owner.is_empty() || model["use_saved_key"] == false {
        return String::new();
    }
    let v: Value = std::fs::read(key_path(root))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    s(&v[owner]).to_owned()
}
fn base(m: &Value) -> &str {
    let b = s(&m["base_url"]).trim().trim_end_matches('/');
    if b.is_empty() {
        DEFAULT
    } else {
        b
    }
}
fn valid_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && url::Url::parse(url).is_ok_and(|parsed| {
            parsed.has_host()
                && parsed.username().is_empty()
                && parsed.password().is_none()
                && parsed.query().is_none()
                && parsed.fragment().is_none()
        })
}

fn model_ready(url: &str, model: &str, has_key: bool) -> bool {
    if model.is_empty() || !valid_url(url) {
        return false;
    }
    has_key || is_loopback(url)
}
fn is_loopback(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    })
}

#[derive(PartialEq, Eq)]
pub(super) struct ClientConfig {
    pub model: String,
    pub client: Client,
}

pub(super) fn client_config(
    root: &FsPath,
    db: &Store,
    o: &str,
) -> Result<Option<ClientConfig>, ApiError> {
    let m = settings(db, o)?;
    let model = s(&m["model"]).trim();
    let url = base(&m);
    let key = key(root, o, &m);
    if !model_ready(url, model, !key.trim().is_empty()) {
        return Ok(None);
    }
    Ok(Some(ClientConfig {
        model: model.into(),
        client: Client {
            url: url.into(),
            key,
        },
    }))
}
pub(super) fn config(root: &FsPath, m: &Value, o: &str) -> Value {
    let has = !key(root, o, m).trim().is_empty();
    let model = s(&m["model"]).trim();
    json!({"ready":model_ready(base(m), model, has),"base_url":base(m),"model":model,"assistant_models":rows(&m["assistant_models"]).iter().filter_map(Value::as_str).collect::<Vec<_>>(),"has_key":has,"has_api_key":has})
}
#[derive(Deserialize)]
struct Settings {
    base_url: String,
    model: String,
    api_key: Option<String>,
    assistant_models: Option<Vec<String>>,
}
fn update_saved_key(root: &FsPath, owner: &str, supplied: Option<&str>) -> Result<(), ApiError> {
    let path = key_path(root);
    let mut keys: Value = match std::fs::read(&path) {
        Ok(b) => serde_json::from_slice(&b).map_err(|_| INTERNAL)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if supplied.is_none() {
                return Ok(());
            }
            json!({})
        }
        _ => return Err(INTERNAL),
    };
    let map = keys.as_object_mut().ok_or(INTERNAL)?;
    match supplied {
        Some(k) => {
            map.insert(owner.into(), json!(k));
        }
        None => {
            if map.remove(owner).is_none() {
                return Ok(());
            }
        }
    }
    let dir = path.parent().ok_or(INTERNAL)?;
    std::fs::create_dir_all(dir).map_err(|_| INTERNAL)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| INTERNAL)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|_| INTERNAL)?;
    }
    serde_json::to_writer(&mut tmp, &keys).map_err(|_| INTERNAL)?;
    tmp.as_file().sync_all().map_err(|_| INTERNAL)?;
    tmp.persist(path).map_err(|_| INTERNAL)?;
    Ok(())
}

async fn save(
    State(state): State<Shared>,
    body: Result<Json<Settings>, JsonRejection>,
) -> ApiResult {
    let root = state.data_directory.clone();
    account(state, move |db, o| {
        let Json(input) = body?;
        let model = input.model.trim();
        let url = if input.base_url.trim().is_empty() { DEFAULT } else { input.base_url.trim().trim_end_matches('/') };
        if model.is_empty() || !valid_url(url) {
            return Err(INVALID);
        }
        let supplied = input.api_key.as_deref().map(str::trim).filter(|k| !k.is_empty());
        // An empty field may retain a key only for the same endpoint.
        let previous = settings(db, o)?;
        let use_saved_key = supplied.is_some()
            || (url == base(&previous) && previous["use_saved_key"] != false);
        let m = json!({"base_url":url,"model":model,"assistant_models":input.assistant_models.unwrap_or_default(),"use_saved_key":use_saved_key});
        if let Some(k) = supplied {
            update_saved_key(&root, o, Some(k))?;
        }
        db.set_setting("model_owner", &json!(o))?;
        db.set_setting("model", &m)?;
        db.put(o, Kind::Meta, "assistant_model", &m)?;
        Ok(config(&root, &m, o))
    })
    .await
}

async fn clear(State(state): State<Shared>) -> ApiResult {
    let root = state.data_directory.clone();
    account(state, move |db, o| {
        update_saved_key(&root, o, None)?;
        let cleared = json!({"base_url":"","model":"","assistant_models":[],"use_saved_key":false});
        let legacy_owner = db.get_setting("model_owner")?;
        if legacy_owner.is_null() || legacy_owner.as_str() == Some(o) {
            db.set_setting("model_owner", &json!(o))?;
            db.set_setting("model", &cleared)?;
        }
        db.put(o, Kind::Meta, "assistant_model", &cleared)?;
        Ok(config(&root, &cleared, o))
    })
    .await
}
pub(super) fn settings(db: &Store, o: &str) -> Result<Value, ApiError> {
    if o.is_empty() {
        return Ok(Value::Null);
    }
    if let Some(m) = db.get(o, Kind::Meta, "assistant_model")? {
        return Ok(m);
    }
    if db.get_setting("model_owner")?.is_string() {
        return Ok(Value::Null);
    }
    Ok(db.get_setting("model")?)
}
#[derive(PartialEq, Eq)]
pub(super) struct Client {
    url: String,
    key: String,
}
impl ChatCompletionClient for Client {
    fn complete(&self, body: Value) -> Result<Value, &'static str> {
        let request = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|_| "无法初始化模型客户端")?
            .post(format!("{}/chat/completions", self.url));
        let request = if self.key.is_empty() {
            request
        } else {
            request.bearer_auth(&self.key)
        };
        request
            .json(&body)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json())
            .map_err(|_| "模型请求失败，请检查地址、密钥和模型名称")
    }
}

#[derive(Deserialize)]
struct ProbeInput {
    base_url: String,
    #[serde(default)]
    model: String,
    api_key: Option<String>,
}
type ProbeBody = Result<Json<ProbeInput>, JsonRejection>;

async fn test_model(State(state): State<Shared>, body: ProbeBody) -> ApiResult {
    probe(state, body, Probe::Chat).await
}
async fn list_models(State(state): State<Shared>, body: ProbeBody) -> ApiResult {
    probe(state, body, Probe::Models).await
}

#[derive(Clone, Copy, PartialEq)]
enum Probe {
    Chat,
    Models,
}

async fn probe(state: Shared, body: ProbeBody, kind: Probe) -> ApiResult {
    let root = state.data_directory.clone();
    // Resolve the account and its key atomically, then drop the store lock before HTTP.
    let Json((client, model)) = database(state, move |db, owner, _| {
        if owner.is_empty() {
            return Err(UNAUTHORIZED_OWNER);
        }
        let Json(input) = body?;
        let url = input.base_url.trim().trim_end_matches('/').to_owned();
        let mut token = input.api_key.unwrap_or_default().trim().to_owned();
        if token.is_empty() {
            let previous = settings(db, owner)?;
            if url == base(&previous) {
                token = key(&root, owner, &previous).trim().to_owned();
            }
        }
        Ok((Client { url, key: token }, input.model.trim().to_owned()))
    })
    .await?;
    if !valid_url(&client.url) {
        return Ok(Json(kind.result(
            "invalid_url",
            "请填写有效的服务地址（http:// 或 https://）",
            None,
            0,
        )));
    }
    if kind == Probe::Chat && model.is_empty() {
        return Ok(Json(kind.result(
            "invalid_model",
            "请先填写或选择一个模型名称",
            None,
            0,
        )));
    }
    if client.key.is_empty() && !is_loopback(&client.url) {
        return Ok(Json(kind.result(
            "missing_key",
            "请先填写 API Key",
            None,
            0,
        )));
    }
    tokio::task::spawn_blocking(move || Json(kind.run(client, &model)))
        .await
        .map_err(|_| INTERNAL)
}

impl Probe {
    fn result(self, status: &str, message: &str, code: Option<u16>, elapsed: u128) -> Value {
        let mut value =
            json!({"ok":status=="ok","status":status,"message":message,"http_status":code});
        match self {
            Self::Chat => value["latency_ms"] = json!(elapsed),
            Self::Models => value["models"] = json!([]),
        }
        value
    }

    fn request(self, client: Client, model: &str) -> reqwest::Result<reqwest::blocking::Response> {
        let http = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(if self == Self::Chat {
                20
            } else {
                15
            }))
            .build()?;
        let mut request = match self {
            Self::Chat => http.post(format!("{}/chat/completions", client.url)).json(
                &json!({"model":model,"messages":[{"role":"user","content":"Hi"}],"max_tokens":16}),
            ),
            Self::Models => http.get(format!("{}/models", client.url)),
        };
        if !client.key.is_empty() {
            request = request.bearer_auth(client.key);
        }
        request.send()
    }

    fn run(self, client: Client, model: &str) -> Value {
        let start = std::time::Instant::now();
        let mut code = None;
        let response = self.request(client, model).and_then(|r| {
            let status = r.status().as_u16();
            code = Some(status);
            if r.status().is_success() || (self == Self::Chat && status == 400) {
                r.bytes()
                    .map(|b| (status, serde_json::from_slice::<Value>(&b).ok()))
            } else {
                Ok((status, None))
            }
        });
        let elapsed = start.elapsed().as_millis();
        let result = |status: &str, message: &str| self.result(status, message, code, elapsed);
        match response {
            Err(e) if e.is_timeout() => result(
                "timeout",
                match self {
                    Self::Chat => "连接超时，请检查网络或服务地址",
                    Self::Models => "获取模型列表超时，可手动输入模型 ID",
                },
            ),
            Err(_) => result("unreachable", "无法连接到该服务地址，请检查网络与地址"),
            Ok((401 | 403, _)) => result(
                "auth_error",
                match self {
                    Self::Chat => "API Key 无效或无权访问该模型",
                    Self::Models => "API Key 无效或无权访问模型列表",
                },
            ),
            Ok((429, _)) => result(
                "rate_limited",
                "请求被限流或账号额度不足，请稍后重试或检查服务商余额",
            ),
            Ok((404 | 405 | 501, _)) if self == Self::Models => {
                result("unavailable", "该服务未开放模型列表接口，可手动输入模型 ID")
            }
            Ok((404, _)) => result(
                "not_found",
                "接口地址或模型名称不存在，请检查服务地址与模型 ID",
            ),
            Ok((400, body)) if self == Self::Chat => {
                if body.as_ref().is_some_and(invalid_model_error) {
                    result("not_found", "模型名称无效或当前账号不可用，请检查模型 ID")
                } else {
                    result(
                        "http_error",
                        "服务拒绝了请求（HTTP 400），请检查模型名称与服务地址",
                    )
                }
            }
            Ok((200..=299, body)) if self == Self::Models => {
                let Some(body) = body else {
                    return result(
                        "unavailable",
                        "该服务未开放标准模型列表接口，可手动输入模型 ID",
                    );
                };
                let models = model_ids(&body);
                let message = if models.is_empty() {
                    "未获取到可用模型，可手动输入模型 ID".to_owned()
                } else {
                    format!("已获取 {} 个可用模型", models.len())
                };
                let mut value = result("ok", &message);
                value["models"] = json!(models);
                value
            }
            Ok((200..=299, body)) => {
                if body.is_some_and(|v| {
                    v["choices"].is_array() || v.get("id").is_some() || v.get("object").is_some()
                }) {
                    result("ok", "连接成功")
                } else {
                    result(
                        "invalid_response",
                        "服务返回格式异常，请确认服务地址指向 OpenAI 兼容接口",
                    )
                }
            }
            Ok((code, _)) => result(
                "http_error",
                &match self {
                    Self::Chat => format!("服务返回异常（HTTP {code}），请检查地址或稍后重试"),
                    Self::Models => format!("服务返回异常（HTTP {code}），可手动输入模型 ID"),
                },
            ),
        }
    }
}

fn invalid_model_error(body: &Value) -> bool {
    let message = body
        .pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| body["message"].as_str())
        .or_else(|| body["error"].as_str())
        .unwrap_or_default()
        .to_lowercase()
        .replace(['_', '-'], " ");
    (message.contains("model") || message.contains("模型"))
        && [
            "invalid",
            "not found",
            "unknown",
            "does not exist",
            "不存在",
            "无效",
            "未知",
        ]
        .iter()
        .any(|term| message.contains(term))
}

fn model_ids(body: &Value) -> Vec<&str> {
    let mut ids: Vec<_> = rows(&body["data"])
        .iter()
        .map(|v| s(&v["id"]).trim())
        .filter(|id| !id.is_empty())
        .collect();
    if ids.is_empty() {
        ids.extend(rows(&body["models"]).iter().filter_map(|v| {
            ["id", "name"]
                .into_iter()
                .map(|field| s(&v[field]).trim())
                .find(|id| !id.is_empty())
        }));
    }
    ids.sort_unstable();
    ids.dedup();
    ids.truncate(500);
    ids
}
