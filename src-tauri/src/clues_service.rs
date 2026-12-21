use super::*;
use axum::extract::Query;
use buaa_core::{
    assistant::ChatCompletionClient,
    clues::{
        direct_scan_context, direct_scan_request, extract, parse_direct_scan, parse_refinement,
        refinement_context, refinement_request, Clue, REFINE_PROMPT_VERSION, RULES,
    },
    materials::Segment,
};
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

fn material_digest(cid: &str, raw: &str) -> sha2::digest::Output<Sha256> {
    Sha256::new()
        .chain_update(cid)
        .chain_update([0])
        .chain_update(raw)
        .finalize()
}

pub(super) fn material<T: Clone>(
    db: &Store,
    o: &str,
    cid: &str,
    lid: &str,
    cache: &Cache<T>,
    compute: impl FnOnce(Value) -> Result<T, ApiError>,
) -> Result<(String, T), ApiError> {
    let raw = db
        .raw_record(o, Kind::Material, lid)?
        .unwrap_or_else(|| "null".into());
    let digest = material_digest(cid, &raw);
    let result = cached(cache, o, lid, digest.into(), || {
        compute(serde_json::from_str(&raw).map_err(|_| INTERNAL)?)
    })?;
    Ok((format!("{digest:x}"), result))
}

const REFINEMENTS: &str = "clue_refinements";

fn refinements(db: &Store, o: &str) -> Result<Value, ApiError> {
    Ok(db
        .get(o, Kind::Meta, REFINEMENTS)?
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({})))
}

fn segments(material: &Value) -> Vec<Segment> {
    let mut out = Vec::new();
    for (idx, row) in rows(&material["segments"]).iter().enumerate() {
        let text = row["text"].as_str().unwrap_or_default().trim();
        if text.is_empty() {
            continue;
        }
        let id = row["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("seg-{idx}"));
        let start = row["start"].as_f64().unwrap_or(0.0).max(0.0);
        let end = row["end"]
            .as_f64()
            .filter(|e| *e >= start)
            .unwrap_or(start + 3.0);
        out.push(Segment {
            id,
            start,
            end,
            text: text.to_owned(),
        });
    }
    out
}

fn summary_text(material: &Value) -> String {
    let mut parts = Vec::new();
    let summary = &material["platform_summary"];
    if let Some(overview) = summary["overview"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(overview.to_owned());
    }
    for point in rows(&summary["key_points"]) {
        if let Some(t) = point.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            parts.push(t.to_owned());
        }
    }
    for chapter in rows(&material["platform_chapters"]) {
        let title = chapter["title"].as_str().unwrap_or_default().trim();
        let desc = chapter["summary"].as_str().unwrap_or_default().trim();
        if !title.is_empty() || !desc.is_empty() {
            parts.push(format!("{title} {desc}").trim().to_owned());
        }
    }
    parts.join("\n")
}

struct Candidates {
    digest: String,
    groups: Arc<Vec<Clue>>,
}

fn candidates(db: &Store, o: &str, cid: &str, lid: &str) -> Result<Option<Candidates>, ApiError> {
    let (digest, groups) = material(db, o, cid, lid, &CLUES, |m| {
        let segs = segments(&m);
        let summary_points: Vec<Segment> = rows(&m["platform_summary"]["key_points"])
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let text = v.as_str()?.trim();
                (!text.is_empty()).then(|| Segment {
                    id: format!("kp-{i}"),
                    start: 0.0,
                    end: 0.0,
                    text: text.to_owned(),
                })
            })
            .collect();
        if segs.is_empty() && summary_points.is_empty() {
            return Ok(None);
        }
        let mut found = extract(cid, lid, &segs);
        if !summary_points.is_empty() {
            for extra in extract(cid, lid, &summary_points) {
                let duplicate = found
                    .iter()
                    .any(|c| c.kind == extra.kind && (c.id == extra.id || c.quote == extra.quote));
                if !duplicate {
                    found.push(extra);
                }
            }
        }
        Ok(Some(Arc::new(found)))
    })?;
    Ok(groups.map(|groups| Candidates { digest, groups }))
}

