//! Course, timetable and material synchronization. Sessions and token rotation
//! remain owned by AuthManager, including when a pack runs synchronously.
use super::*;
use crate::bridge::job_service;

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Batch {
    pub scope: Option<String>,
    pub lesson_ids: Vec<String>,
    pub start_date: Option<chrono::NaiveDate>,
    pub end_date: Option<chrono::NaiveDate>,
    pub retry_failed_only: bool,
}
impl Batch {
    pub fn valid(&self) -> bool {
        match self.scope.as_deref().unwrap_or("all") {
            "all" => true,
            "selected" => !self.lesson_ids.is_empty(),
            "date_range" => matches!((self.start_date,self.end_date),(Some(a),Some(b)) if a<=b),
            _ => false,
        }
    }
    fn empty_summary(&self, items: &[Value]) -> String {
        let scope = match (self.scope.as_deref(), self.start_date) {
            (Some("daily"), Some(start)) => format!("{start} 起"),
            (Some("backfill"), _) => "全课程".into(),
            _ => "本次范围内".into(),
        };
        let checked = items
            .iter()
            .filter(|l| self.matches(l) && l["status"] != "no_recording")
            .count();
        format!("{scope}无待获取材料（检查 {checked} 讲回放）")
    }
    fn matches(&self, l: &Value) -> bool {
        match self.scope.as_deref() {
            Some("daily") => field(l, "date")
                .get(..10)
                .and_then(|v| v.parse::<chrono::NaiveDate>().ok())
                .is_none_or(|d| Some(d) >= self.start_date),
            Some("selected") => self.lesson_ids.iter().any(|id| id == field(l, "lesson_id")),
            Some("date_range") => field(l, "date")
                .get(..10)
                .and_then(|s| s.parse().ok())
                .is_some_and(|d: chrono::NaiveDate| {
                    self.start_date <= Some(d) && Some(d) <= self.end_date
                }),
            _ => true,
        }
    }
}
pub enum Work {
    Timetable,
    Batch(String, Batch, std::path::PathBuf, String),
    Sync,
    Course(String),
    Materials(String, FetchReason),
}
#[derive(Clone)]
pub(crate) struct SyncService {
    db: Db,
    auth: Arc<AuthManager>,
    materials: MaterialService,
}

pub(super) fn initial_sync(auth: &Arc<AuthManager>) -> Result<Value, &'static str> {
    SyncService::new(auth.clone(), None).enqueue(Work::Sync)
}

impl SyncService {
    pub(crate) fn new(
        auth: Arc<AuthManager>,
        events: Option<tokio::sync::mpsc::UnboundedSender<MaterialEvent>>,
    ) -> Self {
        Self {
            db: auth.db.clone(),
            materials: MaterialService {
                db: auth.db.clone(),
                events,
            },
            auth,
        }
    }

