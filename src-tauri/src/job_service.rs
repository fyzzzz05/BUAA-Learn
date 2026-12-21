//! Job identity and lifecycle are shared by school, notes and file workers.
use super::*;

pub(crate) fn active(
    db: &Store,
    owner: &str,
    kind: &str,
    target: &str,
) -> Result<Option<Value>, StoreError> {
    Ok(db.recent_jobs(owner)?.into_iter().find(|j| {
        j["kind"] == kind
            && j["target"] == target
            && matches!(j["status"].as_str(), Some("queued" | "running"))
    }))
}

pub(crate) fn update(
    db: &mut Store,
    owner: &str,
    job: &mut Value,
    status: &str,
    message: &str,
) -> Result<(), StoreError> {
    job["status"] = json!(status);
    job["message"] = json!(message);
    job["updated_at"] = json!(Utc::now());
    db.put(
        owner,
        Kind::Job,
        job["id"].as_str().ok_or(StoreError::InvalidIdentifier)?,
        job,
    )
}

pub(super) async fn queue(s: Shared, w: Work) -> Result<(StatusCode, Json<Value>), ApiError> {
    tokio::task::spawn_blocking(move || {
        s.sync
            .enqueue(w)
            .map(|v| (StatusCode::ACCEPTED, Json(v)))
            .map_err(|m| ApiError(StatusCode::UNAUTHORIZED, m))
    })
    .await
    .map_err(|_| INTERNAL)?
}
pub(super) async fn jobs(State(state): State<Shared>) -> ApiResult {
    account(state, |db, o| {
        Ok(json!({"owner":o,"jobs":db.recent_jobs(o)?}))
    })
    .await
}