impl Candidates {
    fn hit<'a>(&self, entry: &'a Value, model: &str) -> Option<&'a [Value]> {
        if entry["digest"] != self.digest
            || entry["prompt_version"] != REFINE_PROMPT_VERSION
            || (!model.is_empty() && entry["model"] != model)
        {
            return None;
        }
        let direct = entry["mode"] == "direct";
        let clues = entry["clues"].as_array()?;
        clues
            .iter()
            .all(|g| {
                g["refined"] == true
                    && RULES.iter().any(|r| g["kind"] == r.0)
                    && (direct || self.groups.iter().any(|c| g["id"] == c.id))
            })
            .then_some(clues)
    }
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
    lesson_id: Option<String>,
    #[serde(default)]
    course_id: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    include_ignored: String,
}
pub(super) fn lesson_report(
    s: &Bridge,
    db: &Store,
    o: &str,
    id: &str,
) -> Result<(Value, Value), ApiError> {
    let st = states(db, o)?;
    let filter = Filter {
        lesson_id: Some(id.to_owned()),
        ..Default::default()
    };
    let mut scanned = scan(db, o, &st, filter)?;
    let visible = scanned["clues"].take();
    let ignored_count = scanned["counts"]["ignored"].as_u64().unwrap_or(0);
    let visible_count = rows(&visible).len();
    let lesson = db.get(o, Kind::Lesson, id)?;
    let cid = lesson
        .as_ref()
        .and_then(|l| l["course_id"].as_str())
        .unwrap_or_default();
    let stage = if cid.is_empty() {
        None
    } else {
        candidates(db, o, cid, id)?
    };
    let model_ready = model_service::client_config(&s.data_directory, db, o)?.is_some();
    let settings = model_service::settings(db, o)?;
    let model = settings["model"].as_str().unwrap_or_default().trim();
    let cache = refinements(db, o)?;
    let cached_entry = &cache[id];
    let refined_hit = stage.as_ref().and_then(|st| st.hit(cached_entry, model));
    let refined = refined_hit.is_some();
    let refined_at = refined
        .then(|| cached_entry["refined_at"].as_str())
        .flatten();
    let raw_candidate_count = stage.as_ref().map_or(0, |st| st.groups.len());
    let running = s.refinements.lesson_running(o, id);
    let error = s.refinements.lesson_error(o, id);
    let state = if stage.is_none() {
        "no_subtitles"
    } else if running {
        "refining"
    } else if error.is_some() && visible_count == 0 {
        "refine_failed"
    } else if visible_count == 0 && ignored_count > 0 {
        "all_ignored"
    } else if visible_count > 0 {
        if refined {
            "refined"
        } else {
            "unrefined"
        }
    } else if refined {
        "refined_empty"
    } else {
        "rule_empty"
    };
    let status = json!({
        "state": state,
        "model_ready": model_ready,
        "raw_candidate_count": raw_candidate_count,
        "ignored_count": ignored_count,
        "refined": refined,
        "running": running,
        "error": error,
        "refined_at": refined_at,
    });
    Ok((visible, status))
}