    pub fn enqueue(&self, work: Work) -> Result<Value, &'static str> {
        let active = self.auth.authorize_work(&work)?;
        let id = crate::bridge::token();
        let (kind, target) = match &work {
            Work::Sync => ("sync", ""),
            Work::Timetable => ("timetable-sync", ""),
            Work::Batch(c, ..) => ("batch-fetch", c.as_str()),
            Work::Course(c) => ("course-sync", c.as_str()),
            Work::Materials(l, _) => ("materials", l.as_str()),
        };
        let now = chrono::Utc::now();
        let mut db = self.db.lock().unwrap();
        let (target_label, course_id): (Option<String>, Option<String>) = match &work {
            Work::Batch(cid, ..) | Work::Course(cid) => {
                let name = db
                    .get(&active.owner, Kind::Course, cid)
                    .ok()
                    .flatten()
                    .map(|c| field(&c, "name").trim().to_owned())
                    .filter(|s| !s.is_empty());
                (name, Some(cid.clone()))
            }
            Work::Materials(lid, _) => db
                .get(&active.owner, Kind::Lesson, lid)
                .ok()
                .flatten()
                .map(|l| {
                    let cname = field(&l, "course_name").trim().to_owned();
                    let title = field(&l, "title").trim().to_owned();
                    let label = match (cname.is_empty(), title.is_empty()) {
                        (false, false) => Some(format!("{cname} · {title}")),
                        (false, true) => Some(cname),
                        (true, false) => Some(title),
                        (true, true) => None,
                    };
                    let cid =
                        Some(field(&l, "course_id").trim().to_owned()).filter(|s| !s.is_empty());
                    (label, cid)
                })
                .unwrap_or((None, None)),
            Work::Sync | Work::Timetable => (None, None),
        };
        let mut job = json!({"id":id,"created_at":now,"updated_at":now,"kind":kind,"target":target,"status":"queued","message":"等待同步"});
        if let Some(label) = target_label {
            job["target_label"] = json!(label);
        }
        if let Some(cid) = course_id {
            job["course_id"] = json!(cid);
        }
        if matches!(kind, "course-sync" | "materials" | "batch-fetch") {
            if let Some(job) =
                job_service::active(&db, &active.owner, kind, target).map_err(|_| "无法读取任务")?
            {
                return if kind == "batch-fetch" {
                    Err("课程正在获取中")
                } else {
                    Ok(job)
                };
            }
        }
        db.put(&active.owner, Kind::Job, &id, &job)
            .map_err(|_| "无法保存同步任务")?;
        drop(db);
        let this = self.clone();
        let mut record = job.clone();
        thread::spawn(move || {
            let mut session = active.session.lock().unwrap();
            let _ = job_service::update(
                &mut this.db.lock().unwrap(),
                &active.owner,
                &mut record,
                "running",
                "正在同步",
            );
            use crate::bridge::daily_service;
            let daily = match &work {
                Work::Batch(c, b, ..)
                    if matches!(b.scope.as_deref(), Some("daily" | "backfill")) =>
                {
                    Some((
                        c.clone(),
                        daily_service::before(&this.db.lock().unwrap(), &active.owner, c),
                    ))
                }
                _ => None,
            };
            let mut summary = String::new();
            let result = this.auth.with_session(&active, &mut session, |session| {
                this.sync_with_summary(&active, session, work, Some(&mut summary))
            });
            if let Some((c, old)) = daily {
                let _ = daily_service::completed(
                    &mut this.db.lock().unwrap(),
                    &active.owner,
                    &c,
                    old,
                    result
                        .as_ref()
                        .is_err_and(|msg| msg == EXPIRED || msg == RECORDING),
                );
            }
            let (status, msg) = match result {
                Ok(()) => (
                    "completed",
                    if summary.is_empty() {
                        "同步完成".to_owned()
                    } else {
                        summary
                    },
                ),
                Err(m) => ("failed", m),
            };
            let _ = job_service::update(
                &mut this.db.lock().unwrap(),
                &active.owner,
                &mut record,
                status,
                &msg,
            );
        });
        Ok(job)
    }
    fn sync(&self, a: &Arc<Active>, s: &mut Session, w: Work) -> Result<(), SyncError> {
        self.sync_with_summary(a, s, w, None)
    }
    fn sync_with_summary(
        &self,
        a: &Arc<Active>,
        s: &mut Session,
        w: Work,
        mut summary: Option<&mut String>,
    ) -> Result<(), SyncError> {
        let o = &a.owner;
        let now = chrono::Utc::now();
        let mut set_summary = |text: String| {
            if let Some(slot) = summary.as_deref_mut() {
                *slot = text;
            }
        };
        let records = match w {
            Work::Batch(id, b, root, _) => return self.batch(a, s, &id, b, root, summary),
            Work::Timetable => {
                let term = s.semesters()?.into_iter().next().ok_or(Error::ParseError {
                    endpoint: "queryXnxq",
                    stage: "学期列表为空",
                })?;
                self.auth.checkpoint(a, s)?;
                let today = (now + chrono::Duration::hours(8)).date_naive();
                let (range_start, range_end) =
                    if let Some((cal_start, cal_weeks)) = crate::bridge::teaching_calendar(&term) {
                        let start = chrono::NaiveDate::parse_from_str(cal_start, "%Y-%m-%d")
                            .unwrap_or(today - chrono::Duration::weeks(22));
                        let end = start + chrono::Duration::weeks(cal_weeks + 2)
                            - chrono::Duration::days(1);
                        (start, end)
                    } else {
                        (
                            today - chrono::Duration::weeks(22),
                            today + chrono::Duration::weeks(22),
                        )
                    };
                // Fetch in 28-day windows to avoid SPOC queryRlData range or row truncation.
                let start_str = range_start.to_string();
                let end_str = range_end.to_string();
                let mut rows = Vec::new();
                let mut seen = std::collections::HashSet::new();
                let mut cursor = range_start;
                while cursor <= range_end {
                    self.auth.checkpoint(a, s)?;
                    let chunk_end = (cursor + chrono::Duration::days(27)).min(range_end);
                    let chunk = s.schedule(&cursor.to_string(), &chunk_end.to_string())?;
                    for row in chunk {
                        if !row.date.is_empty()
                            && (row.date.as_str() < start_str.as_str()
                                || row.date.as_str() > end_str.as_str())
                        {
                            continue;
                        }
                        let key = (
                            row.date.clone(),
                            row.time.clone(),
                            row.course_id.clone(),
                            row.name.clone(),
                            row.room.clone(),
                        );
                        if seen.insert(key) {
                            rows.push(row);
                        }
                    }
                    cursor = chunk_end + chrono::Duration::days(1);
                }
                rows.sort_by(|a, b| a.date.cmp(&b.date));
                set_summary(format!("已同步整学期课表（{} 条排课）", rows.len()));
                vec![
                    json!({"kind":"meta","id":"semester","body":{"id":term,"synced_at":now}}),
                    json!({"kind":"meta","id":"semester_schedule","body":{"semester":term,"rows":rows,"synced_at":now}}),
                ]
            }
            Work::Sync => {
                let term = s.semesters()?.into_iter().next().ok_or(Error::ParseError {
                    endpoint: "queryXnxq",
                    stage: "学期列表为空",
                })?;
                self.auth.checkpoint(a, s)?;
                let courses = s.courses(&term)?;
                self.auth.checkpoint(a, s)?;
                let today = (now + chrono::Duration::hours(8)).date_naive();
                let win_start = (today - chrono::Duration::days(7)).to_string();
                let win_end = (today + chrono::Duration::days(21)).to_string();
                let schedule = s.schedule(&win_start, &win_end)?;
                let course_count = courses.len();
                let mut records = vec![
                    json!({"kind":"meta","id":"semester","body":{"id":term,"synced_at":now}}),
                    json!({"kind":"meta","id":"schedule","body":{"semester":term,"window_start":win_start,"window_end":win_end,"rows":schedule,"synced_at":now}}),
                ];
                records.extend(
                    courses
                        .into_iter()
                        .map(|c| json!({"kind":"course","id":c.id,"body":c})),
                );
                set_summary(format!("已同步 {course_count} 门课程与近期课表"));
                records
            }
            Work::Course(id) => {
                let c = self
                    .db
                    .lock()
                    .unwrap()
                    .get(o, Kind::Course, &id)
                    .map_err(|_| SyncError::LocalStorage("读取课程记录"))?
                    .ok_or(SyncError::LocalStorage("未找到本地课程记录"))?;
                let rid = match self.auth.recording_id(a, s, &id, field(&c, "task_id")) {
                    Ok(rid) => rid,
                    Err(SyncError::Network(Error::NoRecordingEntry)) => {
                        let _ = self.db.lock().unwrap().merge_school_records(
                            o,
                            &[json!({"kind":"course","id":id,"body":{"no_recording":true}})],
                        );
                        return Err(Error::NoRecordingEntry.into());
                    }
                    Err(e) => return Err(e),
                };
                let lessons = s.catalogue(&rid)?;
                let rec_count = lessons.iter().filter(|l| l.has_recording).count();
                let total_count = lessons.len();
                set_summary(format!(
                    "已同步 {total_count} 讲目录（{rec_count} 讲有回放）"
                ));
                let mut records = vec![
                    json!({"kind":"course","id":id,"body":{"recording_id":rid,"no_recording":false,"recording_count":rec_count,"lesson_count":total_count,"synced_at":now}}),
                ];
                for l in lessons {
                    let mut body = json!(l);
                    body["course_id"] = json!(id);
                    body["course_name"] = c["name"].clone();
                    if l.recording_course_id.trim().is_empty()
                        || l.recording_course_id.trim() == "0"
                    {
                        body["recording_course_id"] = json!(rid);
                    }
                    if let Some(t) =
                        chrono::DateTime::from_timestamp(l.start_at, 0).filter(|_| l.start_at > 0)
                    {
                        body["date"] = json!(t
                            .with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap())
                            .to_rfc3339())
                    }
                    records.push(json!({"kind":"lesson","id":l.id,"body":body}));
                }
                records
            }
            Work::Materials(id, reason) => {
                let (cid, task_id, lesson_rid, course_rid) = {
                    let db = self.db.lock().unwrap();
                    let lesson = db
                        .get(o, Kind::Lesson, &id)
                        .map_err(|_| SyncError::LocalStorage("读取课次记录"))?;
                    let cid = lesson
                        .as_ref()
                        .map(|l| field(l, "course_id").to_owned())
                        .unwrap_or_default();
                    let lesson_rid = lesson
                        .as_ref()
                        .map(|l| field(l, "recording_course_id").trim().to_owned())
                        .filter(|v| !v.is_empty() && v != "0")
                        .unwrap_or_default();
                    let course = if cid.is_empty() {
                        None
                    } else {
                        db.get(o, Kind::Course, &cid)
                            .map_err(|_| SyncError::LocalStorage("读取课程记录"))?
                    };
                    let task_id = course
                        .as_ref()
                        .map(|c| field(c, "task_id").to_owned())
                        .unwrap_or_default();
                    let course_rid = course
                        .as_ref()
                        .map(|c| field(c, "recording_id").trim().to_owned())
                        .filter(|v| !v.is_empty() && v != "0")
                        .unwrap_or_default();
                    (cid, task_id, lesson_rid, course_rid)
                };
                let persist_rid = |fresh_rid: &str| -> Result<(), SyncError> {
                    if fresh_rid.is_empty() || fresh_rid == "0" || cid.is_empty() {
                        return Ok(());
                    }
                    let mut records = vec![
                        json!({"kind":"course","id":cid,"body":{"recording_id":fresh_rid,"no_recording":false}}),
                    ];
                    // Preserve an explicit per-lesson override from the recording catalogue.
                    if lesson_rid.is_empty() || lesson_rid == course_rid {
                        records.push(json!({"kind":"lesson","id":id,"body":{"course_id":cid,"recording_course_id":fresh_rid}}));
                    }
                    self.db
                        .lock()
                        .unwrap()
                        .merge_school_records(o, &records)
                        .map_err(|_| SyncError::LocalStorage("更新录播课程标识"))
                };
                let allow_portal_recovery =
                    matches!(reason, FetchReason::Open | FetchReason::Refresh);
                let mut refreshed_entry = false;
                if allow_portal_recovery
                    && !cid.is_empty()
                    && (!s.credentials()["recording"].is_string()
                        || (lesson_rid.is_empty() && course_rid.is_empty()))
                {
                    let fresh_rid = self.auth.recording_id(a, s, &cid, &task_id)?;
                    refreshed_entry = true;
                    persist_rid(&fresh_rid)?;
                }
                let fetched = match self.materials.fetch(o, s, id.clone(), reason) {
                    Ok(()) => Ok(()),
                    Err(SyncError::Network(Error::MissingMaterials))
                        if allow_portal_recovery && !refreshed_entry && !cid.is_empty() =>
                    {
                        let fresh_rid = self.auth.recording_id(a, s, &cid, &task_id)?;
                        persist_rid(&fresh_rid)?;
                        self.materials.fetch(o, s, id.clone(), reason)
                    }
                    Err(e) => Err(e),
                };
                if fetched.is_ok() {
                    if let Ok(Some(m)) = self.db.lock().unwrap().get(o, Kind::Material, &id) {
                        let mut parts = vec![];
                        let segs = m["segments"].as_array().map_or(0, Vec::len);
                        let slides = m["slides"].as_array().map_or(0, Vec::len);
                        let has_summary = m["platform_summary"]
                            .as_object()
                            .is_some_and(|x| !x.is_empty())
                            || m["platform_chapters"]
                                .as_array()
                                .is_some_and(|v| !v.is_empty());
                        if segs > 0 {
                            parts.push(format!("{segs} 段字幕"));
                        }
                        if slides > 0 {
                            parts.push(format!("{slides} 页课件"));
                        }
                        if has_summary {
                            parts.push("智学速览".into());
                        }
                        set_summary(if parts.is_empty() {
                            if m["videos"].as_array().is_some_and(|v| !v.is_empty()) {
                                "仅有回放，暂无可导出材料".into()
                            } else {
                                "本节暂无课堂材料".into()
                            }
                        } else {
                            format!("已获取 {}", parts.join("、"))
                        });
                    }
                }
                return fetched;
            }
        };
        self.db
            .lock()
            .unwrap()
            .merge_school_records(o, &records)
            .map_err(|_| SyncError::LocalStorage("保存同步记录"))
    }
}
pub(super) fn recover_interrupted_state(store: &mut Store, owner: &str) {
    let now = json!(chrono::Utc::now());
    if let Ok(jobs) = store.list(owner, Kind::Job) {
        for mut job in jobs {
            if matches!(field(&job, "status"), "running" | "queued") {
                let id = field(&job, "id").to_owned();
                if !id.is_empty() {
                    job["status"] = "failed".into();
                    job["message"] = "应用重启，上次任务已中断，可重新触发".into();
                    job["updated_at"] = now.clone();
                    let _ = store.put(owner, Kind::Job, &id, &job);
                }
            }
        }
    }
    if let Ok(courses) = store.list(owner, Kind::Course) {
        for course in courses {
            let cid = field(&course, "id");
            if cid.is_empty() {
                continue;
            }
            let key = format!("batch_fetch:{cid}");
            if let Ok(Some(prev)) = store.get(owner, Kind::Meta, &key) {
                let has_fetching = prev["lessons"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["status"] == "fetching"));
                if prev["status"] == "running" || has_fetching {
                    if let Ok(mut current) = batch_state(store, owner, cid) {
                        if let Some(items) = current["lessons"].as_array_mut() {
                            for item in items.iter_mut() {
                                if item["status"] == "fetching" {
                                    item["status"] = "pending".into();
                                }
                            }
                            let settled = snapshot(cid, items, false, &prev["error"], now.clone());
                            let _ = store.put(owner, Kind::Meta, &key, &settled);
                        }
                    }
                }
            }
        }
    }
}

