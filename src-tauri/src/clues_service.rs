use super::*;
use axum::extract::Query;
use buaa_core::clues::{extract, Clue, RULES};
use sha2::{Digest, Sha256};
use std::sync::{LazyLock, Mutex};

pub(super) type Cache<T> = LazyLock<Mutex<HashMap<(String, String), ([u8; 32], T)>>>;
type ClueCache = Cache<Option<Arc<Vec<Clue>>>>;
static CLUES: ClueCache = LazyLock::new(Default::default);

pub(super) fn cached<T: Clone>(
    cache: &Cache<T>,
    o: &str,
    id: &str,
    digest: [u8; 32],
    compute: impl FnOnce() -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let key = (o.to_owned(), id.to_owned());
    if let Some((_, value)) = cache
        .lock()
        .map_err(|_| INTERNAL)?
        .get(&key)
        .filter(|(d, _)| *d == digest)
    {
        return Ok(value.clone());
    }
    let value = compute()?;
    cache
        .lock()
        .map_err(|_| INTERNAL)?
        .insert(key, (digest, value.clone()));
    Ok(value)
}

pub(super) fn material<T: Clone>(
    db: &Store,
    o: &str,
    cid: &str,
    lid: &str,
    cache: &Cache<T>,
    compute: impl FnOnce(Value) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let raw = db
        .raw_record(o, Kind::Material, lid)?
        .unwrap_or_else(|| "null".into());
    let digest = Sha256::new()
        .chain_update(cid)
        .chain_update([0])
        .chain_update(&raw)
        .finalize()
        .into();
    cached(cache, o, lid, digest, || {
        compute(serde_json::from_str(&raw).map_err(|_| INTERNAL)?)
    })
}

