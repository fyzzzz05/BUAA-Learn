use super::*;
use axum::{
    extract::Query,
    response::sse::{Event, KeepAlive, Sse},
};
use buaa_core::{
    assistant::{self, ChatCompletionClient},
    assistant_blocks::{public, reveal},
};
use std::{path::Path as FsPath, time::Duration};
use tokio::sync::watch;

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/model", put(save))
        .route("/api/assistant", get(context))
        .route("/api/assistant/runs", get(list).post(start))
        .route("/api/assistant/runs/{id}/events", get(events))
        .route("/api/assistant/runs/{id}/cancel", post(cancel))
        .route("/api/assistant/runs/{id}/resume", post(resume))
        .route("/api/assistant/usage", get(usage))
        .route("/api/assistant/transcript-context", get(transcript))
        .route("/api/assistant/practice/{id}/reveal", post(practice))
        .route("/api/assistant/materials/{id}", post(materials))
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
fn models(m: &Value) -> Vec<Value> {
    let mut result = vec![];
    for id in std::iter::once(&m["model"])
        .chain(rows(&m["assistant_models"]))
        .map(|v| s(v).trim())
        .filter(|id| !id.is_empty())
    {
        if !result.iter().any(|v: &Value| v["id"] == id) {
            result.push(json!({"id":id}))
        }
    }
    result
}
fn scopes(db: &Store, o: &str) -> Result<Vec<Value>, ApiError> {
    let lessons = db.list(o, Kind::Lesson)?;
    let mut result = vec![];
    for c in db.list(o, Kind::Course)? {
        let id = s(&c["id"]);
        let name = s(&c["name"]);
        let mut ls: Vec<_> = lessons
            .iter()
            .filter(|l| l["course_id"] == id)
            .map(|l| json!({"id":l["id"],"title":l["title"],"date":l["date"],"duration":l["duration"],"has_recording":l["has_recording"]}))
            .collect();
        ls.sort_by(|a, b| s(&a["date"]).cmp(s(&b["date"])));
        result.push(json!({"id":format!("course:{id}"),"course_id":id,"course":name,"label":name,"lessons":ls}));
        for l in ls {
            result.push(json!({"id":format!("lesson:{}",s(&l["id"])),"course_id":id,"course":name,"label":l["title"],"lessons":[l]}))
        }
    }
    Ok(result)
}
fn history(db: &Store, o: &str) -> Result<Vec<Value>, ApiError> {
    let mut h: Vec<_> = db.list(o, Kind::Chat)?.into_iter().map(public).collect();
    for turn in &mut h {
        let request = &turn["material_request"];
        if request["status"] == "fetching" {
            if let Some(id) = request["job"].as_str() {
                if let Some(job) = db.get(o, Kind::Job, id)? {
                    if matches!(s(&job["status"]), "completed" | "failed") {
                        turn["material_request"]["status"] = job["status"].clone();
                        turn["material_request"]["message"] = job["message"].clone();
                    }
                }
            }
        }
    }
    h.sort_by(|a, b| s(&a["created_at"]).cmp(s(&b["created_at"])));
    Ok(h)
}
async fn context(State(state): State<Shared>) -> ApiResult {
    account(state, |db, o| Ok(json!({"scopes":scopes(db,o)?,"models":models(&settings(db,o)?),"history":history(db,o)?}))).await
}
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
pub(super) type Runs = Mutex<HashMap<(String, String), Arc<Run>>>;
pub(super) struct Run {
    tx: watch::Sender<Value>,
    stop: AtomicBool,
    request: Value,
}
fn live(v: &Value) -> bool {
    matches!(s(&v["status"]), "queued" | "running")
}
async fn owner(state: Shared) -> Result<String, ApiError> {
    Ok(s(&account(state, |_, o| Ok(json!(o))).await?.0).to_owned())
}
async fn find(state: &Shared, id: String) -> Result<(String, Arc<Run>), ApiError> {
    let o = owner(state.clone()).await?;
    let run = state
        .assistant_runs
        .lock()
        .map_err(|_| INTERNAL)?
        .get(&(o.clone(), id))
        .cloned()
        .ok_or(MISSING)?;
    Ok((o, run))
}
async fn list(State(state): State<Shared>) -> ApiResult {
    let o = owner(state.clone()).await?;
    let runs = state.assistant_runs.lock().map_err(|_| INTERNAL)?;
    Ok(Json(
        json!({"runs":runs.iter().filter(|((id,_),_)|id==&o).map(|(_,r)|r.tx.borrow().clone()).collect::<Vec<_>>()}),
    ))
}
async fn start(State(state): State<Shared>, body: Result<Json<Value>, JsonRejection>) -> ApiResult {
    let o = owner(state.clone()).await?;
    launch(state, o, body?.0).await
}
async fn launch(state: Shared, o: String, request: Value) -> ApiResult {
    let service = state.clone();
    account(state, move |db, current| {
        if current != o {
            return Err(MISSING);
        }
        let ClientConfig { client, model: default_model } = client_config(&service.data_directory,db,&o)?
            .ok_or(ApiError(StatusCode::BAD_REQUEST, "请先在设置中配置模型和 API Key"))?;
        let m = settings(db, &o)?;
        let model = request["model"].as_str().filter(|v| !v.is_empty()).unwrap_or(&default_model);
        if !models(&m).iter().any(|v| v["id"] == model) || s(&request["question"]).trim().is_empty() {
            return Err(INVALID);
        }
        let scope = scopes(db, &o)?.into_iter().find(|v| v["id"] == request["scope"]).ok_or(INVALID)?;
        let id = token();
        let snapshot = json!({"id":id,"question":request["question"],"scope":scope["id"],"conversation":request["conversation"],"model":model,"status":"queued","progress":{"phase":"retrieval","steps":[]}});
        let mut previous: Vec<_> = history(db, &o)?
            .into_iter()
            .rev()
            .filter(|v| !s(&request["conversation"]).is_empty() && v["conversation"] == request["conversation"] && v["scope"] == scope["id"])
            .take(6)
            .map(|v| json!({"question":v["question"],"answer":v["answer"]}))
            .collect();
        previous.reverse();
        let input = json!({"id":id,"model":model,"practice_answers_hidden":request["practice_answers_hidden"],"prompt":{"scope":scope,"history":previous,"question":request["question"],"entry_lesson":request["entry_lesson"],"replay_range":request["replay_range"],"attachments":request["attachments"]}});
        let run = Arc::new(Run {
            tx: watch::channel(snapshot.clone()).0,
            stop: AtomicBool::new(false),
            request,
        });
        let mut runs = service.assistant_runs.lock().map_err(|_| INTERNAL)?;
        if runs.len() >= 64 {
            runs.retain(|_, r| live(&r.tx.borrow()))
        }
        runs.insert((o.clone(), id), run.clone());
        drop(runs);
        tokio::task::spawn_blocking(move || {
            if let Err(e) = execute(&service, &o, &run, &client, input) {
                run.tx.send_modify(|v| {
                    if live(v) {
                        v["status"] = json!("failed");
                        v["error"] = json!(e)
                    }
                });
            }
        });
        Ok(snapshot)
    })
    .await
}
fn execute(
    state: &Bridge,
    o: &str,
    run: &Run,
    client: &Client,
    input: Value,
) -> Result<(), &'static str> {
    let scope = &input["prompt"]["scope"];
    let db = || {
        let store = state.store.lock().map_err(|_| "本地数据不可用")?;
        if store.get_setting("profile").map_err(|_| "账号不可用")?["owner"] != o {
            return Err("账号已切换");
        }
        Ok(store)
    };
    let mut turn = assistant::run(
        client,
        &input,
        &run.stop,
        |name, args| {
            let store = db()?;
            assistant::tools(
                &store,
                &state.data_directory.join("search-index.sqlite3"),
                o,
                scope,
                name,
                args,
            )
            .map_err(|_| "本地检索失败")
        },
        |p| {
            run.tx.send_modify(|v| {
                if live(v) {
                    v["status"] = json!("running");
                    v["progress"] = p
                }
            })
        },
    )?;
    let mut store = db()?;
    let id = s(&input["id"]);
    for k in [
        "question",
        "conversation",
        "scope",
        "attachments",
        "replay_range",
    ] {
        if !run.request[k].is_null() {
            turn[k] = run.request[k].clone()
        }
    }
    turn["id"] = json!(id);
    turn["model"] = input["model"].clone();
    turn["course"] = scope["course"].clone();
    turn["course_id"] = scope["course_id"].clone();
    turn["scope_label"] = scope["label"].clone();
    turn["created_at"] = json!(Utc::now().to_rfc3339());
    if turn["answer"]["insufficient"].is_string() {
        let missing: Vec<_> = rows(&scope["lessons"])
            .iter()
            .filter(|l| {
                l["has_recording"] == true
                    && match store.get(o, Kind::Material, s(&l["id"])) {
                        Ok(None) => true,
                        Ok(Some(m)) => {
                            rows(&m["segments"]).is_empty()
                                && rows(&m["slides"]).is_empty()
                                && rows(&m["platform_chapters"]).is_empty()
                                && m["platform_summary"].is_null()
                        }
                        Err(_) => false,
                    }
            })
            .collect();
        if !missing.is_empty() {
            turn["material_request"] = json!({"status":"pending","course_id":scope["course_id"],"course":scope["course"],"lessons":missing})
        }
    }
    run.tx.send_modify(|v| {
        if !live(v) {
            return;
        }
        if store.put(o, Kind::Chat, id, &turn).is_err() {
            v["status"] = json!("failed");
            v["error"] = json!("问答保存失败");
            return;
        }
        let record = public(turn);
        v["status"] = json!("completed");
        v["result"] = record.clone();
        v["record"] = record;
    });
    Ok(())
}
async fn cancel(State(state): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let (_, r) = find(&state, id).await?;
    r.tx.send_modify(|v| {
        if live(v) {
            r.stop.store(true, Ordering::Release);
            v["status"] = json!("cancelled")
        }
    });
    let v = r.tx.borrow().clone();
    Ok(Json(v))
}
async fn resume(State(state): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let (o, r) = find(&state, id).await?;
    if !matches!(
        s(&r.tx.borrow()["status"]),
        "interrupted" | "cancelled" | "failed" | "partial"
    ) {
        return Err(INVALID);
    }
    launch(state, o, r.request.clone()).await
}
async fn events(State(state): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let (o, r) = find(&state, id).await?;
    let stream = futures_util::stream::unfold(
        (r.tx.subscribe(), true, false),
        move |(mut rx, first, done)| {
            let state = state.clone();
            let o = o.clone();
            async move {
                if done
                    || (!first && rx.changed().await.is_err())
                    || owner(state).await.ok().as_ref() != Some(&o)
                {
                    return None;
                }
                let v = rx.borrow_and_update().clone();
                Some((Event::default().json_data(&v), (rx, false, !live(&v))))
            }
        },
    );
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}
async fn usage(State(state): State<Shared>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    account(state, move |db, o| {
        let mut result = json!({"model":settings(db,o)?["model"],"context_window":null,"context_used":0,"context_tokens":0,"input_tokens":0,"output_tokens":0});
        for t in history(db, o)? {
            if ["scope", "conversation"].iter().any(|k| q.get(*k).is_some_and(|v| !v.is_empty() && v != s(&t[*k]))) {
                continue;
            }
            result["model"] = t["model"].clone();
            let u = &t["usage"];
            for k in ["input_tokens", "output_tokens"] {
                result[k] = json!(result[k].as_u64().unwrap_or_default().saturating_add(u[k].as_u64().unwrap_or_default()))
            }
            result["context_used"] = u["context_tokens"].clone();
            result["context_tokens"] = u["context_tokens"].clone();
        }
        Ok(result)
    })
    .await
}
#[derive(Deserialize)]
struct Range {
    lesson_id: String,
    start: f64,
    end: Option<f64>,
    pad: Option<f64>,
}
async fn transcript(
    State(state): State<Shared>,
    q: Result<Query<Range>, axum::extract::rejection::QueryRejection>,
) -> ApiResult {
    account(state, move |db, o| {
        let Query(q) = q.map_err(|_| INVALID)?;
        let pad = q.pad.unwrap_or(30.).max(0.);
        let m = db.get(o, Kind::Material, &q.lesson_id)?.ok_or(MISSING)?;
        Ok(json!({"segments":assistant::window(&m,q.start-pad,q.end.unwrap_or(q.start)+pad)}))
    })
    .await
}
async fn practice(State(state): State<Shared>, Path(id): Path<String>) -> ApiResult {
    account(state, move |db, o| {
        let mut t = db.get(o, Kind::Chat, &id)?.ok_or(MISSING)?;
        reveal(&mut t);
        db.put(o, Kind::Chat, &id, &t)?;
        Ok(json!({"record_id":id,"answer":t["answer"],"citations":t["citations"],"ui_blocks":t["ui_blocks"]}))
    })
    .await
}
async fn materials(
    State(state): State<Shared>,
    Path(id): Path<String>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult {
    let turn_id = id.clone();
    let Json(plan) = account(state.clone(), move |db, o| {
        let approve = body?.0["approve"].as_bool().ok_or(INVALID)?;
        let mut t = db.get(o, Kind::Chat, &turn_id)?.ok_or(MISSING)?;
        let r = &mut t["material_request"];
        if !matches!(s(&r["status"]), "pending" | "failed") {
            return Err(INVALID);
        }
        r["status"] = json!(if approve { "fetching" } else { "declined" });
        db.put(o, Kind::Chat, &turn_id, &t)?;
        Ok(json!({"owner":o,"request":t["material_request"]}))
    })
    .await?;
    let r = &plan["request"];
    if r["status"] == "declined" {
        return Ok(Json(r.clone()));
    }
    let batch = crate::auth::Batch {
        scope: Some("selected".into()),
        lesson_ids: rows(&r["lessons"])
            .iter()
            .map(|l| s(&l["id"]).into())
            .collect(),
        ..Default::default()
    };
    let result = queue(
        state.clone(),
        Work::Batch(
            s(&r["course_id"]).into(),
            batch,
            state.data_directory.clone(),
            s(&plan["owner"]).into(),
        ),
    )
    .await;
    account(state, move |db, o| {
        if plan["owner"] != o {
            return Err(MISSING);
        }
        let mut t = db.get(o, Kind::Chat, &id)?.ok_or(MISSING)?;
        match result {
            Ok((_, Json(job))) => t["material_request"]["job"] = job["id"].clone(),
            Err(err) => {
                t["material_request"]["status"] = json!("failed");
                db.put(o, Kind::Chat, &id, &t)?;
                return Err(err);
            }
        }
        db.put(o, Kind::Chat, &id, &t)?;
        Ok(t["material_request"].clone())
    })
    .await
}