fn inventory(l: &Value, m: &Value) -> Value {
    let any = |key: &str| m[key].as_array().is_some_and(|v| !v.is_empty());
    let transcript = any("segments");
    let slides = any("slides");
    let chapters = any("platform_chapters");
    let videos = any("videos");
    let summary = m["platform_summary"]
        .as_object()
        .is_some_and(|x| !x.is_empty());
    let mut missing = vec![];
    if !transcript {
        missing.push("原文")
    }
    if !summary && !chapters {
        missing.push("智学摘要或章节")
    }
    if !slides {
        missing.push("课件")
    }
    let (status, msg) = if l["has_recording"] != true {
        ("no_recording", "暂无录播".into())
    } else if missing.is_empty() {
        ("ready", String::new())
    } else if transcript || slides || summary || chapters {
        let warning = m["limitations"].as_array().and_then(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .find(|text| text.starts_with("获取智学摘要失败"))
        });
        (
            "partial",
            warning
                .map(str::to_owned)
                .unwrap_or_else(|| format!("暂无{}", missing.join("、"))),
        )
    } else if videos {
        ("failed", "仅有回放，暂无可导出材料".into())
    } else {
        ("pending", String::new())
    };
    json!({"lesson_id":l["id"],"date":l["date"],"title":l["title"],"status":status,"message":msg,"has_transcript":transcript,"has_summary":summary,"has_chapters":chapters,"has_slides":slides,"has_video":videos})
}
fn snapshot(id: &str, items: &[Value], running: bool, error: &Value, updated: Value) -> Value {
    let count = |status: &str| items.iter().filter(|l| l["status"] == status).count();
    let pending = count("pending") + count("fetching");
    let status = if running {
        "running"
    } else if !error.is_null() || count("partial") + count("failed") + pending > 0 {
        "partial"
    } else {
        "completed"
    };
    json!({"course_id":id,"lessons":items,"total":items.len(),"status":status,"completed":count("ready"),"partial":count("partial"),"failed":count("failed"),"no_recording":count("no_recording"),"pending":pending,"error":error,"updated_at":updated})
}
pub fn batch_state(db: &Store, o: &str, id: &str) -> Result<Value, buaa_core::store::StoreError> {
    let prev = db
        .get(o, Kind::Meta, &format!("batch_fetch:{id}"))?
        .unwrap_or_default();
    let mut items = Vec::new();
    for l in db
        .list(o, Kind::Lesson)?
        .into_iter()
        .filter(|v| v["course_id"] == id)
    {
        let lid = field(&l, "id");
        let m = db.get(o, Kind::Material, lid)?.unwrap_or_default();
        let mut item = inventory(&l, &m);
        if let Some(old) = prev["lessons"]
            .as_array()
            .and_then(|v| v.iter().find(|x| x["lesson_id"] == lid))
        {
            if old["status"] == "fetching"
                && prev["status"] == "running"
                && item["status"] != "no_recording"
            {
                item["status"] = "fetching".into();
            } else if matches!(field(&item, "status"), "pending" | "failed")
                && matches!(field(old, "status"), "failed" | "partial")
            {
                item["status"] = "failed".into();
                if !field(old, "message").is_empty() {
                    item["message"] = old["message"].clone();
                }
            }
        }
        items.push(item);
    }
    items.sort_by(|a, b| {
        (field(a, "date"), field(a, "lesson_id")).cmp(&(field(b, "date"), field(b, "lesson_id")))
    });
    Ok(snapshot(
        id,
        &items,
        prev["status"] == "running",
        &prev["error"],
        prev["updated_at"].clone(),
    ))
}
impl SyncService {
    pub fn run_batch_sync(
        &self,
        owner: &str,
        id: &str,
        b: Batch,
        root: std::path::PathBuf,
    ) -> Result<(), String> {
        let work = Work::Batch(id.into(), b, root, owner.to_owned());
        let active = self.auth.authorize_work(&work).map_err(str::to_owned)?;
        let mut session = active.session.lock().unwrap();
        self.auth.with_session(&active, &mut session, |session| {
            self.sync(&active, session, work)
        })
    }
    fn batch(
        &self,
        a: &Arc<Active>,
        s: &mut Session,
        id: &str,
        b: Batch,
        _root: std::path::PathBuf,
        mut summary: Option<&mut String>,
    ) -> Result<(), SyncError> {
        let mut set_summary = |text: String| {
            if let Some(slot) = summary.as_deref_mut() {
                *slot = text;
            }
        };
        let o = &a.owner;
        let load = || -> Result<Vec<Value>, SyncError> {
            Ok(batch_state(&self.db.lock().unwrap(), o, id)
                .map_err(|_| SyncError::LocalStorage("读取批量获取进度"))?["lessons"]
                .as_array()
                .unwrap()
                .clone())
        };
        let save = |items: &[Value], running, error| {
            self.db
                .lock()
                .unwrap()
                .put(
                    o,
                    Kind::Meta,
                    &format!("batch_fetch:{id}"),
                    &snapshot(id, items, running, &error, json!(chrono::Utc::now())),
                )
                .map_err(|_| SyncError::LocalStorage("保存批量获取进度"))
        };
        let mut items = load()?;
        let course_missing_rid = {
            let db = self.db.lock().unwrap();
            db.get(o, Kind::Course, id)
                .map_err(|_| SyncError::LocalStorage("读取课程记录"))?
                .is_some_and(|c| {
                    let rid = field(&c, "recording_id").trim();
                    rid.is_empty() || rid == "0"
                })
        };
        if items.is_empty()
            || course_missing_rid
            || !s.credentials()["recording"].is_string()
            || matches!(b.scope.as_deref(), Some("daily" | "backfill"))
        {
            if let Err(e) = self.sync(a, s, Work::Course(id.into())) {
                if b.scope.as_deref() == Some("daily")
                    && matches!(e, SyncError::Network(Error::NoRecordingEntry))
                {
                    set_summary("这门课程未开通课堂录播".into());
                    save(&items, false, Value::Null)?;
                    return Ok(());
                }
                save(&items, false, json!(reason(&e)))?;
                return Err(e);
            }
            items = load()?;
        }
        let mut targets = vec![];
        for (i, item) in items.iter_mut().enumerate() {
            if item["status"] == "fetching" {
                item["status"] = "pending".into()
            }
            if matches!(b.scope.as_deref(), Some("daily" | "backfill"))
                && (item["has_transcript"] == true
                    || item["has_slides"] == true
                    || item["has_summary"] == true
                    || item["has_chapters"] == true)
            {
                continue;
            }
            if !b.matches(item)
                || item["status"] == "no_recording"
                || (item["status"] != "failed"
                    && (b.retry_failed_only
                        || item["has_transcript"] == true
                        || item["has_slides"] == true))
            {
                continue;
            }
            item["status"] = "pending".into();
            item["message"] = "".into();
            targets.push(i);
        }
        let mut fetched_ok = 0usize;
        let mut fetched_unavailable = 0usize;
        if !targets.is_empty() {
            self.auth.checkpoint(a, s)?;
            save(&items, true, Value::Null)?;
            let creds = s.credentials();
            let portal_token = field(&creds, "token").to_owned();
            let role = field(&creds, "role").to_owned();
            let recording = creds["recording"].as_str().map(str::to_owned);
            let shared_items = Mutex::new(items);
            let fatal_error: Mutex<Option<SyncError>> = Mutex::new(None);
            let aborted = std::sync::atomic::AtomicBool::new(false);
            let cursor = std::sync::atomic::AtomicUsize::new(0);
            let ok_counter = std::sync::atomic::AtomicUsize::new(0);
            let miss_counter = std::sync::atomic::AtomicUsize::new(0);
            let reason_for_fetch = if matches!(b.scope.as_deref(), Some("daily" | "backfill")) {
                FetchReason::Automation
            } else {
                FetchReason::Batch
            };
            let worker_count = targets.len().min(4);
            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    scope.spawn(|| {
                        let Ok(transport) = self.auth.transport_client() else {
                            return;
                        };
                        let Ok(mut worker_session) = Session::new(
                            Client(transport),
                            portal_token.clone(),
                            String::new(),
                            role.clone(),
                        ) else {
                            return;
                        };
                        if let Some(rec) = &recording {
                            if worker_session.set_recording_token(rec.clone()).is_err() {
                                return;
                            }
                        }
                        loop {
                            if aborted.load(std::sync::atomic::Ordering::Acquire) {
                                break;
                            }
                            let pos = cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(&i) = targets.get(pos) else {
                                break;
                            };
                            let lid = {
                                let mut guard = shared_items.lock().unwrap();
                                let lid = field(&guard[i], "lesson_id").to_owned();
                                guard[i]["status"] = "fetching".into();
                                guard[i]["message"] = "".into();
                                let _ = save(&guard, true, Value::Null);
                                lid
                            };
                            if !self.auth.is_current(a) {
                                aborted.store(true, std::sync::atomic::Ordering::Release);
                                let mut guard = shared_items.lock().unwrap();
                                guard[i]["status"] = "pending".into();
                                let mut err_slot = fatal_error.lock().unwrap();
                                if err_slot.is_none() {
                                    *err_slot = Some(Error::LoginRequired.into());
                                }
                                break;
                            }
                            let result = self.sync(
                                a,
                                &mut worker_session,
                                Work::Materials(lid.clone(), reason_for_fetch),
                            );
                            match result {
                                Ok(()) => {
                                    let loaded = {
                                        let db = self.db.lock().unwrap();
                                        match (
                                            db.get(o, Kind::Lesson, &lid),
                                            db.get(o, Kind::Material, &lid),
                                        ) {
                                            (Ok(Some(lesson)), Ok(Some(material))) => {
                                                Some((lesson, material))
                                            }
                                            _ => None,
                                        }
                                    };
                                    let mut guard = shared_items.lock().unwrap();
                                    if let Some((lesson, material)) = loaded {
                                        guard[i] = inventory(&lesson, &material);
                                    } else {
                                        guard[i]["status"] = "failed".into();
                                        guard[i]["message"] = "读取已保存的课堂材料失败".into();
                                    }
                                    if guard[i]["status"] == "pending" {
                                        guard[i]["status"] = "failed".into();
                                        guard[i]["message"] = "本节暂无课堂材料".into();
                                    }
                                    let counter = if matches!(
                                        field(&guard[i], "status"),
                                        "ready" | "partial"
                                    ) {
                                        &ok_counter
                                    } else {
                                        &miss_counter
                                    };
                                    counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                    let _ = save(&guard, true, Value::Null);
                                }
                                Err(
                                    e @ SyncError::Network(
                                        Error::LoginRequired | Error::RecordingAuth,
                                    ),
                                ) => {
                                    aborted.store(true, std::sync::atomic::Ordering::Release);
                                    let mut guard = shared_items.lock().unwrap();
                                    guard[i]["status"] = "pending".into();
                                    let mut err_slot = fatal_error.lock().unwrap();
                                    if err_slot.is_none() {
                                        *err_slot = Some(e);
                                    }
                                    break;
                                }
                                Err(e) => {
                                    let mut guard = shared_items.lock().unwrap();
                                    guard[i]["status"] = "failed".into();
                                    guard[i]["message"] = message(e).into();
                                    miss_counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                    let _ = save(&guard, true, Value::Null);
                                }
                            }
                        }
                    });
                }
            });
            items = shared_items.into_inner().unwrap();
            fetched_ok = ok_counter.into_inner();
            fetched_unavailable = miss_counter.into_inner();
            if let Some(e) = fatal_error.into_inner().unwrap() {
                for item in &mut items {
                    if item["status"] == "fetching" {
                        item["status"] = "pending".into();
                    }
                }
                save(&items, false, json!(reason(&e)))?;
                return Err(e);
            }
        }
        if fetched_ok + fetched_unavailable != targets.len() {
            let err = SyncError::Network(Error::Transport);
            save(&items, false, json!(reason(&err)))?;
            return Err(err);
        }
        let total = items.len();
        set_summary(if targets.is_empty() {
            if total == 0 {
                "暂无课次".into()
            } else {
                b.empty_summary(&items)
            }
        } else if fetched_ok > 0 && fetched_unavailable > 0 {
            format!("新增 {fetched_ok} 讲材料，{fetched_unavailable} 讲暂不可用")
        } else if fetched_ok > 0 {
            format!("新增 {fetched_ok} 讲材料（共 {total} 讲）")
        } else {
            format!("{fetched_unavailable} 讲暂不可用")
        });
        // Keep batch and automatic sync lightweight (transcript, summary, clues and slide URLs);
        // PPT images are cached on demand when exporting slide PDFs or slide-enabled packs.
        save(&items, false, Value::Null)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_summary_and_video_only_inventory() {
        let l = json!({"id":"l","has_recording":true,"date":"2026-09-01"});
        let item = inventory(&l, &json!({"videos":[{}]}));
        assert_eq!(item["status"], "failed");
        assert_eq!(inventory(&l, &json!({"slides":[{}]}))["status"], "partial");
        let mut b = Batch {
            scope: Some("daily".into()),
            start_date: Some("2026-12-17".parse().unwrap()),
            ..Default::default()
        };
        let text = b.empty_summary(std::slice::from_ref(&item));
        assert!(text.contains("2026-12-17") && text.contains("0 讲"));
        b.scope = Some("backfill".into());
        assert!(b.empty_summary(&[item]).contains("1 讲"));
    }
}
