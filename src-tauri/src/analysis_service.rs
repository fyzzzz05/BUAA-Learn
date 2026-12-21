//! Single entry point for explicitly requested and scheduled timeline notes.
use super::*;
use buaa_core::{
    analysis_pipeline::{self, AnalysisInput, LessonInfo},
    assistant::ChatCompletionClient,
    extraction::Model,
    learning::{self, LearningError, Provider},
};
use model_service::ClientConfig;

const NO_MODEL: ApiError = ApiError(StatusCode::BAD_REQUEST, "请先在设置中配置模型");
const NO_TEXT: ApiError = ApiError(StatusCode::BAD_REQUEST, "请先获取课堂字幕");
const CHANGED: &str = "材料已更新，请重新生成笔记";
const CANCELLED: &str = "账号、模型或自动化设置已变更，已停止生成笔记";

pub(super) fn listen(
    s: &Shared,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<crate::auth::MaterialEvent>,
) {
    let weak = Arc::downgrade(s);
    tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            let Some(state) = weak.upgrade() else { break };
            if event.reason == FetchReason::Automation {
                let _ = enqueue(
                    state.clone(),
                    event.lesson.clone(),
                    Some(event.owner.clone()),
                )
                .await;
            }
            clues_service::refine_material(state, event.owner, event.lesson).await;
        }
    });
}

pub(super) async fn analyze(
    State(s): State<Shared>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    enqueue(s, id, None)
        .await
        .map(|job| (StatusCode::ACCEPTED, job))
}

fn enabled(db: &Store, owner: &str, cid: &str) -> bool {
    db.get(owner, Kind::Automation, cid)
        .ok()
        .flatten()
        .is_some_and(|v| v["enabled"] == true && v["auto_analyze"] == true)
}

async fn enqueue(s: Shared, id: String, expected: Option<String>) -> ApiResult {
    let automatic = expected.is_some();
    let root = s.data_directory.clone();
    let Json((owner, record, config)) = database(s.clone(), move |db, owner, _| {
        if owner.is_empty() || expected.as_deref().is_some_and(|v| v != owner) {
            return Err(UNAUTHORIZED_OWNER);
        }
        let lesson = db.get(owner, Kind::Lesson, &id)?.ok_or(MISSING)?;
        let course = lesson["course_id"].as_str().ok_or(MISSING)?;
        if automatic && (!enabled(db, owner, course) || db.get(owner, Kind::Analysis, &id)?.is_some()) {
            return Ok((owner.to_owned(), Value::Null, None));
        }
        if let Some(job) = job_service::active(db, owner, "analyze", &id)? {
            return Ok((owner.to_owned(), job, None));
        }
        let material = db.get(owner, Kind::Material, &id)?
            .filter(|m| !rows(&m["segments"]).is_empty() && m["digest"].is_string())
            .ok_or(NO_TEXT)?;
        let config = model_service::client_config(&root, db, owner)?.ok_or(NO_MODEL)?;
        let key = token();
        let now = Utc::now();
        let job = json!({
            "id": key, "kind": "analyze", "target": id, "course_id": course,
            "digest": material["digest"], "model": config.model, "automatic": automatic,
            "status": "queued", "message": "等待生成时间轴笔记", "created_at": now, "updated_at": now
        });
        db.put(owner, Kind::Job, &key, &job)?;
        Ok((owner.to_owned(), job, Some(config)))
    }).await?;
    if let Some(config) = config {
        let mut job = record.clone();
        tokio::spawn(async move {
            // Never hold the database or the school session while waiting for the provider.
            let Ok(_slot) = s.analysis_slot.acquire().await else {
                return;
            };
            let state = s.clone();
            let next = job.clone();
            let account = owner.clone();
            let result = tokio::task::spawn_blocking(move || run(&state, &account, next, config))
                .await
                .unwrap_or_else(|_| Err("笔记任务中断".into()));
            match result {
                Ok(()) => update(&s, &owner, &mut job, "completed", "时间轴笔记已生成"),
                Err(e) => update(&s, &owner, &mut job, "failed", &e),
            }
        });
    }
    Ok(Json(record))
}

fn update(s: &Bridge, owner: &str, job: &mut Value, status: &str, message: &str) {
    if let Ok(mut db) = s.store.lock() {
        let _ = job_service::update(&mut db, owner, job, status, message);
    }
}

