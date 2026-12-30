use super::*;
use buaa_core::daily::{self, DailyPreferences, Dashboard};
use std::collections::HashSet;
const BAD: ApiError = ApiError(StatusCode::BAD_REQUEST, "每日助理参数无效");
fn now() -> daily::InstantLocal {
    daily::local(Utc::now().fixed_offset())
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn meta(db: &Store, o: &str, k: &str) -> Result<Value, ApiError> {
    Ok(db.get(o, Kind::Meta, k)?.unwrap_or_default())
}
fn prefs(db: &Store) -> DailyPreferences {
    serde_json::from_value(db.get_setting("daily_preferences").unwrap_or_default())
        .unwrap_or_default()
}
pub(super) fn schedule(db: &Store, o: &str) -> Result<Vec<Value>, ApiError> {
    let data = timetable(db, o, &meta(db, o, "semester")?, &meta(db, o, "schedule")?)?;
    Ok(rows(&data["rows"]).to_vec())
}
fn replays(db: &Store, o: &str) -> Result<Vec<Value>, ApiError> {
    let mut result = vec![];
    for mut l in db.list(o, Kind::Lesson)? {
        let id = text(&l["id"]).to_owned();
        static READY: clues_service::Cache<bool> = std::sync::LazyLock::new(Default::default);
        let (_, ready) = clues_service::material(db, o, text(&l["course_id"]), &id, &READY, |m| {
            let ready = m["platform_summary"]
                .as_object()
                .is_some_and(|v| !v.is_empty())
                || ["slides", "segments", "platform_chapters"]
                    .iter()
                    .any(|k| !rows(&m[*k]).is_empty())
                || !text(&m["transcript"]).is_empty();
            Ok(ready)
        })?;
        if ready || db.get(o, Kind::Analysis, &id)?.is_some() {
            l["lesson_id"] = json!(id);
            l["materials_ready"] = json!(ready);
            result.push(l)
        }
    }
    Ok(result)
}
fn clues(db: &Store, o: &str) -> Vec<Value> {
    let result = clues_service::states(db, o)
        .and_then(|states| clues_service::scan(db, o, &states, Default::default()))
        .unwrap_or_default();
    rows(&result["clues"])
        .iter()
        .filter(|c| c["status"] == "pending")
        .cloned()
        .collect()
}
fn unread(feed: &[Value]) -> usize {
    feed.iter().filter(|n| n["read"] != true).count()
}
fn merge(db: &mut Store, o: &str, events: Vec<Value>) -> Result<Vec<Value>, ApiError> {
    let old = meta(db, o, "notifications")?;
    let mut feed = rows(&old).to_vec();
    daily::coalesce_notifications(&mut feed, events, &prefs(db), now());
    if rows(&old) != feed {
        db.put(o, Kind::Meta, "notifications", &json!(feed))?
    }
    Ok(feed)
}
fn login() -> Value {
    json!({"category":"login_expired","dedup_key":format!("login_expired:{}",now().date_naive()),"message":"登录已过期，请重新登录","href":"#/timetable"})
}
fn collect_dashboard(db: &Store, o: &str, root: Option<PathBuf>) -> Result<Dashboard, ApiError> {
    let mut data = Dashboard {
        classes: schedule(db, o)?,
        tasks: db.list(o, Kind::Task)?,
        ..Default::default()
    };
    if let Some(root) = &root {
        data.replays = replays(db, o)?;
        data.read = rows(&meta(db, o, "today_read_state")?["read_lesson_ids"]).to_vec();
        data.progress = rows(&meta(db, o, "reading_progress")?).to_vec();
        data.clues = clues(db, o);
        data.packs = db
            .list(o, Kind::Course)?
            .iter()
            .filter_map(|c| pack_service::updates(db, o, text(&c["id"]), root))
            .collect();
    }
    Ok(data)
}
fn dashboard(
    db: &mut Store,
    o: &str,
    status: Value,
    data: Dashboard,
    notifications_only: bool,
) -> Result<Value, ApiError> {
    let time = now();
    let mut home = daily::today(data, time);
    let mut events = vec![];
    if status["logged_in"] != true || text(&status["message"]).contains("过期") {
        home["auth_warning"] = json!(text(&status["message"]).to_owned());
        if text(&home["auth_warning"]).is_empty() {
            home["auth_warning"] = json!("请重新登录")
        }
        if text(&status["message"]).contains("过期") {
            events.push(login())
        }
    } else {
        home["auth_warning"] = Value::Null
    }
    let count = rows(&home["today_classes"]).len();
    if count > 0 {
        events.push(json!({"category":"daily_digest","dedup_key":format!("digest:{}",time.date_naive()),"message":format!("今天有 {count} 节课"),"href":"#/timetable"}))
    }
    for task in rows(&home["upcoming_tasks"]) {
        let due = text(&task["due_date"]);
        if due
            .parse::<chrono::NaiveDate>()
            .is_ok_and(|d| (0..=3).contains(&(d - time.date_naive()).num_days()))
        {
            events.push(json!({"category":"confirmed_deadlines","dedup_key":format!("deadline:{}:{due}",text(&task["id"])),"message":format!("{} 将于 {due} 截止",text(&task["text"])),"href":"#/tasks"}))
        }
    }
    let feed = merge(db, o, events)?;
    if notifications_only {
        return Ok(
            json!({"unread_count":unread(&feed),"notifications":feed,"preferences":prefs(db)}),
        );
    }
    home["unread_notifications_count"] = json!(unread(&feed));
    Ok(home)
}
pub(super) async fn today(State(s): State<Shared>) -> ApiResult {
    let status = s.auth.status();
    let root = s.data_directory.clone();
    let (owner, data) = read_account(s.clone(), move |db, o| {
        Ok((o.to_owned(), collect_dashboard(db, o, Some(root))?))
    })
    .await?;
    account(s, move |db, o| {
        if o != owner {
            return Err(UNAUTHORIZED_OWNER);
        }
        dashboard(db, o, status, data, false)
    })
    .await
}
pub(super) async fn notifications(State(s): State<Shared>) -> ApiResult {
    let status = s.auth.status();
    account(s, move |db, o| {
        dashboard(db, o, status, collect_dashboard(db, o, None)?, true)
    })
    .await
}
pub(super) async fn settings(State(s): State<Shared>) -> ApiResult {
    account(s, |db, _| Ok(json!(prefs(db)))).await
}
pub(super) async fn save(
    State(s): State<Shared>,
    body: Result<Json<DailyPreferences>, JsonRejection>,
) -> ApiResult {
    account(s, move |db, _| {
        let Json(p) = body?;
        if !p.quiet_hours.valid() {
            return Err(BAD);
        }
        let v = json!(p);
        db.set_setting("daily_preferences", &v)?;
        Ok(v)
    })
    .await
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Read {
    ids: Vec<String>,
    lesson_ids: Vec<String>,
    mark_all: bool,
}
pub(super) async fn read(
    State(s): State<Shared>,
    body: Result<Json<Read>, JsonRejection>,
) -> ApiResult {
    account(s, move |db, o| {
        let Json(input) = body?;
        let mut ids = rows(&meta(db, o, "today_read_state")?["read_lesson_ids"]).to_vec();
        ids.extend(input.lesson_ids.into_iter().map(Value::String));
        if input.mark_all {
            ids.extend(replays(db, o)?.into_iter().map(|l| l["lesson_id"].clone()))
        }
        ids.sort_by(|a, b| text(a).cmp(text(b)));
        ids.dedup();
        db.put(
            o,
            Kind::Meta,
            "today_read_state",
            &json!({"read_lesson_ids":ids}),
        )?;
        Ok(json!({"ok":true}))
    })
    .await
}
pub(super) async fn read_notifications(
    State(s): State<Shared>,
    body: Result<Json<Read>, JsonRejection>,
) -> ApiResult {
    account(s, move |db, o| {
        let Json(input) = body?;
        let mut feed = rows(&meta(db, o, "notifications")?).to_vec();
        for n in &mut feed {
            if input.mark_all || input.ids.iter().any(|id| n["id"] == *id) {
                n["read"] = json!(true)
            }
        }
        db.put(o, Kind::Meta, "notifications", &json!(feed))?;
        Ok(json!({"ok":true,"unread_count":unread(&feed)}))
    })
    .await
}
#[derive(Deserialize, serde::Serialize)]
pub(super) struct Progress {
    course_id: String,
    lesson_id: String,
    position_seconds: f64,
    scroll_ratio: Option<f64>,
}
pub(super) async fn progress(
    State(s): State<Shared>,
    body: Result<Json<Progress>, JsonRejection>,
) -> ApiResult {
    account(s, move |db, o| {
        let Json(p) = body?;
        if p.course_id.trim().is_empty()
            || p.lesson_id.trim().is_empty()
            || p.position_seconds < 0.
            || p.scroll_ratio.is_some_and(|r| !(0.0..=1.0).contains(&r))
        {
            return Err(BAD);
        }
        let mut list = rows(&meta(db, o, "reading_progress")?).to_vec();
        list.retain(|v| v["lesson_id"] != p.lesson_id);
        let mut value = json!(p);
        value["updated_at"] = json!(now());
        list.insert(0, value);
        list.truncate(20);
        db.put(o, Kind::Meta, "reading_progress", &json!(list))?;
        Ok(json!({"ok":true}))
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct Backfill {
    course_ids: Vec<String>,
}
pub(super) async fn backfill(
    State(s): State<Shared>,
    body: Result<Json<Backfill>, JsonRejection>,
) -> ApiResult {
    dispatch(s, Some(body)).await
}
pub(super) async fn run(State(s): State<Shared>) -> ApiResult {
    dispatch(s, None).await
}
async fn dispatch(s: Shared, body: Option<Result<Json<Backfill>, JsonRejection>>) -> ApiResult {
    let manual = body.is_some();
    let status = s.auth.status();
    let can_retry = manual && s.auth.can_fetch_course(text(&status["profile"]["owner"]));
    let Json(selection) = account(s.clone(), move |db, o| {
        let requested = body.transpose()?.map(|Json(v)| v.course_ids);
        if !manual && !prefs(db).auto_sync_latest {
            return Ok(json!({"owner":o,"selected":[],"skipped":[],"tracking":{}}));
        }
        let time = now();
        let timetable: Vec<_> = schedule(db, o)?
            .into_iter()
            .filter_map(|r| serde_json::from_value(r).ok())
            .collect();
        let mut rules = vec![];
        let mut configured_ids = HashSet::new();
        for v in db.list(o, Kind::Automation)? {
            if let Ok(rule) = serde_json::from_value::<automation::Rule>(v) {
                configured_ids.insert(rule.course_id.clone());
                if !rule.enabled {
                    continue;
                }
                if let Ok(mut planned) = automation::plan(&rule, &timetable, time) {
                    if rule.interval_minutes > 0 {
                        planned.interval_minutes = rule.interval_minutes
                    }
                    db.put(o, Kind::Automation, &rule.course_id, &json!(planned))?;
                    rules.push(planned)
                }
            }
        }
        // Automatically track recent lessons (last 14 days) for courses without an explicit
        // automation override, keeping text/summary/clues fresh without downloading PPT images.
        if !manual && prefs(db).auto_sync_latest {
            let recent_since = (time.date_naive() - chrono::Duration::days(14))
                .format("%Y-%m-%d")
                .to_string();
            for course in db.list(o, Kind::Course)? {
                let cid = text(&course["id"]).trim();
                if cid.is_empty() || configured_ids.contains(cid) || course["no_recording"] == true
                {
                    continue;
                }
                let default_rule = serde_json::from_value::<automation::Rule>(json!({
                    "course_id": cid,
                    "enabled": true,
                    "interval_minutes": 120,
                    "tracking_from": recent_since,
                }));
                if let Ok(rule) = default_rule {
                    if let Ok(mut planned) = automation::plan(&rule, &timetable, time) {
                        planned.interval_minutes = 120;
                        rules.push(planned);
                    }
                }
            }
        }
        let busy: HashSet<_> = db
            .list(o, Kind::Job)?
            .iter()
            .filter(|j| {
                matches!(text(&j["status"]), "queued" | "running")
                    && matches!(text(&j["kind"]), "batch-fetch" | "course-sync")
            })
            .map(|j| text(&j["target"]).to_owned())
            .collect();
        let mut attempts: HashMap<String, daily::InstantLocal> =
            serde_json::from_value(meta(db, o, "daily_attempts")?).unwrap_or_default();
        let tracking: HashMap<_, _> = rules
            .iter()
            .map(|r| (&r.course_id, &r.tracking_from))
            .collect();
        let mut selected = vec![];
        let mut skipped = vec![];
        if let Some(ids) = requested {
            for id in ids {
                if !busy.contains(&id)
                    && rules.iter().any(|r| r.course_id == id)
                    && !selected.contains(&id)
                {
                    selected.push(id)
                } else {
                    skipped.push(id)
                }
            }
        } else {
            selected = daily::select_due_courses(&rules, time, &busy, &attempts)
        }
        if status["logged_in"] != true || (status["recording_authorized"] != true && !can_retry) {
            if text(&status["message"]).contains("过期") {
                merge(db, o, vec![login()])?;
            }
            skipped.append(&mut selected)
        }
        for id in &selected {
            attempts.insert(id.clone(), time);
        }
        db.put(o, Kind::Meta, "daily_attempts", &json!(attempts))?;
        Ok(json!({"owner":o,"selected":selected,"skipped":skipped,"tracking":tracking}))
    })
    .await?;
    let mut queued = vec![];
    let mut skipped = rows(&selection["skipped"]).to_vec();
    for cid in rows(&selection["selected"]) {
        let batch = crate::auth::Batch {
            scope: Some(if manual { "backfill" } else { "daily" }.into()),
            start_date: text(&selection["tracking"][text(cid)]).parse().ok(),
            ..Default::default()
        };
        let work = Work::Batch(
            text(cid).into(),
            batch,
            s.data_directory.clone(),
            text(&selection["owner"]).into(),
        );
        if s.sync.enqueue(work).is_ok() {
            queued.push(cid)
        } else {
            skipped.push(cid.clone())
        }
    }
    Ok(Json(json!({"queued":queued,"skipped":skipped})))
}
pub(super) fn timer(state: std::sync::Weak<Bridge>) {
    tokio::spawn(async move {
        if let Some(s) = state.upgrade() {
            let _ = run(State(s)).await;
        }
        #[cfg(not(target_os = "android"))]
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(900)).await;
            let Some(s) = state.upgrade() else { break };
            let _ = run(State(s.clone())).await;
            let _ = notifications(State(s)).await;
        }
    });
}
pub(crate) fn before(db: &Store, o: &str, c: &str) -> HashSet<String> {
    replays(db, o)
        .unwrap_or_default()
        .iter()
        .filter(|l| l["course_id"] == c && l["materials_ready"] == true)
        .map(|l| text(&l["lesson_id"]).into())
        .collect()
}
pub(crate) fn completed(
    db: &mut Store,
    o: &str,
    c: &str,
    old: HashSet<String>,
    expired: bool,
) -> Result<(), ApiError> {
    let mut events = vec![];
    if expired {
        events.push(login())
    }
    let new = before(db, o, c);
    let name = db.get(o, Kind::Course, c)?.unwrap_or_default();
    for id in new.difference(&old) {
        events.push(json!({"category":"materials_ready","course_id":c,"course_name":name["name"],"dedup_key":format!("materials:{c}:{id}"),"href":format!("#/course/{c}/lesson/{id}")}))
    }
    if !events.is_empty() {
        for clue in clues(db, o) {
            let id = text(&clue["lesson_id"]);
            if clue["course_id"] == c && new.contains(id) && !old.contains(id) {
                events.push(json!({"category":"important_clues","dedup_key":format!("clue:{}",text(&clue["id"])),"message":format!("《{}》有待核对的课堂线索",text(&name["name"])),"href":format!("#/course/{c}/lesson/{id}")}))
            }
        }
        merge(db, o, events)?;
    }
    Ok(())
}