const INVALID: ApiError = ApiError(StatusCode::BAD_REQUEST, "线索参数无效");
const KEY: &str = "clue_states";
pub(super) fn states(db: &Store, o: &str) -> Result<Value, ApiError> {
    let v = db.get(o, Kind::Meta, KEY)?.unwrap_or_else(|| json!({}));
    if !v.is_object() {
        return Err(INTERNAL);
    }
    Ok(v)
}
#[derive(Default, Deserialize)]
pub(super) struct Filter {
    #[serde(default)]
    course_id: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    include_ignored: String,
}
pub(super) fn scan(db: &Store, o: &str, states: &Value, f: Filter) -> Result<Value, ApiError> {
    let mut result = vec![];
    let mut counts = json!({"pending":0,"confirmed":0,"ignored":0,"bookmarked":0,"by_kind":{}});
    for (k, _, _) in RULES {
        counts["by_kind"][*k] = json!(0)
    }
    let mut total = 0;
    let mut scanned = 0;
    let courses = db.list(o, Kind::Course)?;
    for l in db.list(o, Kind::Lesson)? {
        if !f.course_id.is_empty() && l["course_id"] != f.course_id {
            continue;
        }
        total += 1;
        let cid = l["course_id"].as_str().ok_or(INTERNAL)?;
        let lid = l["id"].as_str().ok_or(INTERNAL)?;
        let Some(groups) = material(db, o, cid, lid, &CLUES, |mut m| {
            if rows(&m["segments"]).is_empty() {
                return Ok(None);
            }
            let segments =
                serde_json::from_value::<Vec<_>>(m["segments"].take()).map_err(|_| INTERNAL)?;
            Ok(Some(Arc::new(extract(cid, lid, &segments))))
        })?
        else {
            continue;
        };
        scanned += 1;
        let name = courses
            .iter()
            .find(|c| c["id"] == cid)
            .map_or(&l["course_name"], |c| &c["name"]);
        for g in groups.iter() {
            let st = &states[&g.id];
            let status = st["status"].as_str().unwrap_or("pending");
            let bookmarked = st["bookmarked"] == true;
            {
                let v = &mut counts[status];
                *v = json!(v.as_u64().ok_or(INTERNAL)? + 1)
            }
            let n = &mut counts["by_kind"][g.kind];
            *n = json!(n.as_u64().ok_or(INTERNAL)? + 1);
            if bookmarked {
                counts["bookmarked"] = json!(counts["bookmarked"].as_u64().ok_or(INTERNAL)? + 1)
            }
            if (!f.kind.is_empty() && g.kind != f.kind)
                || (!f.status.is_empty() && status != f.status)
                || (status == "ignored" && f.include_ignored != "true" && f.status != "ignored")
            {
                continue;
            }
            let mut v = json!(g);
            let meta = json!({"course_id":cid,"lesson_id":lid,"course_name":name,"lesson_title":l["title"],"lesson_date":l["date"],"has_recording":l["has_recording"]==true,"status":status,"bookmarked":bookmarked,"task_id":st["task_id"]});
            v.as_object_mut()
                .unwrap()
                .extend(meta.as_object().unwrap().clone());
            result.push(v)
        }
    }
    Ok(
        json!({"clues":result,"counts":counts,"coverage":{"total_lessons":total,"scanned_lessons":scanned,"unfetched_lessons":total-scanned}}),
    )
}
pub(super) async fn list(State(s): State<Shared>, Query(f): Query<Filter>) -> ApiResult {
    read_account(s, move |db, o| scan(db, o, &states(db, o)?, f))
        .await
        .map(Json)
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    status: Option<String>,
    bookmarked: Option<bool>,
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Task {
    title: Option<String>,
    due_date: Option<String>,
}
fn update(db: &mut Store, o: &str, id: &str, e: Edit, t: Option<Task>) -> Result<Value, ApiError> {
    let mut states = states(db, o)?;
    let all = scan(
        db,
        o,
        &states,
        Filter {
            include_ignored: "true".into(),
            ..Default::default()
        },
    )?;
    let mut clue = rows(&all["clues"])
        .iter()
        .find(|g| g["id"] == id)
        .ok_or(MISSING)?
        .clone();
    if let Some(status) = e.status {
        if !matches!(status.as_str(), "pending" | "confirmed" | "ignored") {
            return Err(INVALID);
        }
        clue["status"] = json!(status);
    }
    if let Some(b) = e.bookmarked {
        clue["bookmarked"] = json!(b)
    }
    let now = Utc::now().to_rfc3339();
    let mut writes = vec![];
    let task = if let Some(t) = t {
        clue["status"] = json!("confirmed");
        let tid = format!("clue-{id}");
        clue["task_id"] = json!(tid);
        if let Some(existing) = db.get(o, Kind::Task, &tid)? {
            Some(existing)
        } else {
            let title = t.title.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
                clue["quote"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .take(60)
                    .collect()
            });
            let due = t.due_date.unwrap_or_else(|| {
                if clue["date_ambiguous"] == true {
                    String::new()
                } else {
                    clue["due_hint"].as_str().unwrap_or_default().into()
                }
            });
            let mut task = json!({"id":tid,"text":title,"due_date":due,"done":false,"source_clue_id":id,"created_at":now});
            for field in [
                "course_id",
                "course_name",
                "lesson_id",
                "lesson_title",
                "start",
            ] {
                task[field] = clue[field].clone()
            }
            writes.push(json!({"kind":"task","id":tid,"body":task}));
            Some(task)
        }
    } else {
        None
    };
    states[id] = json!({"status":clue["status"],"bookmarked":clue["bookmarked"],"task_id":clue["task_id"],"updated_at":now});
    writes.push(json!({"kind":"meta","id":KEY,"body":states}));
    db.put_batch(o, &writes)?;
    Ok(if let Some(task) = task {
        json!({"clue":clue,"task":task})
    } else {
        clue
    })
}
pub(super) async fn edit(
    State(s): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<Edit>, JsonRejection>,
) -> ApiResult {
    account(s, move |db, o| {
        update(db, o, &id, input.map_err(|_| INVALID)?.0, None)
    })
    .await
}
pub(super) async fn to_task(
    State(s): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<Task>, JsonRejection>,
) -> ApiResult {
    account(s, move |db, o| {
        update(
            db,
            o,
            &id,
            Edit::default(),
            Some(input.map_err(|_| INVALID)?.0),
        )
    })
    .await
}

#[cfg(test)]
pub(super) fn cached_groups(id: &str) -> Arc<Vec<Clue>> {
    CLUES.lock().unwrap()[&("a".into(), id.into())]
        .1
        .clone()
        .unwrap()
}
