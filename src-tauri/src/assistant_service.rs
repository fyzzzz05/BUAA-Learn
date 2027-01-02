use super::local_providers::{settings, LocalClient};
use super::model_service::client_config;
use super::*;
use axum::{
    extract::Query,
    response::sse::{Event, KeepAlive, Sse},
};
use buaa_core::{
    assistant,
    assistant_blocks::{attachment_names, public, reveal},
};
use tokio::sync::watch;

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/assistant/diagnostics", get(diagnostics))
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

const INVALID: ApiError = ApiError(StatusCode::BAD_REQUEST, "参数无效");
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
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
    account(state, |db, o| {
        let m=settings(db,o)?;
        Ok(json!({"local_provider":m["provider"],"scopes":scopes(db,o)?,"models":models(&m),"history":history(db,o)?}))
    }).await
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
// Persisted turns survive restarts. Live runs also include failures and cancellations.
// Return only the fields the diagnostics panel displays, never prompt attachments or answers.
async fn diagnostics(State(state): State<Shared>) -> ApiResult {
    account(state.clone(), move |db, owner| {
        let project = |v: &Value| {
            json!({"id":v["id"],"question":v["question"],"model":v["model"],
                "status":v["status"].as_str().unwrap_or("completed"),
                "requests":v["progress"]["model_requests"],"error":v["error"]})
        };
        let mut result = Vec::new();
        {
            let runs = state.assistant_runs.lock().map_err(|_| INTERNAL)?;
            for ((o, _), run) in runs.iter() {
                if o != owner {
                    continue;
                }
                let current = run.tx.borrow();
                if current["status"] != "completed" {
                    result.push(project(&current));
                }
            }
        }
        result.extend(db.chat_diagnostics(owner)?);
        Ok(json!({"runs":result}))
    })
    .await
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
// The WebView uses base64 for transport. Send readable text to the chat model,
// keeping the original request intact so a cancelled run can be resumed.
fn prompt_attachments(input: &Value) -> Result<Value, ApiError> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut items = input.clone();
    if let Some(files) = items.as_array_mut() {
        for file in files {
            let name = s(&file["name"]);
            let ext = name
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if matches!(ext.as_str(), "txt" | "csv" | "md") {
                let bytes = STANDARD
                    .decode(file["data"].as_str().ok_or(INVALID)?)
                    .map_err(|_| INVALID)?;
                let content = String::from_utf8(bytes)
                    .map_err(|_| ApiError(StatusCode::BAD_REQUEST, "文本附件请使用 UTF-8 编码"))?;
                *file = json!({"name":name,"text":content});
            }
        }
    }
    Ok(items)
}

#[test]
fn prompt_uses_text_without_changing_the_retry_payload() {
    let input = json!([{"name":"课堂.MD","data":"RW5nbGlzaA=="}]);
    let files = prompt_attachments(&input).map_err(|e| e.1).unwrap();
    assert_eq!(files, json!([{"name":"课堂.MD","text":"English"}]));
    assert_eq!(input[0]["data"], "RW5nbGlzaA==");
    assert!(prompt_attachments(&json!([{"name":"a.csv","data":"!"}])).is_err());
}

async fn launch(state: Shared, o: String, request: Value) -> ApiResult {
    let attachments = prompt_attachments(&request["attachments"])?;
    let service = state.clone();
    account(state, move |db, current| {
        if current != o {
            return Err(MISSING);
        }
        let m = settings(db, &o)?;
        let provider = s(&m["provider"]).to_owned();
        let client = if provider.is_empty() {
            Some(client_config(&service.data_directory,db,&o)?
                .ok_or(ApiError(StatusCode::BAD_REQUEST, "请先在设置中配置模型服务"))?.client)
        } else { None };
        let default_model = s(&m["model"]);
        let model = request["model"].as_str().filter(|v| !v.is_empty()).unwrap_or(default_model);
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
        let memory = study_memory::context(db,&o,s(&scope["course_id"]))?;
        let input = json!({
            "id":id, "model":model, "practice_answers_hidden":request["practice_answers_hidden"],
            "prompt":{
                "study_memory":memory, "scope":scope, "history":previous, "question":request["question"],
                "entry_lesson":request["entry_lesson"], "replay_range":request["replay_range"],
                "attachments":attachments
            }
        });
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
            let local = LocalClient { provider: &provider, stop: &run.stop };
            let transport: &dyn assistant::ChatCompletionClient = match &client {
                Some(api) => api,
                None => &local,
            };
            if let Err(e) = execute(&service, &o, &run, transport, input) {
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
    client: &dyn assistant::ChatCompletionClient,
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
    for k in ["question", "conversation", "scope", "replay_range"] {
        if !run.request[k].is_null() {
            turn[k] = run.request[k].clone()
        }
    }
    turn["attachments"] = attachment_names(&run.request["attachments"]);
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
