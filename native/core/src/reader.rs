//! Account-bound local queries. Only the derived search index may be updated.
use crate::{
    assistant::{rows, s, window},
    catalogue, clues,
    course_pack::sanitize_filename,
    daily,
    materials::Segment,
    search,
    store::{RecordKind as Kind, Store, StoreError},
    workspace::{self, DataPaths, WorkspaceError},
};
use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum ReaderError {
    #[error(transparent)]
    Workspace(#[from] WorkspaceError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("没有当前账号")]
    NoActiveAccount,
    #[error("课程不存在：{0}")]
    CourseNotFound(String),
    #[error("课次不存在：{0}")]
    LessonNotFound(String),
    #[error("参数错误：{0}")]
    InvalidArgument(String),
}

pub struct Reader {
    store: Store,
    data_dir: PathBuf,
    search_index: PathBuf,
    owner: String,
    display_name: String,
}

#[derive(Debug, Serialize)]
pub struct StatusSummary {
    pub owner: String,
    pub display_name: String,
    pub semester: Value,
    pub data_dir: String,
    pub courses_count: usize,
    pub lessons_count: usize,
    pub synced_lessons_count: usize,
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TimetableResponse {
    pub semester: Value,
    pub start: Option<String>,
    pub weeks: Option<i64>,
    pub complete: bool,
    pub synced_at: Option<String>,
    pub rows: Vec<Value>,
}

#[derive(Debug, Serialize)]
pub struct CourseSummary {
    pub id: String,
    pub name: String,
    pub teachers: String,
    pub semester: String,
    pub lesson_count: Option<u64>,
    pub recording_count: Option<u64>,
    pub synced_lesson_count: usize,
}

#[derive(Debug, Serialize)]
pub struct LessonSummary {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub date: String,
    pub duration: Option<u64>,
    pub has_recording: bool,
    pub materials_ready: bool,
    pub has_platform_summary: bool,
    pub has_analysis: bool,
    pub brief: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    pub course_id: Option<String>,
    pub lesson_id: Option<String>,
    pub material_type: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub limit: Option<u32>,
    #[serde(default)]
    pub offset: u32,
}

#[derive(Debug, Serialize)]
pub struct LessonBrief {
    pub lesson: LessonSummary,
    pub materials_ready: bool,
    pub missing_reason: Option<String>,
    pub platform_summary: Value,
    pub platform_chapters: Vec<Value>,
    pub analysis_summary: Value,
    pub analysis_sections: Vec<Value>,
}

#[derive(Debug, Serialize)]
pub struct TranscriptWindow {
    pub materials_ready: bool,
    pub missing_reason: Option<String>,
    pub segments: Vec<Value>,
    pub truncated: bool,
    pub next_start: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct PptSnapshot {
    pub materials_ready: bool,
    pub missing_reason: Option<String>,
    pub pages: Vec<PptPage>,
}

#[derive(Debug, Serialize)]
pub struct PptPage {
    pub start: f64,
    pub url: String,
    pub cached_path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DeadlinesResponse {
    pub tasks: Vec<Value>,
    pub clues: Vec<Value>,
    pub unfetched_lessons_count: usize,
}

#[derive(Debug, Serialize)]
pub struct LibraryFile {
    pub id: String,
    pub course_id: String,
    pub course_name: String,
    pub lesson_id: Option<String>,
    pub kind: String,
    pub filename: String,
    pub created_at: String,
    pub available: bool,
    pub path: Option<String>,
}

fn invalid(message: &str) -> ReaderError {
    ReaderError::InvalidArgument(message.into())
}

fn date(raw: &str) -> Result<NaiveDate, ReaderError> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .filter(|d| raw.len() == 10 && d.to_string() == raw)
        .ok_or_else(|| invalid("日期必须为有效的 YYYY-MM-DD"))
}

fn validate_dates(from: Option<&str>, to: Option<&str>) -> Result<(), ReaderError> {
    let a = from.map(date).transpose()?;
    let b = to.map(date).transpose()?;
    if a.zip(b).is_some_and(|(a, b)| a > b) {
        return Err(invalid("开始日期晚于结束日期"));
    }
    Ok(())
}

fn missing(ready: bool, kind: &str) -> Option<String> {
    (!ready).then(|| format!("尚未在 BUAA Learn 中同步该课次{kind}"))
}

impl Reader {
    pub fn open(override_dir: Option<&Path>) -> Result<Self, ReaderError> {
        Self::open_paths(workspace::resolve_data_paths(override_dir)?)
    }

    pub fn open_paths(paths: DataPaths) -> Result<Self, ReaderError> {
        let store = workspace::open_readonly_store(&paths)?;
        Self::from_store(store, paths.data_dir, paths.search_index)
    }

    pub fn from_store(
        store: Store,
        data_dir: PathBuf,
        search_index: PathBuf,
    ) -> Result<Self, ReaderError> {
        let profile = store.get_setting("profile")?;
        let owner = s(&profile["owner"]).trim();
        if owner.is_empty() {
            return Err(ReaderError::NoActiveAccount);
        }
        Ok(Self {
            store,
            data_dir,
            search_index,
            owner: owner.into(),
            display_name: s(&profile["name"]).into(),
        })
    }

    fn record(&self, kind: Kind, id: &str) -> Result<Value, ReaderError> {
        Ok(self.store.get(&self.owner, kind, id)?.unwrap_or_default())
    }

    fn check_course(&self, id: Option<&str>) -> Result<(), ReaderError> {
        if let Some(id) = id {
            if self.record(Kind::Course, id)?.is_null() {
                return Err(ReaderError::CourseNotFound(id.into()));
            }
        }
        Ok(())
    }

    fn lesson(&self, id: &str) -> Result<Value, ReaderError> {
        self.store
            .get(&self.owner, Kind::Lesson, id)?
            .ok_or_else(|| ReaderError::LessonNotFound(id.into()))
    }

    fn synced_counts(&self, lessons: &[Value]) -> Result<HashMap<String, usize>, ReaderError> {
        let mut counts = HashMap::new();
        for lesson in lessons {
            let id = s(&lesson["id"]);
            if self
                .store
                .raw_record(&self.owner, Kind::Material, id)?
                .is_some()
                || self
                    .store
                    .raw_record(&self.owner, Kind::Analysis, id)?
                    .is_some()
            {
                *counts
                    .entry(s(&lesson["course_id"]).to_owned())
                    .or_default() += 1;
            }
        }
        Ok(counts)
    }

    pub fn status(&self) -> Result<StatusSummary, ReaderError> {
        let semester = self.record(Kind::Meta, "semester")?;
        let courses = self.store.list(&self.owner, Kind::Course)?;
        let lessons = self.store.list(&self.owner, Kind::Lesson)?;
        let schedules = [
            self.record(Kind::Meta, "schedule")?,
            self.record(Kind::Meta, "semester_schedule")?,
            self.record(Kind::Meta, "automation_schedule")?,
        ];
        let last_synced_at = courses
            .iter()
            .chain(&schedules)
            .chain([&semester])
            .flat_map(|r| [&r["synced_at"], &r["lessons_synced_at"]])
            .filter_map(Value::as_str)
            .filter_map(|raw| {
                chrono::DateTime::parse_from_rfc3339(raw)
                    .ok()
                    .map(|d| (d, raw))
            })
            .max()
            .map(|(_, raw)| raw.to_owned());
        Ok(StatusSummary {
            owner: self.owner.clone(),
            display_name: self.display_name.clone(),
            semester,
            data_dir: self.data_dir.display().to_string(),
            courses_count: courses.len(),
            lessons_count: lessons.len(),
            synced_lessons_count: self.synced_counts(&lessons)?.values().sum(),
            last_synced_at,
        })
    }

    pub fn today(&self, now: daily::InstantLocal) -> Result<Value, ReaderError> {
        let classes = self.timetable(None, None, None)?.rows;
        let DeadlinesResponse { tasks, clues, .. } = self.deadlines(None, false)?;
        Ok(daily::today(
            daily::Dashboard {
                classes,
                tasks,
                clues,
                ..Default::default()
            },
            now,
        ))
    }

    pub fn timetable(
        &self,
        week: Option<i64>,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<TimetableResponse, ReaderError> {
        validate_dates(from, to)?;
        let semester = self.record(Kind::Meta, "semester")?;
        let schedule = self.record(Kind::Meta, "schedule")?;
        let mut table = catalogue::with_teaching_calendar(
            catalogue::timetable(&self.store, &self.owner, &semester, &schedule)?,
            &semester,
        );
        let start = table["start"].as_str().map(str::to_owned);
        let weeks = table["weeks"].as_i64();
        let mut rows = table["rows"]
            .as_array_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        if let Some(w) = week {
            if w < 1 || from.is_some() || to.is_some() {
                return Err(invalid("教学周从 1 开始，不能与日期范围同时使用"));
            }
            let first = date(
                start
                    .as_deref()
                    .ok_or_else(|| invalid("缺少学期开始日期"))?,
            )?;
            let monday = first
                .checked_sub_days(Days::new(first.weekday().num_days_from_monday().into()))
                .ok_or_else(|| invalid("日期越界"))?;
            rows.retain(|r| {
                date(s(&r["date"])).is_ok_and(|d| (d - monday).num_days().div_euclid(7) + 1 == w)
            });
        } else if from.is_some() || to.is_some() {
            rows.retain(|r| {
                r["date"].as_str().is_some_and(|d| {
                    date(d).is_ok() && from.is_none_or(|a| d >= a) && to.is_none_or(|b| d <= b)
                })
            });
        }
        Ok(TimetableResponse {
            semester,
            start,
            weeks,
            complete: table["complete"] == true,
            synced_at: table["synced_at"].as_str().map(str::to_owned),
            rows,
        })
    }

    pub fn list_courses(&self, semester: Option<&str>) -> Result<Vec<CourseSummary>, ReaderError> {
        let mut courses = self.store.list(&self.owner, Kind::Course)?;
        let lessons = self.store.list(&self.owner, Kind::Lesson)?;
        catalogue::apply_lesson_counts(&mut courses, &lessons);
        let synced = self.synced_counts(&lessons)?;
        courses.retain(|c| semester.is_none_or(|term| c["semester"] == term));
        courses.sort_by(|a, b| {
            s(&a["name"])
                .cmp(s(&b["name"]))
                .then(s(&a["id"]).cmp(s(&b["id"])))
        });
        Ok(courses
            .iter()
            .map(|c| CourseSummary {
                id: s(&c["id"]).into(),
                name: s(&c["name"]).into(),
                teachers: s(&c["teachers"]).into(),
                semester: s(&c["semester"]).into(),
                lesson_count: c["lesson_count"].as_u64(),
                recording_count: c["recording_count"].as_u64(),
                synced_lesson_count: synced.get(s(&c["id"])).copied().unwrap_or_default(),
            })
            .collect())
    }

    fn summary(&self, mut l: Value) -> Result<LessonBrief, ReaderError> {
        let id = s(&l["id"]);
        let m = self.record(Kind::Material, id)?;
        let a = self.record(Kind::Analysis, id)?;
        catalogue::enrich(&mut l, &a, &m);
        let materials_ready = !m.is_null();
        let lesson = LessonSummary {
            id: s(&l["id"]).into(),
            course_id: s(&l["course_id"]).into(),
            title: s(&l["title"]).into(),
            date: s(&l["date"]).into(),
            duration: l["duration"].as_u64(),
            has_recording: l["has_recording"] == true,
            materials_ready,
            has_platform_summary: l["has_platform_summary"] == true,
            has_analysis: l["has_analysis"] == true,
            brief: s(&l["brief"]).into(),
        };
        Ok(LessonBrief {
            lesson,
            materials_ready,
            missing_reason: missing(materials_ready, "材料"),
            platform_summary: m["platform_summary"].clone(),
            platform_chapters: rows(&m["platform_chapters"]).to_vec(),
            analysis_summary: a["summary"].clone(),
            analysis_sections: rows(&a["sections"]).to_vec(),
        })
    }

    pub fn list_lessons(&self, course_id: &str) -> Result<Vec<LessonSummary>, ReaderError> {
        self.check_course(Some(course_id))?;
        let mut lessons = self.store.list(&self.owner, Kind::Lesson)?;
        lessons.retain(|l| l["course_id"] == course_id);
        lessons.sort_by(|a, b| s(&b["date"]).cmp(s(&a["date"])));
        lessons
            .into_iter()
            .map(|l| Ok(self.summary(l)?.lesson))
            .collect()
    }

    pub fn lesson_brief(&self, lesson_id: &str) -> Result<LessonBrief, ReaderError> {
        self.summary(self.lesson(lesson_id)?)
    }

    pub fn search(&self, req: SearchRequest) -> Result<Value, ReaderError> {
        let from = req.date_from.filter(|v| !v.is_empty());
        let to = req.date_to.filter(|v| !v.is_empty());
        validate_dates(from.as_deref(), to.as_deref())?;
        let filter = search::Filter {
            query: req.query,
            course_id: req.course_id.unwrap_or_default(),
            material_type: req.material_type.unwrap_or_default(),
            date_from: from.unwrap_or_default(),
            date_to: to.unwrap_or_default(),
            limit: req.limit,
            offset: req.offset,
        };
        Ok(search::search_with_fallback(
            &self.search_index,
            &self.store,
            &self.owner,
            &filter,
            req.lesson_id.as_deref().unwrap_or_default(),
        )?)
    }

    pub fn transcript_window(
        &self,
        lesson_id: &str,
        start: f64,
        end: f64,
        max_chars: Option<usize>,
    ) -> Result<TranscriptWindow, ReaderError> {
        if !start.is_finite() || !end.is_finite() || start < 0. || end < start {
            return Err(invalid("字幕时间范围无效"));
        }
        self.lesson(lesson_id)?;
        let material = self.record(Kind::Material, lesson_id)?;
        let ready = !rows(&material["segments"]).is_empty();
        let mut remaining = max_chars.unwrap_or(8000).clamp(200, 32000);
        let mut segments = Vec::new();
        let mut next_start = None;
        let mut truncated = false;
        let mut candidates = window(&material, start, end).into_iter().peekable();
        while let Some(mut segment) = candidates.next() {
            // Adjacent subtitles often share an endpoint. Don't repeat the previous page.
            if segment["start"].as_f64().is_some_and(|t| t < start)
                && segment["end"].as_f64() == Some(start)
                && candidates
                    .peek()
                    .is_some_and(|v| v["start"].as_f64() == Some(start))
            {
                continue;
            }
            let text = s(&segment["text"]);
            let length = text.chars().count();
            if segments.len() == 60 || length > remaining {
                truncated = true;
                if segments.is_empty() {
                    // A single oversized subtitle cannot be split using a time cursor.
                    segment["text"] = json!(text.chars().take(remaining).collect::<String>());
                    segments.push(segment);
                    next_start = candidates.peek().and_then(|v| v["start"].as_f64());
                } else {
                    next_start = segment["start"].as_f64();
                }
                break;
            }
            remaining -= length;
            segments.push(segment);
        }
        Ok(TranscriptWindow {
            materials_ready: ready,
            missing_reason: missing(ready, "字幕材料"),
            segments,
            truncated,
            next_start,
        })
    }

    fn local_file(&self, root: &str, parts: &[&str]) -> Option<String> {
        if !safe(&self.owner) {
            return None;
        }
        let mut path = self.data_dir.canonicalize().ok()?;
        for component in [root, self.owner.as_str()]
            .into_iter()
            .chain(parts.iter().copied())
        {
            path.push(component);
            if path.canonicalize().ok()? != path {
                return None;
            }
        }
        path.is_file().then(|| path.display().to_string())
    }

    pub fn ppt_at(
        &self,
        lesson_id: &str,
        seconds: f64,
        include_previous: bool,
    ) -> Result<PptSnapshot, ReaderError> {
        if !seconds.is_finite() || seconds < 0. {
            return Err(invalid("课件时间无效"));
        }
        self.lesson(lesson_id)?;
        let m = self.record(Kind::Material, lesson_id)?;
        let mut slides: Vec<_> = rows(&m["slides"])
            .iter()
            .filter_map(|v| {
                let url = v["url"].as_str()?;
                let start = v["start"].as_f64()?;
                (start >= 0.
                    && !url.is_empty()
                    && (url.starts_with("https://") || url.starts_with("http://")))
                .then_some((start, url))
            })
            .collect();
        let ready = !slides.is_empty();
        slides.retain(|(t, _)| *t <= seconds);
        slides.sort_by(|a, b| a.0.total_cmp(&b.0));
        let skip = slides
            .len()
            .saturating_sub(1 + usize::from(include_previous));
        let pages = slides
            .into_iter()
            .skip(skip)
            .map(|(start, url)| PptPage {
                start,
                url: url.into(),
                cached_path: self
                    .local_file("slide-cache", &[&format!("{:x}", Sha256::digest(url))]),
            })
            .collect();
        Ok(PptSnapshot {
            materials_ready: ready,
            missing_reason: missing(ready, "课件材料"),
            pages,
        })
    }

    pub fn deadlines(
        &self,
        course_id: Option<&str>,
        include_done: bool,
    ) -> Result<DeadlinesResponse, ReaderError> {
        self.check_course(course_id)?;
        let matches = |v: &Value| course_id.is_none_or(|c| v["course_id"] == c);
        let mut tasks = self.store.list(&self.owner, Kind::Task)?;
        tasks.retain(|t| {
            matches(t)
                && t["superseded"] != true
                && t["confirmed"] != false
                && t["status"] != "pending"
                && (t["confirmed"] == true
                    || t["status"] == "confirmed"
                    || t["source_clue_id"].is_string())
        });
        let confirmed: HashSet<_> = tasks
            .iter()
            .filter_map(|t| t["source_clue_id"].as_str().map(str::to_owned))
            .collect();
        tasks.retain(|t| include_done || t["done"] != true);
        let states = self.record(Kind::Meta, "clue_states")?;
        let courses = self.store.list(&self.owner, Kind::Course)?;
        let mut clues = Vec::new();
        let mut unfetched_lessons_count = 0;
        for l in self
            .store
            .list(&self.owner, Kind::Lesson)?
            .iter()
            .filter(|l| matches(l))
        {
            let cid = s(&l["course_id"]);
            let lid = s(&l["id"]);
            let m = self.record(Kind::Material, lid)?;
            if m.is_null() {
                unfetched_lessons_count += 1;
                continue;
            }
            let name = courses
                .iter()
                .find(|c| c["id"] == cid)
                .map_or(&l["course_name"], |c| &c["name"]);
            for clue in clues::extract(cid, lid, &segments(&m)) {
                let state = &states[&clue.id];
                if confirmed.contains(&clue.id)
                    || matches!(
                        state["status"].as_str().or(state.as_str()),
                        Some("ignored" | "confirmed")
                    )
                {
                    continue;
                }
                let mut item = json!(clue);
                item["status"] = json!("pending");
                item["course_id"] = json!(cid);
                item["course_name"] = name.clone();
                item["lesson_id"] = json!(lid);
                item["lesson_title"] = l["title"].clone();
                item["lesson_date"] = l["date"].clone();
                clues.push(item);
            }
        }
        Ok(DeadlinesResponse {
            tasks,
            clues,
            unfetched_lessons_count,
        })
    }

    pub fn library_files(&self, course_id: Option<&str>) -> Result<Vec<LibraryFile>, ReaderError> {
        self.check_course(course_id)?;
        let mut result = Vec::new();
        for (kind, key, meta) in self.store.exported_files(&self.owner)? {
            let aid = s(&meta["artifact_id"]);
            let id = format!(
                "{:x}",
                Sha256::digest(format!("{}\0{kind}\0{key}\0{aid}", self.owner))
            );
            let mut filename = s(&meta["filename"]).to_owned();
            let (category, cid, lesson_id, folder, file, created) =
                if kind == "meta" && key.starts_with("pack_artifact:") {
                    if key != format!("pack_artifact:{aid}") {
                        continue;
                    }
                    let cid = s(&meta["course_id"]);
                    let Some((_, ext @ ("zip" | "pdf" | "md" | "txt"))) = filename.rsplit_once('.')
                    else {
                        continue;
                    };
                    (
                        "pack",
                        cid.to_owned(),
                        None,
                        cid.to_owned(),
                        format!("course-pack.{ext}"),
                        &meta["exported_at"],
                    )
                } else {
                    let slides = kind == "slides_pdf";
                    let lid = if slides { &key } else { s(&meta["lesson_id"]) };
                    if lid.is_empty() {
                        continue;
                    }
                    let Some(lesson) = self.store.get(&self.owner, Kind::Lesson, lid)? else {
                        continue;
                    };
                    let (category, file) = if slides {
                        filename = s(&lesson["title"]).to_owned();
                        ("slides", "slides.pdf")
                    } else if filename.ends_with(".md") {
                        ("notes", "lesson.md")
                    } else if filename.ends_with(".txt") {
                        ("transcript", "lesson.txt")
                    } else {
                        continue;
                    };
                    (
                        category,
                        s(&lesson["course_id"]).to_owned(),
                        Some(lid.to_owned()),
                        format!("lesson-{:x}", Sha256::digest(lid)),
                        file.to_owned(),
                        &meta["created_at"],
                    )
                };
            if cid.is_empty() || course_id.is_some_and(|c| c != cid) {
                continue;
            }
            let Some(course) = self.store.get(&self.owner, Kind::Course, &cid)? else {
                continue;
            };
            let name = s(&course["name"]);
            if category == "slides" {
                if !name.trim().is_empty() {
                    filename = format!("{} · {filename}", name.trim())
                }
                filename = format!("{}-去重课件.pdf", sanitize_filename(&filename));
            }
            let path = if safe(&folder)
                && !aid.is_empty()
                && aid.bytes().all(|c| c.is_ascii_alphanumeric())
            {
                self.local_file("exports", &[&folder, aid, &file])
            } else {
                None
            };
            result.push(LibraryFile {
                id,
                course_id: cid,
                course_name: name.into(),
                lesson_id,
                kind: category.into(),
                filename,
                created_at: s(created).into(),
                available: path.is_some(),
                path,
            });
        }
        Ok(result)
    }
}

fn safe(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}

fn segments(material: &Value) -> Vec<Segment> {
    rows(&material["segments"])
        .iter()
        .enumerate()
        .filter_map(|(idx, row)| {
            let text = s(&row["text"]).trim();
            if text.is_empty() {
                return None;
            }
            let start = row["start"].as_f64().unwrap_or_default().max(0.);
            Some(Segment {
                id: row["id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("seg-{idx}")),
                start,
                end: row["end"]
                    .as_f64()
                    .filter(|e| *e >= start)
                    .unwrap_or(start + 3.),
                text: text.into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> Reader {
        let mut store = Store::open(":memory:".as_ref()).unwrap();
        store
            .set_setting(
                "profile",
                &json!({"owner":"owner_a","name":"A","cookie":"SECRET"}),
            )
            .unwrap();
        store.set_setting("api_key", &json!("SECRET")).unwrap();
        for (owner, cid, lid) in [("owner_a", "c", "l"), ("owner_b", "SECRET", "SECRET")] {
            store.put(owner,Kind::Course,cid,&json!({"id":cid,"name":cid,"semester":"term","synced_at":"2026-03-02T08:00:00+08:00"})).unwrap();
            store.put(owner,Kind::Lesson,lid,&json!({"id":lid,"course_id":cid,"date":"2026-03-02","title":lid,"duration_seconds":42,"has_recording":true})).unwrap();
        }
        store
            .put(
                "owner_b",
                Kind::Material,
                "l",
                &json!({"segments":[{"text":"SECRET"}]}),
            )
            .unwrap();
        Reader::from_store(store, PathBuf::new(), ":memory:".into()).unwrap()
    }

    fn put(r: &mut Reader, kind: Kind, id: &str, body: Value) {
        r.store.put("owner_a", kind, id, &body).unwrap()
    }

    #[test]
    fn requires_active_profile() {
        for profile in [Value::Null, json!({"owner":"  "})] {
            let store = Store::open(":memory:".as_ref()).unwrap();
            store.set_setting("profile", &profile).unwrap();
            assert!(matches!(
                Reader::from_store(store, PathBuf::new(), PathBuf::new()),
                Err(ReaderError::NoActiveAccount)
            ));
        }
    }

    #[test]
    fn only_active_account_and_no_profile_secrets() {
        let mut r = fixture();
        put(
            &mut r,
            Kind::Analysis,
            "l",
            json!({"summary":"分析","sections":[{"title":"笔记"}]}),
        );
        put(
            &mut r,
            Kind::Lesson,
            "new",
            json!({"id":"new","course_id":"c","date":"2026-03-03"}),
        );
        put(
            &mut r,
            Kind::Material,
            "new",
            json!({"platform_summary":{"overview":"课堂"},"platform_chapters":[{"title":"章节"}]}),
        );
        let status = r.status().unwrap();
        assert_eq!(
            (
                status.courses_count,
                status.lessons_count,
                status.synced_lessons_count
            ),
            (1, 2, 2)
        );
        assert_eq!(
            status.last_synced_at.as_deref(),
            Some("2026-03-02T08:00:00+08:00")
        );
        let courses = r.list_courses(None).unwrap();
        assert_eq!(courses[0].synced_lesson_count, 2);
        assert!(r.list_courses(Some("other")).unwrap().is_empty());
        let lessons = r.list_lessons("c").unwrap();
        assert_eq!(lessons[0].brief, "课堂");
        assert_eq!(lessons[1].duration, Some(42));
        let brief = r.lesson_brief("l").unwrap();
        assert_eq!(brief.analysis_summary, "分析");
        assert!(!brief.materials_ready);
        assert!(!json!([status, courses, lessons, brief])
            .to_string()
            .contains("SECRET"));
        assert!(matches!(
            r.list_lessons("SECRET"),
            Err(ReaderError::CourseNotFound(_))
        ));
        assert!(matches!(
            r.lesson_brief("SECRET"),
            Err(ReaderError::LessonNotFound(_))
        ));
    }

    #[test]
    fn missing_materials_and_invalid_ranges() {
        let r = fixture();
        let b = r.lesson_brief("l").unwrap();
        let w = r.transcript_window("l", 0., 10., None).unwrap();
        let p = r.ppt_at("l", 0., true).unwrap();
        for value in [json!(b), json!(w), json!(p)] {
            assert_eq!(value["materials_ready"], false);
            assert!(s(&value["missing_reason"]).contains("BUAA Learn"));
        }
        assert!(
            w.segments.is_empty() && !w.truncated && w.next_start.is_none() && p.pages.is_empty()
        );
        assert!(r.transcript_window("l", 2., 1., None).is_err());
        assert!(r.ppt_at("l", f64::NAN, false).is_err());
    }

    #[test]
    fn calendar_filters_and_today_statuses() {
        let mut r = fixture();
        put(&mut r, Kind::Meta, "semester", json!({"id":"2025-20262"}));
        put(
            &mut r,
            Kind::Meta,
            "schedule",
            json!({"semester":"2025-20262","rows":[
            {"date":"2026-03-08","time":"08:00-09:00"},{"date":"2026-03-08","time":"09:00-10:00"},
            {"date":"2026-03-08","time":"10:00-11:00"},{"date":"2026-03-09","time":"10:00-11:00"}]}),
        );
        assert_eq!(r.timetable(Some(1), None, None).unwrap().rows.len(), 3);
        assert_eq!(r.timetable(Some(2), None, None).unwrap().rows.len(), 1);
        assert_eq!(
            r.timetable(None, Some("2026-03-09"), Some("2026-03-09"))
                .unwrap()
                .rows
                .len(),
            1
        );
        assert!(r.timetable(Some(0), None, None).is_err());
        assert!(r.timetable(None, None, Some("2026-02-29")).is_err());
        let data = r
            .today("2026-03-08T09:30:00+08:00".parse().unwrap())
            .unwrap();
        let statuses: Vec<_> = rows(&data["today_classes"])
            .iter()
            .map(|c| s(&c["status"]))
            .collect();
        assert_eq!(statuses, ["finished", "ongoing", "upcoming"]);
    }

    #[test]
    fn search_scope_preserves_account_coverage() {
        let mut r = fixture();
        put(&mut r, Kind::Course, "d", json!({"id":"d","name":"d"}));
        for lid in ["d1", "d2"] {
            put(&mut r, Kind::Lesson, lid, json!({"id":lid,"course_id":"d"}));
        }
        for lid in ["l", "d1"] {
            put(
                &mut r,
                Kind::Material,
                lid,
                json!({"segments":[{"text":"线性代数"}]}),
            );
        }
        let mut req = SearchRequest {
            query: "线性代数".into(),
            ..Default::default()
        };
        let all = r
            .search(SearchRequest {
                query: req.query.clone(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(all["total"], 2);
        assert_eq!(all["coverage"]["unfetched_lessons"], 1);
        assert_eq!(all["coverage"]["unfetched_courses"][0]["course_id"], "d");
        req.lesson_id = Some("l".into());
        let scoped = r.search(req).unwrap();
        assert_eq!(scoped["coverage"], all["coverage"]);
        assert_eq!(scoped["total"], 1);
        assert_eq!(scoped["hits"][0]["lesson_id"], "l");
        assert!(r
            .search(SearchRequest {
                date_from: Some("2026-3-1".into()),
                ..Default::default()
            })
            .is_err());
    }

    #[test]
    fn unicode_window_and_segment_limit_resume_at_first_omitted_start() {
        let mut r = fixture();
        let segments: Vec<_> = (0..62)
            .map(|i| json!({"start":i,"end":i+1,"text":"字".repeat(100)}))
            .collect();
        put(&mut r, Kind::Material, "l", json!({"segments":segments}));
        let page = r.transcript_window("l", 0., 65., Some(200)).unwrap();
        assert_eq!(page.segments.len(), 2);
        assert!(page.truncated);
        assert_eq!(page.next_start, Some(2.));
        let next = r
            .transcript_window("l", page.next_start.unwrap(), 65., None)
            .unwrap();
        assert_eq!(next.segments[0]["start"], 2);
        assert!(!next.truncated);
        assert_eq!(
            r.transcript_window("l", 0., 65., None).unwrap().next_start,
            Some(60.)
        );
    }

    #[test]
    fn deadlines_exclude_ignored_confirmed_superseded_and_done() {
        let mut r = fixture();
        let m = json!({"segments":[{"text":"请大家提交实验报告","start":1}]});
        for id in ["l", "ignored", "confirmed", "missing"] {
            put(&mut r, Kind::Lesson, id, json!({"course_id":"c","id":id}));
            if id != "missing" {
                put(&mut r, Kind::Material, id, m.clone())
            }
        }
        let id = |lid| clues::extract("c", lid, &segments(&m))[0].id.clone();
        put(
            &mut r,
            Kind::Meta,
            "clue_states",
            json!({(id("ignored")):{"status":"ignored"},(id("confirmed")):{"status":"confirmed"}}),
        );
        for key in ["active", "old", "done", "draft"] {
            put(
                &mut r,
                Kind::Task,
                key,
                json!({"course_id":"c","id":key,"confirmed":key!="draft","done":key=="done","superseded":key=="old"}),
            );
        }
        let d = r.deadlines(Some("c"), false).unwrap();
        assert_eq!(d.unfetched_lessons_count, 1);
        assert_eq!(d.tasks.len(), 1);
        assert_eq!(d.clues.len(), 1);
        assert_eq!(d.clues[0]["lesson_id"], "l");
        assert_eq!(r.deadlines(None, true).unwrap().tasks.len(), 2);
        let today = r
            .today("2026-03-08T09:30:00+08:00".parse().unwrap())
            .unwrap();
        assert_eq!(today["pending_clues"], json!(d.clues));
        assert_eq!(today["upcoming_tasks"], json!(d.tasks));
    }

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn with_dir() -> (Reader, Temp) {
        let mut r = fixture();
        let path = std::env::temp_dir().join(format!(
            "buaa-reader-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        r.data_dir = path.canonicalize().unwrap();
        (r, Temp(path))
    }

    #[test]
    fn slides_are_sorted_cached_and_confined() {
        let (mut r, _temp) = with_dir();
        let dir = r.data_dir.join("slide-cache/owner_a");
        fs::create_dir_all(&dir).unwrap();
        let cached = dir.join(format!("{:x}", Sha256::digest("https://a")));
        fs::write(&cached, []).unwrap();
        #[cfg(unix)]
        {
            let outside = r.data_dir.join("other");
            fs::write(&outside, []).unwrap();
            std::os::unix::fs::symlink(
                outside,
                dir.join(format!("{:x}", Sha256::digest("https://b"))),
            )
            .unwrap();
        }
        put(
            &mut r,
            Kind::Material,
            "l",
            json!({"slides":[{"start":5,"url":"https://b"},{"start":1,"url":"https://a"},{"start":8,"url":"https://c"}]}),
        );
        let p = r.ppt_at("l", 5., true).unwrap();
        assert_eq!(p.pages.len(), 2);
        assert_eq!(p.pages[0].cached_path.as_deref(), cached.to_str());
        assert!(p.pages[1].cached_path.is_none());
        assert_eq!(r.ppt_at("l", 6., false).unwrap().pages[0].start, 5.);
        assert!(r.ppt_at("l", 0., true).unwrap().pages.is_empty());
    }

    #[test]
    fn exports_match_desktop_paths_and_report_missing_files() {
        let (mut r, _temp) = with_dir();
        let root = r.data_dir.join("exports/owner_a");
        let folder = root.join(format!("lesson-{:x}", Sha256::digest("l")));
        for (aid, name, file) in [("m", "x.md", "lesson.md"), ("t", "x.txt", "lesson.txt")] {
            put(
                &mut r,
                Kind::Meta,
                &format!("lesson_file:{aid}"),
                json!({"lesson_id":"l","artifact_id":aid,"filename":name}),
            );
            fs::create_dir_all(folder.join(aid)).unwrap();
            fs::write(folder.join(aid).join(file), []).unwrap();
        }
        put(&mut r, Kind::SlidesPdf, "l", json!({"artifact_id":"s"}));
        put(
            &mut r,
            Kind::Meta,
            "pack_artifact:p",
            json!({"course_id":"c","artifact_id":"p","filename":"x.zip"}),
        );
        fs::create_dir_all(root.join("c/p")).unwrap();
        fs::write(root.join("c/p/course-pack.zip"), []).unwrap();
        let files = r.library_files(Some("c")).unwrap();
        assert_eq!(files.len(), 4);
        for kind in ["notes", "transcript", "pack", "slides"] {
            let file = files.iter().find(|f| f.kind == kind).unwrap();
            assert_eq!(file.available, kind != "slides");
            assert_eq!(file.path.is_some(), file.available);
        }
        assert!(r.library_files(Some("SECRET")).is_err());
    }

    #[test]
    fn open_uses_readonly_store_and_falls_back_when_search_index_is_unwritable() {
        let path = std::env::temp_dir().join(format!(
            "buaa-reader-open-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        let _guard = Temp(path.clone());
        let mut writer = Store::open(&path.join(workspace::DB_FILENAME)).unwrap();
        writer
            .set_setting("profile", &json!({"owner":"owner_a","name":"Alice"}))
            .unwrap();
        writer
            .put(
                "owner_a",
                Kind::Course,
                "c1",
                &json!({"id":"c1","name":"操作系统"}),
            )
            .unwrap();
        writer
            .put(
                "owner_a",
                Kind::Lesson,
                "l1",
                &json!({"id":"l1","course_id":"c1","title":"第 1 讲","date":"2026-03-08"}),
            )
            .unwrap();
        writer
            .put(
                "owner_a",
                Kind::Material,
                "l1",
                &json!({"segments":[{"start":1,"end":3,"text":"进程调度算法"}]}),
            )
            .unwrap();
        // Block the disk search index path with a directory so search_with_fallback uses :memory:.
        fs::create_dir(path.join(workspace::SEARCH_INDEX_FILENAME)).unwrap();

        let reader = Reader::open(Some(&path)).unwrap();
        let status = reader.status().unwrap();
        assert_eq!(status.owner, "owner_a");
        assert_eq!(status.synced_lessons_count, 1);

        let result = reader
            .search(SearchRequest {
                query: "进程调度".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(result["hits"].as_array().unwrap().len(), 1);
        assert_eq!(result["hits"][0]["lesson_id"], "l1");
        drop(writer);
    }
}
