use super::*;
use axum::extract::Query;
use buaa_core::search::{self, Filter};

const HISTORY: &str = "search_history";
const BOOKMARKS: &str = "search_bookmarks";
const INVALID: ApiError = ApiError(StatusCode::BAD_REQUEST, "搜索参数或收藏片段无效");

fn read(store: &Store, owner: &str, key: &str) -> Result<Vec<Value>, ApiError> {
    match store.get(owner, Kind::Meta, key)? {
        Some(Value::Array(items)) => Ok(items),
        None => Ok(vec![]),
        _ => Err(INTERNAL),
    }
}

enum Action {
    Read,
    Record(String),
    Delete(Option<String>),
}
fn history(store: &mut Store, owner: &str, action: Action) -> Result<Value, ApiError> {
    let mut entries = read(store, owner, HISTORY)?;
    let changed = !matches!(action, Action::Read);
    match action {
        Action::Read => {}
        Action::Record(q) => {
            let mut count = 1;
            if let Some(i) = entries.iter().position(|e| e["query"] == q) {
                count = entries.remove(i)["count"]
                    .as_u64()
                    .unwrap_or_default()
                    .saturating_add(1)
                    .min(u32::MAX as u64);
            }
            entries.insert(0, json!({"query":q,"count":count}));
        }
        Action::Delete(Some(q)) => entries.retain(|e| e["query"] != q.trim()),
        Action::Delete(None) => entries.clear(),
    }
    if changed {
        store.put(owner, Kind::Meta, HISTORY, &json!(entries))?;
    }
    let recent: Vec<_> = entries
        .iter()
        .take(20)
        .map(|e| e["query"].clone())
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e["count"].as_u64()));
    entries.truncate(8);
    Ok(json!({"history":recent,"frequent":entries}))
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Params {
    q: Option<String>,
    course_id: String,
    material_type: String,
    date_from: String,
    date_to: String,
    limit: Option<u32>,
    offset: u32,
    record_history: String,
}
pub(super) async fn search(State(state): State<Shared>, Query(p): Query<Params>) -> ApiResult {
    let path = state.data_directory.join("search-index.sqlite3");
    account(state, move |store, owner| {
        for date in [&p.date_from, &p.date_to] {
            if !date.is_empty()
                && (date.len() != 10
                    || chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err())
            {
                return Err(INVALID);
            }
        }
        let query = p.q.unwrap_or_default().trim().to_owned();
        if query.contains('\0') {
            return Err(INVALID);
        }
        let f = Filter {
            query,
            course_id: p.course_id,
            material_type: p.material_type,
            date_from: p.date_from,
            date_to: p.date_to,
            limit: p.limit,
            offset: p.offset,
        };
        let result = search::search(&path, store, owner, &f)?;
        let action = if f.query.is_empty() || p.record_history == "false" {
            Action::Read
        } else {
            Action::Record(f.query)
        };
        let mut response = history(store, owner, action)?;
        response
            .as_object_mut()
            .ok_or(INTERNAL)?
            .extend(result.as_object().ok_or(INTERNAL)?.clone());
        Ok(response)
    })
    .await
}
pub(super) async fn clear(State(state): State<Shared>, Query(p): Query<Params>) -> ApiResult {
    account(state, move |db, o| history(db, o, Action::Delete(p.q))).await
}
pub(super) async fn list(State(state): State<Shared>) -> ApiResult {
    account(state, |db, o| {
        Ok(json!({"bookmarks":read(db,o,BOOKMARKS)?}))
    })
    .await
}
pub(super) async fn save(
    State(state): State<Shared>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult {
    account(state, move |db, o| {
        let Json(mut item) = body.map_err(|_| INVALID)?;
        if ["id", "course_id", "lesson_id", "text"]
            .iter()
            .any(|k| item[*k].as_str().is_none_or(|s| s.trim().is_empty()))
        {
            return Err(INVALID);
        }
        let mut items = read(db, o, BOOKMARKS)?;
        items.retain(|b| b["id"] != item["id"]);
        item["bookmarked"] = json!(true);
        item["bookmarked_at"] = json!(Utc::now().to_rfc3339());
        items.insert(0, item.clone());
        db.put(o, Kind::Meta, BOOKMARKS, &Value::Array(items))?;
        Ok(json!({"bookmarked":true,"bookmark":item}))
    })
    .await
}
pub(super) async fn remove(State(state): State<Shared>, Path(id): Path<String>) -> ApiResult {
    account(state, move |db, o| {
        let mut items = read(db, o, BOOKMARKS)?;
        items.retain(|b| b["id"] != id);
        db.put(o, Kind::Meta, BOOKMARKS, &Value::Array(items))?;
        Ok(json!({"deleted":true}))
    })
    .await
}
