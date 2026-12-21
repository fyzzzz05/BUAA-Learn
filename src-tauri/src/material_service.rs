//! One path for opening a lesson, refreshing it, or fetching it during a batch.
//! Only successfully persisted changes can trigger follow-up analysis.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub enum FetchReason {
    Open,
    Refresh,
    Automation,
}
pub(crate) struct MaterialEvent {
    pub owner: String,
    pub lesson: String,
    pub reason: FetchReason,
}
#[derive(Clone)]
pub(super) struct MaterialService {
    pub db: Db,
    pub events: Option<tokio::sync::mpsc::UnboundedSender<MaterialEvent>>,
}

impl MaterialService {
    pub(super) fn fetch(
        &self,
        o: &str,
        s: &mut Session,
        id: String,
        reason: FetchReason,
    ) -> Result<(), Error> {
        let invalid = |_| Error::InvalidResponse;
        let opening_lesson = reason == FetchReason::Open;
        if opening_lesson
            && self
                .db
                .lock()
                .unwrap()
                .get(o, Kind::Material, &id)
                .map_err(invalid)?
                .is_some()
        {
            return Ok(());
        }
        let l = self
            .db
            .lock()
            .unwrap()
            .get(o, Kind::Lesson, &id)
            .map_err(invalid)?
            .ok_or(Error::InvalidResponse)?;
        let rid = field(&l, "recording_course_id");
        let course = field(&l, "course_id");
        if l["has_recording"] != true || rid.is_empty() {
            return Err(Error::MissingMaterials);
        }
        let mut m = json!(s.materials_with_duration(
            rid,
            &id,
            l["duration_seconds"].as_f64().unwrap_or_default()
        )?);
        m["course_id"] = json!(course);
        m["recording_course_id"] = json!(rid);
        self.db
            .lock()
            .unwrap()
            .save_materials(o, course, &id, &m)
            .map_err(invalid)?;
        // Selecting a lesson must never opt the student into model calls.
        if opening_lesson {
            return Ok(());
        }
        // Batch workers use this same path. Never wait for a model or runtime here.
        if let Some(sender) = &self.events {
            let _ = sender.send(MaterialEvent {
                owner: o.to_owned(),
                lesson: id,
                reason,
            });
        }
        Ok(())
    }
}
