//! One timetable and lesson catalogue for Today, courses and automation.
use crate::{
    assistant::rows,
    store::{RecordKind as Kind, Store, StoreError},
};
use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn teaching_calendar(semester_id: &str) -> Option<(&'static str, i64)> {
    match semester_id {
        "2025-20261" => Some(("2025-09-01", 19)),
        "2025-20262" => Some(("2026-03-02", 18)),
        "2025-20263" => Some(("2026-07-06", 8)),
        "2026-20271" => Some(("2026-09-07", 19)),
        "2026-20272" => Some(("2027-03-01", 18)),
        "2026-20273" => Some(("2027-07-05", 8)),
        _ => None,
    }
}

fn parse_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok()
}

pub fn with_teaching_calendar(mut data: Value, semester: &Value) -> Value {
    let row_dates: Vec<NaiveDate> = rows(&data["rows"])
        .iter()
        .filter_map(|r| r["date"].as_str().and_then(parse_date))
        .collect();
    let mut start = data["start"].as_str().and_then(parse_date);
    let mut weeks = data["weeks"].as_i64().filter(|w| *w > 0);
    if start.is_none() || weeks.is_none() {
        if let Some((cal_start, cal_weeks)) = semester["id"].as_str().and_then(teaching_calendar) {
            start = parse_date(cal_start);
            weeks = Some(cal_weeks);
        } else if let (Some(&min_d), Some(&max_d)) =
            (row_dates.iter().min(), row_dates.iter().max())
        {
            let monday =
                min_d - chrono::Duration::days(min_d.weekday().num_days_from_monday() as i64);
            let span_weeks = ((max_d - monday).num_days() / 7 + 1).clamp(1, 26);
            start = Some(monday);
            weeks = Some(span_weeks);
        }
    }
    if let (Some(start_date), Some(mut week_count)) = (start, weeks) {
        // Extend semester weeks when classes are scheduled past the nominal end
        // (e.g. week 20 makeup/exam sessions), bounded to avoid cross-term noise.
        if let Some(&max_d) = row_dates.iter().max() {
            let days_from_start = (max_d - start_date).num_days();
            if days_from_start >= 0 {
                let needed = days_from_start / 7 + 1;
                if needed > week_count && needed <= 26 {
                    week_count = needed;
                }
            }
        }
        data["start"] = json!(start_date.to_string());
        data["weeks"] = json!(week_count);
    }
    data
}

pub fn timetable(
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
            // Replace the whole rolling window (when recorded) or touched dates, retaining other weeks.
            if schedule["semester"] == semester["id"] && synced(schedule) > synced(&cached) {
                let fresh = rows(&schedule["rows"]);
                let win_start = schedule["window_start"].as_str();
                let win_end = schedule["window_end"].as_str();
                let current = cached["rows"].as_array_mut().unwrap();
                if let (Some(start), Some(end)) = (win_start, win_end) {
                    current.retain(|row| {
                        !row["date"]
                            .as_str()
                            .is_some_and(|date| date >= start && date <= end)
                    });
                } else {
                    let dates: std::collections::HashSet<_> =
                        fresh.iter().filter_map(|r| r["date"].as_str()).collect();
                    current.retain(|row| {
                        !row["date"]
                            .as_str()
                            .is_some_and(|date| dates.contains(date))
                    });
                }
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
pub fn apply_lesson_counts(courses: &mut [Value], lessons: &[Value]) {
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

pub fn enrich(lesson: &mut Value, analysis: &Value, material: &Value) {
    let chapters = rows(&material["platform_chapters"]);
    let summary = &material["platform_summary"];
    let overview = summary["overview"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let key_points = rows(&summary["key_points"])
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let qa_pairs = rows(&summary["qa_pairs"])
        .iter()
        .filter(|pair| {
            pair["question"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
                && pair["answer"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
        })
        .collect::<Vec<_>>();
    let brief: String = if let Some(text) = overview {
        text.chars().take(80).collect()
    } else {
        let chapter_titles = titles(chapters.iter());
        if !chapter_titles.is_empty() {
            chapter_titles
        } else if let Some(first_point) = key_points.first() {
            first_point.chars().take(80).collect()
        } else if let Some(first_qa) = qa_pairs.first().and_then(|p| p["question"].as_str()) {
            first_qa.trim().chars().take(80).collect()
        } else {
            String::new()
        }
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
    lesson["has_platform_summary"] = json!(
        !chapters.is_empty()
            || overview.is_some()
            || !keywords.is_empty()
            || !key_points.is_empty()
            || !qa_pairs.is_empty()
    );
    lesson["has_materials"] = json!(!material.is_null());
    lesson["has_analysis"] = json!(!analysis.is_null());
    if lesson["duration"].is_null() && lesson["duration_seconds"].is_number() {
        lesson["duration"] = lesson["duration_seconds"].clone();
    }
    if lesson["teacher"].is_null() && lesson["teachers"].is_string() {
        lesson["teacher"] = lesson["teachers"].clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_window_replaces_cancelled_classes_and_keeps_other_weeks() {
        let mut store = Store::open(":memory:".as_ref()).unwrap();
        let semester = json!({"id":"2025-20262"});
        store.put("a",Kind::Meta,"semester_schedule",&json!({"semester":"2025-20262","synced_at":"2026-03-01T00:00:00Z","rows":[{"date":"2026-03-02"},{"date":"2026-03-09"},{"date":"2026-07-06"}]})).unwrap();
        let rolling = json!({"semester":"2025-20262","synced_at":"2026-03-04T00:00:00Z","window_start":"2026-03-02","window_end":"2026-03-08","rows":[{"date":"2026-03-05"}]});
        let table = with_teaching_calendar(
            timetable(&store, "a", &semester, &rolling).unwrap(),
            &semester,
        );
        assert_eq!(
            table["rows"],
            json!([{"date":"2026-03-05"},{"date":"2026-03-09"},{"date":"2026-07-06"}])
        );
        assert_eq!(table["complete"], true);
        assert_eq!(table["start"], "2026-03-02");
        assert_eq!(table["weeks"], 19);
    }

    #[test]
    fn unknown_calendar_uses_first_monday_and_unsynced_counts_stay_unknown() {
        let table = with_teaching_calendar(
            json!({"rows":[{"date":"2026-03-08"},{"date":"2026-03-09"}]}),
            &json!({}),
        );
        assert_eq!(table["start"], "2026-03-02");
        assert_eq!(table["weeks"], 2);
        let mut courses = [json!({"id":"a","lesson_count":4}), json!({"id":"b"})];
        apply_lesson_counts(
            &mut courses,
            &[json!({"course_id":"b","has_recording":true})],
        );
        assert!(courses[0].get("lesson_count").is_none());
        assert_eq!(courses[1]["recording_count"], 1);
    }
}
