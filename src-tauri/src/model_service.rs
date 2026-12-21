//! Per-account model settings and transport shared by notes, clues and course Q&A.
use super::*;
use buaa_core::assistant::ChatCompletionClient;
use std::{path::Path as FsPath, time::Duration};

pub(super) fn routes() -> Router<Shared> {
    Router::new().route("/api/model", put(save))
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
    has_key
        || url::Url::parse(url).is_ok_and(|url| match url.host() {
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
            let path = key_path(&root);
            let dir = path.parent().ok_or(INTERNAL)?;
            std::fs::create_dir_all(dir).map_err(|_| INTERNAL)?;
            let mut keys: Value = match std::fs::read(&path) {
                Ok(b) => serde_json::from_slice(&b).map_err(|_| INTERNAL)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => json!({}),
                _ => return Err(INTERNAL),
            };
            keys.as_object_mut().ok_or(INTERNAL)?.insert(o.into(), json!(k));
            let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| INTERNAL)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                tmp.as_file().set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(|_| INTERNAL)?;
            }
            serde_json::to_writer(&mut tmp, &keys).map_err(|_| INTERNAL)?;
            tmp.as_file().sync_all().map_err(|_| INTERNAL)?;
            tmp.persist(path).map_err(|_| INTERNAL)?;
        }
        db.set_setting("model_owner", &json!(o))?;
        db.set_setting("model", &m)?;
        db.put(o, Kind::Meta, "assistant_model", &m)?;
        Ok(config(&root, &m, o))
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
