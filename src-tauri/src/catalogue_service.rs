//! One timetable and lesson catalogue for Today, courses and automation.
use super::*;
pub(super) fn with_teaching_calendar(mut data: Value, semester: &Value) -> Value {
    if data["start"].is_string() && data["weeks"].is_number() {
        return data;
    }
    let (start, weeks) = match semester["id"].as_str() {
        Some("2026-20271") => ("2026-09-07", 19),
        Some("2026-20272") => ("2027-03-01", 18),
        Some("2026-20273") => ("2027-07-05", 8),
        _ => return data,
    };
    data["start"] = json!(start);
    data["weeks"] = json!(weeks);
    data
}

pub(super) fn timetable(
    store: &Store,
    owner: &str,
    semester: &Value,
    schedule: &Value,
) -> Result<Value, StoreError> {
    let synced = |v: &Value| {
        v["synced_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    };
    if let Some(mut cached) = store.get(owner, Kind::Meta, "semester_schedule")? {
        if cached["semester"] == semester["id"] && cached["rows"].is_array() {
            // The rolling sync may have fresher dates than the last full term sync.
            // Replace whole days (including parallel classes), retaining other weeks.
            if schedule["semester"] == semester["id"] && synced(schedule) > synced(&cached) {
                let fresh = rows(&schedule["rows"]);
                let dates: std::collections::HashSet<_> =
                    fresh.iter().filter_map(|r| r["date"].as_str()).collect();
                let current = cached["rows"].as_array_mut().unwrap();
                current.retain(|row| {
                    !row["date"]
                        .as_str()
                        .is_some_and(|date| dates.contains(date))
                });
                current.extend_from_slice(fresh);
                current.sort_by(|a, b| a["date"].as_str().cmp(&b["date"].as_str()));
            }
            cached["complete"] = json!(true);
            return Ok(cached);
        }
    }
    let recent = store
        .get(owner, Kind::Meta, "automation_schedule")?
        .unwrap_or_default();
    // Electron saved only the current week in an unscoped schedule, just
    // after saving the rolling window. A newer native sync covers both.
    let newer_native = schedule["semester"].is_string() && synced(schedule) > synced(&recent);
    let candidates = if newer_native {
        [schedule, &recent]
    } else {
        [&recent, schedule]
    };
    let fallback = candidates
        .into_iter()
        .find(|v| {
            v["rows"].is_array()
                && (v["semester"].is_null() || v["semester"] == semester["id"])
                && (v["synced_at"].is_string() || !rows(&v["rows"]).is_empty())
        })
        .unwrap_or(&Value::Null);
    Ok(json!({"rows":rows(&fallback["rows"]),"complete":false,"synced_at":fallback["synced_at"]}))
}

// Use the same account's catalogue as the lesson list. A missing catalogue
// is not evidence of zero recordings (e.g. before the first course sync).
pub(super) fn apply_lesson_counts(courses: &mut [Value], lessons: &[Value]) {
    let mut counts = HashMap::new();
    for lesson in lessons {
        if let Some(id) = lesson["course_id"].as_str() {
            let (total, recordings) = counts.entry(id).or_insert((0usize, 0usize));
            *total += 1;
            *recordings += usize::from(lesson["has_recording"] == true);
        }
    }
    for course in courses {
        if let Some((total, recordings)) = course["id"].as_str().and_then(|id| counts.get(id)) {
            course["lesson_count"] = json!(total);
            course["recording_count"] = json!(recordings);
        } else {
            let synced = course["synced_at"]
                .as_str()
                .or_else(|| course["lessons_synced_at"].as_str())
                .is_some_and(|s| !s.trim().is_empty());
            if !synced {
                if let Some(obj) = course.as_object_mut() {
                    obj.remove("lesson_count");
                    obj.remove("recording_count");
                }
            }
        }
    }
}
fn titles<'a>(items: impl Iterator<Item = &'a Value>) -> String {
    items
        .take(3)
        .filter_map(|v| v["title"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn enrich(lesson: &mut Value, analysis: &Value, material: &Value) {
    let chapters = rows(&material["platform_chapters"]);
    let summary = &material["platform_summary"];
    let overview = summary["overview"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let brief = if let Some(text) = overview {
        text.chars().take(80).collect()
    } else {
        titles(chapters.iter())
    };
    let keywords = rows(&summary["keywords"])
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(4)
        .collect::<Vec<_>>();
    if !brief.is_empty() {
        lesson["brief"] = json!(brief);
    }
    if !keywords.is_empty() {
        lesson["keywords"] = json!(keywords);
    }
    lesson["has_platform_summary"] =
        json!(!chapters.is_empty() || overview.is_some() || !keywords.is_empty());
    lesson["has_materials"] = json!(!material.is_null());
    lesson["has_analysis"] = json!(!analysis.is_null());
    if lesson["duration"].is_null() && lesson["duration_seconds"].is_number() {
        lesson["duration"] = lesson["duration_seconds"].clone();
    }
    if lesson["teacher"].is_null() && lesson["teachers"].is_string() {
        lesson["teacher"] = lesson["teachers"].clone();
    }
}

pub(super) async fn course(State(state): State<Shared>, Path(id): Path<String>) -> ApiResult {
    account(state, move |store, owner| {
        let mut course = store.get(owner, Kind::Course, &id)?.ok_or(MISSING)?;
        let mut lessons = store.list(owner, Kind::Lesson)?;
        lessons.retain(|lesson| lesson["course_id"] == id);
        apply_lesson_counts(std::slice::from_mut(&mut course), &lessons);
        lessons.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
        for item in &mut lessons {
            let lesson_id = item["id"].as_str().ok_or(INTERNAL)?;
            let analysis = store
                .get(owner, Kind::Analysis, lesson_id)?
                .unwrap_or_default();
            let material = store
                .get(owner, Kind::Material, lesson_id)?
                .unwrap_or_default();
            enrich(item, &analysis, &material);
        }
        let rule = store.get(owner, Kind::Automation, &id)?;
        Ok(json!({"course":course,"lessons":lessons,"automation":rule}))
    })
    .await
}
