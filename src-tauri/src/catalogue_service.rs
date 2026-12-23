use super::*;
pub(crate) use buaa_core::catalogue::teaching_calendar;
pub(super) use buaa_core::catalogue::{
    apply_lesson_counts, enrich, timetable, with_teaching_calendar,
};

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
