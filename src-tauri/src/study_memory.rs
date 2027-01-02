//! Explicit per-course notes, separate from transcripts, verified evidence and chat history.
use super::*;
const INVALID_NOTE: ApiError = ApiError(StatusCode::BAD_REQUEST, "学习记忆无效或超过 2000 字");
const CONFLICT: ApiError = ApiError(StatusCode::CONFLICT, "学习记忆有更新，请重新读取后再保存");

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/study-memory/{course}", get(read).put(save))
        .route("/api/study-memory/shared", get(shared).post(append))
}

fn key(course: &str) -> String {
    format!("study_memory:{course}")
}
fn note(db: &Store, owner: &str, course: &str) -> Result<Value, ApiError> {
    if db.get(owner, Kind::Course, course)?.is_none() {
        return Err(MISSING);
    }
    Ok(db
        .get(owner, Kind::Meta, &key(course))?
        .unwrap_or_else(|| json!({"text":"","shared":false,"revision":""})))
}
pub(super) fn context(db: &Store, owner: &str, course: &str) -> Result<Value, ApiError> {
    let n = note(db, owner, course)?;
    Ok(n["text"].clone())
}
fn write(
    db: &mut Store,
    owner: &str,
    course: &str,
    text: &str,
    shared: bool,
) -> Result<Value, ApiError> {
    if text.chars().count() > 2000 {
        return Err(INVALID_NOTE);
    }
    let record = json!({"text":text,"shared":shared,"revision":token()});
    db.put(owner, Kind::Meta, &key(course), &record)?;
    Ok(record)
}
async fn read(
    State(state): State<Shared>,
    axum::extract::Path(course): axum::extract::Path<String>,
) -> ApiResult {
    account(state, move |db, o| note(db, o, &course)).await
}
async fn save(
    State(state): State<Shared>,
    axum::extract::Path(course): axum::extract::Path<String>,
    Json(v): Json<Value>,
) -> ApiResult {
    account(state, move |db, o| {
        if note(db, o, &course)?["revision"] != v["revision"] {
            return Err(CONFLICT);
        }
        write(
            db,
            o,
            &course,
            v["text"].as_str().ok_or(INVALID_NOTE)?.trim(),
            v["shared"].as_bool().ok_or(INVALID_NOTE)?,
        )
    })
    .await
}
async fn shared(State(state): State<Shared>) -> ApiResult {
    account(state, |db, o| {
        let mut notes = vec![];
        for course in db.list(o, Kind::Course)? {
            let Some(id) = course["id"].as_str() else {
                continue;
            };
            if let Some(n) = db.get(o, Kind::Meta, &key(id))? {
                if n["shared"] == true {
                    notes.push(
                        json!({"course":course["name"],"text":n["text"],"revision":n["revision"]}),
                    );
                }
            }
        }
        Ok(json!({"notes":notes}))
    })
    .await
}
async fn append(State(state): State<Shared>, Json(v): Json<Value>) -> ApiResult {
    account(state, move |db, o| {
        let text = v["text"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or(INVALID_NOTE)?;
        let revision = v["revision"]
            .as_str()
            .filter(|r| !r.is_empty())
            .ok_or(INVALID_NOTE)?;
        for course in db.list(o, Kind::Course)? {
            let Some(id) = course["id"].as_str() else {
                continue;
            };
            let Some(n) = db.get(o, Kind::Meta, &key(id))? else {
                continue;
            };
            if n["shared"] == true && n["revision"] == revision {
                let previous = n["text"].as_str().unwrap_or_default();
                let merged = format!("{previous}\n{text}");
                return write(db, o, id, merged.trim(), true);
            }
        }
        Err(CONFLICT)
    })
    .await
}