struct NoteModel<'a> {
    config: ClientConfig,
    state: &'a Bridge,
    owner: &'a str,
    course: &'a str,
    automatic: bool,
}
impl NoteModel<'_> {
    fn current(&self, db: &Store) -> bool {
        db.get_setting("profile")
            .is_ok_and(|p| p["owner"] == self.owner)
            && model_service::client_config(&self.state.data_directory, db, self.owner)
                .is_ok_and(|cfg| cfg.as_ref() == Some(&self.config))
            && (!self.automatic || enabled(db, self.owner, self.course))
    }
}
impl Model for NoteModel<'_> {
    fn complete(
        &mut self,
        system: &str,
        prompt: &str,
        name: &str,
        schema: &Value,
    ) -> Result<Value, LearningError> {
        // Check session state before taking the store lock. Logout also takes locks in this order.
        if (self.automatic && !self.state.auth.can_fetch_course(self.owner))
            || !self.state.store.lock().is_ok_and(|db| self.current(&db))
        {
            return Err(LearningError::Failed);
        }
        let provider = Provider::ChatCompletions;
        let body = learning::request_body(
            provider,
            &self.config.model,
            system,
            prompt,
            Some((name, schema.clone())),
        )?;
        let result = self
            .config
            .client
            .complete(body)
            .map_err(|_| LearningError::Failed)?;
        learning::parse_response(provider, &result.to_string())
    }
}

fn run(s: &Bridge, owner: &str, mut job: Value, config: ClientConfig) -> Result<(), String> {
    let cid = job["course_id"].as_str().ok_or(MISSING.1)?.to_owned();
    let id = job["target"].as_str().ok_or(MISSING.1)?.to_owned();
    let (mut model, input) = {
        let db = s.store.lock().map_err(|_| INTERNAL.1)?;
        let model = NoteModel {
            config,
            state: s,
            owner,
            course: &cid,
            automatic: job["automatic"] == true,
        };
        if !model.current(&db) {
            return Err(CANCELLED.into());
        }
        let get = |k, id: &str| {
            db.get(owner, k, id)
                .map_err(|_| INTERNAL.1)?
                .ok_or(MISSING.1)
        };
        let lesson = get(Kind::Lesson, &id)?;
        let course = get(Kind::Course, &cid)?;
        let m = get(Kind::Material, &id)?;
        if lesson["course_id"] != cid || m["digest"] != job["digest"] {
            return Err(CHANGED.into());
        }
        let input = AnalysisInput {
            lesson: LessonInfo {
                id,
                course_id: cid.clone(),
                course_name: course["name"].as_str().ok_or(MISSING.1)?.into(),
                title: lesson["title"].as_str().ok_or(MISSING.1)?.into(),
                duration: m["duration"].as_f64().unwrap_or_default(),
            },
            materials: serde_json::from_value(m).map_err(|_| NO_TEXT.1)?,
            model: model.config.model.clone(),
            created_at: Utc::now().to_rfc3339(),
        };
        (model, input)
    };
    let mut result = analysis_pipeline::analyze(&mut model, &input, |msg| {
        update(s, owner, &mut job, "running", msg)
    })
    .map_err(|e| e.to_string())?;
    // Keep enough provenance to reconcile confirmed clues without loading the transcript on every state read.
    for field in ["assignments", "notices"] {
        let starts: Vec<Vec<f64>> = rows(&result[field])
            .iter()
            .map(|item| {
                rows(&item["evidence_ids"])
                    .iter()
                    .filter_map(|id| result["evidence"][id.as_str()?]["start"].as_f64())
                    .collect()
            })
            .collect();
        for (i, times) in starts.into_iter().enumerate() {
            result[field][i]["source_starts"] = json!(times);
        }
    }
    let mut db = s.store.lock().map_err(|_| INTERNAL.1)?;
    if !model.current(&db) {
        return Err(CANCELLED.into());
    }
    db.save_analysis_checked(owner, &result, Some(&input.materials.digest))
        .map_err(|e| {
            if matches!(e, StoreError::MaterialsChanged) {
                CHANGED
            } else {
                INTERNAL.1
            }
        })?;
    Ok(())
}
