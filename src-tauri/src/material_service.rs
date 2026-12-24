//! One path for opening a lesson, refreshing it, or fetching it during a batch.
//! Only successfully persisted changes can trigger follow-up analysis.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub enum FetchReason {
    Open,
    Refresh,
    Batch,
    Automation,
}
pub(crate) struct MaterialEvent {
    pub owner: String,
    pub lesson: String,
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
    ) -> Result<(), SyncError> {
        let opening_lesson = reason == FetchReason::Open;
        if opening_lesson
            && self
                .db
                .lock()
                .unwrap()
                .get(o, Kind::Material, &id)
                .map_err(|_| SyncError::LocalStorage("读取缓存材料"))?
                .is_some()
        {
            return Ok(());
        }
        let mut l = self
            .db
            .lock()
            .unwrap()
            .get(o, Kind::Lesson, &id)
            .map_err(|_| SyncError::LocalStorage("读取课次记录"))?
            .ok_or(SyncError::LocalStorage("未找到本地课次记录"))?;
        let course = field(&l, "course_id").to_owned();
        if l["has_recording"] != true {
            return Err(Error::MissingMaterials.into());
        }
        let mut rid = field(&l, "recording_course_id").trim().to_owned();
        if rid.is_empty() || rid == "0" {
            let fallback = if course.is_empty() {
                String::new()
            } else {
                self.db
                    .lock()
                    .unwrap()
                    .get(o, Kind::Course, &course)
                    .map_err(|_| SyncError::LocalStorage("读取课程记录"))?
                    .map(|c| field(&c, "recording_id").trim().to_owned())
                    .filter(|v| !v.is_empty() && v != "0")
                    .unwrap_or_default()
            };
            if fallback.is_empty() {
                return Err(Error::MissingMaterials.into());
            }
            rid = fallback;
            l["recording_course_id"] = json!(rid);
            self.db
                .lock()
                .unwrap()
                .put(o, Kind::Lesson, &id, &l)
                .map_err(|_| SyncError::LocalStorage("更新课次记录"))?;
        }
        let mut m = json!(s.materials_with_duration(
            &rid,
            &id,
            l["duration_seconds"].as_f64().unwrap_or_default()
        )?);
        m["course_id"] = json!(course);
        m["recording_course_id"] = json!(rid);
        self.db
            .lock()
            .unwrap()
            .save_materials(o, &course, &id, &m)
            .map_err(|err| match err {
                buaa_core::store::StoreError::InvalidAnalysis
                | buaa_core::store::StoreError::MaterialsChanged => {
                    SyncError::LocalStorage("校验课堂材料快照")
                }
                _ => SyncError::LocalStorage("写入课堂材料"),
            })?;
        // Selecting a lesson must never opt the student into model calls.
        if opening_lesson {
            return Ok(());
        }
        // Batch workers use this same path. Never wait for a model or runtime here.
        if let Some(sender) = &self.events {
            let _ = sender.send(MaterialEvent {
                owner: o.to_owned(),
                lesson: id,
            });
        }
        Ok(())
    }
}