pub(super) fn scan(db: &Store, o: &str, states: &Value, f: Filter) -> Result<Value, ApiError> {
    let mut result = vec![];
    let mut counts = json!({"pending":0,"confirmed":0,"ignored":0,"bookmarked":0,"by_kind":{}});
    for (k, _, _) in RULES {
        counts["by_kind"][*k] = json!(0)
    }
    let mut total = 0;
    let mut scanned = 0;
    let mut refined = 0;
    let mut unrefined = 0;
    let cache = refinements(db, o)?;
    let settings = model_service::settings(db, o)?;
    let model = settings["model"].as_str().unwrap_or_default().trim();
    let courses = db.list(o, Kind::Course)?;
    let lessons = match &f.lesson_id {
        Some(id) => db.get(o, Kind::Lesson, id)?.into_iter().collect(),
        None => db.list(o, Kind::Lesson)?,
    };
    for l in lessons {
        if !f.course_id.is_empty() && l["course_id"] != f.course_id {
            continue;
        }
        total += 1;
        let cid = l["course_id"].as_str().ok_or(INTERNAL)?;
        let lid = l["id"].as_str().ok_or(INTERNAL)?;
        let Some(stage) = candidates(db, o, cid, lid)? else {
            continue;
        };
        scanned += 1;
        let groups = if let Some(hit) = stage.hit(&cache[lid], model) {
            refined += 1;
            hit.to_vec()
        } else if stage.groups.is_empty() {
            continue;
        } else {
            unrefined += 1;
            stage.groups.iter().map(|c| json!(c)).collect()
        };
        let name = courses
            .iter()
            .find(|c| c["id"] == cid)
            .map_or(&l["course_name"], |c| &c["name"]);
        for mut g in groups {
            let kind = g["kind"].as_str().ok_or(INTERNAL)?;
            let st = &states[g["id"].as_str().ok_or(INTERNAL)?];
            let status = st["status"].as_str().unwrap_or("pending");
            let bookmarked = st["bookmarked"] == true;
            {
                let v = &mut counts[status];
                *v = json!(v.as_u64().ok_or(INTERNAL)? + 1)
            }
            let n = &mut counts["by_kind"][kind];
            *n = json!(n.as_u64().ok_or(INTERNAL)? + 1);
            if bookmarked {
                counts["bookmarked"] = json!(counts["bookmarked"].as_u64().ok_or(INTERNAL)? + 1)
            }
            if (!f.kind.is_empty() && kind != f.kind)
                || (!f.status.is_empty() && status != f.status)
                || (status == "ignored" && f.include_ignored != "true" && f.status != "ignored")
            {
                continue;
            }
            let meta = json!({"course_id":cid,"lesson_id":lid,"course_name":name,"lesson_title":l["title"],"lesson_date":l["date"],"has_recording":l["has_recording"]==true,"status":status,"bookmarked":bookmarked,"task_id":st["task_id"]});
            g.as_object_mut()
                .unwrap()
                .extend(meta.as_object().unwrap().clone());
            result.push(g)
        }
    }
    Ok(
        json!({"clues":result,"counts":counts,"refinement":{"refined_lessons":refined,"unrefined_candidate_lessons":unrefined},"coverage":{"total_lessons":total,"scanned_lessons":scanned,"unfetched_lessons":total-scanned}}),
    )
}
pub(super) async fn list(State(s): State<Shared>, Query(f): Query<Filter>) -> ApiResult {
    read_account(s.clone(), move |db, o| {
        let mut result = scan(db, o, &states(db, o)?, f)?;
        result["refinement"]["model_ready"] =
            json!(model_service::client_config(&s.data_directory, db, o)?.is_some());
        result["refinement"]["running"] = json!(s.refinements.status(o)?.status == "running");
        Ok(result)
    })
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
            let title = t
                .title
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    clue["title"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| {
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
            task["source_quote"] = clue["quote"].clone();
            task["source_kind"] = clue["kind"].clone();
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

#[derive(Clone, serde::Serialize)]
struct ClueRefineStatus {
    status: &'static str,
    total: usize,
    processed: usize,
    refined_lessons: usize,
    skipped_cached: usize,
    failed_lessons: usize,
    error: Option<&'static str>,
}
impl Default for ClueRefineStatus {
    fn default() -> Self {
        Self {
            status: "idle",
            total: 0,
            processed: 0,
            refined_lessons: 0,
            skipped_cached: 0,
            failed_lessons: 0,
            error: None,
        }
    }
}

#[derive(Default)]
struct Run {
    status: ClueRefineStatus,
    pending: std::collections::HashSet<JobKey>,
    lesson_errors: HashMap<String, &'static str>,
}

pub(super) struct Refinements {
    runs: Mutex<HashMap<String, Run>>,
    permits: tokio::sync::Semaphore,
    #[cfg(test)]
    pub(super) mock: Option<Arc<dyn ChatCompletionClient>>,
}
impl Default for Refinements {
    fn default() -> Self {
        Self {
            runs: Default::default(),
            permits: tokio::sync::Semaphore::new(3),
            #[cfg(test)]
            mock: None,
        }
    }
}
impl Refinements {
    #[cfg(test)]
    pub(super) fn finished(&self, owner: &str) -> bool {
        self.status(owner).is_ok_and(|s| s.status != "running")
    }
    fn status(&self, owner: &str) -> Result<ClueRefineStatus, ApiError> {
        let runs = self.runs.lock().map_err(|_| INTERNAL)?;
        Ok(runs
            .get(owner)
            .map(|r| r.status.clone())
            .unwrap_or_default())
    }
    fn lesson_running(&self, owner: &str, lid: &str) -> bool {
        self.runs
            .lock()
            .ok()
            .and_then(|runs| {
                runs.get(owner)
                    .map(|r| r.pending.iter().any(|k| k.lid == lid))
            })
            .unwrap_or(false)
    }
    fn lesson_error(&self, owner: &str, lid: &str) -> Option<&'static str> {
        self.runs.lock().ok().and_then(|runs| {
            runs.get(owner)
                .and_then(|r| r.lesson_errors.get(lid).copied())
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Refine {
    course_id: String,
    lesson_id: String,
    force: bool,
}

pub(super) async fn refine_status(State(s): State<Shared>) -> ApiResult {
    account(s.clone(), move |_, o| Ok(json!(s.refinements.status(o)?))).await
}

pub(super) async fn refine_start(
    State(s): State<Shared>,
    input: Result<Json<Refine>, JsonRejection>,
) -> ApiResult {
    start(s, input.map(|j| j.0).map_err(|_| INVALID), None).await
}

pub(super) async fn refine_material(state: Shared, owner: String, lesson: String) {
    let _ = start(state, Ok(Refine::default()), Some((owner, lesson))).await;
}

impl Run {
    fn finish(&mut self, key: &JobKey, result: Result<(), &'static str>) {
        self.pending.remove(key);
        let st = &mut self.status;
        st.processed += 1;
        match result {
            Ok(()) => {
                st.refined_lessons += 1;
                self.lesson_errors.remove(&key.lid);
            }
            Err(e) => {
                st.failed_lessons += 1;
                st.error = Some(e);
                self.lesson_errors.insert(key.lid.clone(), e);
            }
        }
        if self.pending.is_empty() {
            st.status = if st.failed_lessons == 0 {
                "completed"
            } else {
                "failed"
            };
        }
    }
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct JobKey {
    lid: String,
    digest: String,
    model: String,
}
struct Job {
    key: JobKey,
    cid: String,
    groups: Arc<Vec<Clue>>,
    direct: bool,
}

impl Job {
    fn current_material(&self, db: &Store, o: &str) -> Result<String, ApiError> {
        let raw = db
            .raw_record(o, Kind::Material, &self.key.lid)?
            .ok_or(MISSING)?;
        if format!("{:x}", material_digest(&self.cid, &raw)) != self.key.digest {
            return Err(MISSING);
        }
        Ok(raw)
    }

    fn context(&self, db: &Store, o: &str) -> Result<(Value, Vec<Segment>), ApiError> {
        let lesson = db.get(o, Kind::Lesson, &self.key.lid)?.ok_or(MISSING)?;
        if lesson["course_id"] != self.cid {
            return Err(MISSING);
        }
        let course = db.get(o, Kind::Course, &self.cid)?.unwrap_or_default();
        let material: Value =
            serde_json::from_str(&self.current_material(db, o)?).map_err(|_| INTERNAL)?;
        let segs = segments(&material);
        let course_name = course["name"]
            .as_str()
            .or_else(|| lesson["course_name"].as_str())
            .unwrap_or_default();
        let lesson_title = lesson["title"].as_str().unwrap_or_default();
        let lesson_date = lesson["date"].as_str().unwrap_or_default();
        let ctx = if self.direct {
            direct_scan_context(
                course_name,
                lesson_title,
                lesson_date,
                &summary_text(&material),
                &segs,
            )
        } else {
            refinement_context(course_name, lesson_title, lesson_date, &self.groups, &segs)
        };
        Ok((ctx, segs))
    }
}

const NOT_READY: ApiError = ApiError(
    StatusCode::BAD_REQUEST,
    "请先在「模型与设置」中配置模型与 API Key",
);

// Plan on a read-only snapshot. The writer is free even on the first full-course scan.
async fn start(
    s: Shared,
    input: Result<Refine, ApiError>,
    event: Option<(String, String)>,
) -> ApiResult {
    read_account(s.clone(), move |db, o| {
        let filter = input?;
        let automatic = event.is_some();
        if event.as_ref().is_some_and(|(owner, _)| owner != o) {
            return Err(UNAUTHORIZED_OWNER);
        }
        let config = model_service::client_config(&s.data_directory, db, o)?.ok_or(NOT_READY)?;
        let status = s.refinements.status(o)?;
        if !automatic && status.status == "running" {
            return Ok(json!(status));
        }
        let single_lesson = !filter.lesson_id.is_empty();
        let lessons = if let Some((_, lid)) = event {
            vec![db.get(o, Kind::Lesson, &lid)?.ok_or(MISSING)?]
        } else if single_lesson {
            vec![db.get(o, Kind::Lesson, &filter.lesson_id)?.ok_or(MISSING)?]
        } else {
            db.list(o, Kind::Lesson)?
        };
        let cache = refinements(db, o)?;
        let mut skipped = 0;
        let mut jobs = vec![];
        for l in lessons {
            let cid = l["course_id"].as_str().ok_or(INTERNAL)?;
            if !filter.course_id.is_empty() && filter.course_id != cid {
                continue;
            }
            let lid = l["id"].as_str().ok_or(INTERNAL)?;
            let Some(stage) = candidates(db, o, cid, lid)? else {
                continue;
            };
            let direct = stage.groups.is_empty();
            if direct && !single_lesson {
                continue;
            }
            if !filter.force && stage.hit(&cache[lid], &config.model).is_some() {
                skipped += 1;
                continue;
            }
            jobs.push(Job {
                key: JobKey {
                    lid: lid.into(),
                    digest: stage.digest,
                    model: config.model.clone(),
                },
                cid: cid.into(),
                groups: stage.groups,
                direct,
            });
        }
        let mut runs = s.refinements.runs.lock().map_err(|_| INTERNAL)?;
        let run = runs.entry(o.into()).or_default();
        if (automatic && jobs.is_empty()) || (!automatic && run.status.status == "running") {
            return Ok(json!(run.status));
        }
        if run.status.status != "running" {
            run.status = ClueRefineStatus {
                status: "completed",
                skipped_cached: skipped,
                ..Default::default()
            };
        }
        for job in jobs {
            let key = job.key.clone();
            if !run.pending.insert(key.clone()) {
                continue;
            }
            run.lesson_errors.remove(&key.lid);
            run.status.total += 1;
            run.status.status = "running";
            let state = s.clone();
            let owner = o.to_owned();
            tokio::spawn(async move {
                let result = refine_one(&state, &owner, job).await;
                if let Ok(mut runs) = state.refinements.runs.lock() {
                    if let Some(run) = runs.get_mut(&owner) {
                        run.finish(&key, result);
                    }
                }
            });
        }
        Ok(json!(run.status))
    })
    .await
    .map(Json)
}

async fn refine_one(s: &Shared, owner: &str, job: Job) -> Result<(), &'static str> {
    let _permit = s
        .refinements
        .permits
        .acquire()
        .await
        .map_err(|_| "精修已停止")?;
    // Recheck queued jobs after acquiring a slot. Only these three jobs hold subtitle windows.
    let expected = owner.to_owned();
    let root = s.data_directory.clone();
    let (job, context, segs, client) = read_account(s.clone(), move |db, o| {
        if o != expected {
            return Err(UNAUTHORIZED_OWNER);
        }
        let config = model_service::client_config(&root, db, o)?
            .filter(|c| c.model == job.key.model)
            .ok_or(NOT_READY)?;
        let (context, segs) = job.context(db, o)?;
        Ok((job, context, segs, config.client))
    })
    .await
    .map_err(|_| "账号、模型或材料已变化")?;

    // No SQLite lock or read transaction survives into the blocking HTTP request.
    let client: Arc<dyn ChatCompletionClient> = Arc::new(client);
    #[cfg(test)]
    let client = s.refinements.mock.clone().unwrap_or(client);
    let (job, clues) = tokio::task::spawn_blocking(move || {
        let req = if job.direct {
            direct_scan_request(&job.key.model, &context)
        } else {
            refinement_request(&job.key.model, &context)
        };
        let response = client.complete(req)?;
        let content = response["choices"][0]["message"]["content"]
            .as_str()
            .ok_or("模型未返回线索")?;
        let clues = if job.direct {
            parse_direct_scan(&job.cid, &job.key.lid, content, &segs)?
        } else {
            parse_refinement(content, &job.groups)?
        };
        Ok::<_, &'static str>((job, clues))
    })
    .await
    .map_err(|_| "精修请求失败")??;

    let expected = owner.to_owned();
    let mode = if job.direct { "direct" } else { "refine" };
    let _ = account(s.clone(), move |db, o| {
        if o != expected
            || model_service::settings(db, o)?["model"]
                .as_str()
                .unwrap_or_default()
                .trim()
                != job.key.model
        {
            return Err(MISSING);
        }
        job.current_material(db, o)?;
        let mut cache = refinements(db, o)?;
        cache[&job.key.lid] = json!({
            "digest": job.key.digest,
            "model": job.key.model,
            "prompt_version": REFINE_PROMPT_VERSION,
            "mode": mode,
            "refined_at": Utc::now().to_rfc3339(),
            "clues": clues
        });
        db.put(o, Kind::Meta, REFINEMENTS, &cache)?;
        Ok(Value::Null)
    })
    .await
    .map_err(|_| "精修结果未保存，请重试")?;
    Ok(())
}
