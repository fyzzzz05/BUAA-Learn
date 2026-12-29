use super::*;
impl Store {
    /// Save a complete material snapshot and its lesson status together. Empty,
    /// mismatched or tampered snapshots never replace a previously valid one.
    pub fn save_materials(
        &mut self,
        owner: &str,
        course: &str,
        lesson: &str,
        material: &Value,
    ) -> Result<(), StoreError> {
        if [owner, course, lesson].iter().any(|v| v.trim().is_empty()) {
            return Err(StoreError::InvalidIdentifier);
        }
        if material.get("lesson_id").and_then(Value::as_str) != Some(lesson)
            || material.get("course_id").and_then(Value::as_str) != Some(course)
        {
            return Err(StoreError::InvalidAnalysis);
        }
        let segments: Vec<crate::materials::Segment> = serde_json::from_value(
            material
                .get("segments")
                .cloned()
                .ok_or(StoreError::InvalidAnalysis)?,
        )?;
        let slides: Vec<crate::materials::Slide> = serde_json::from_value(
            material
                .get("slides")
                .cloned()
                .ok_or(StoreError::InvalidAnalysis)?,
        )?;
        let mut ids = HashSet::new();
        for (i, row) in segments.iter().enumerate() {
            if row.id != format!("s{i}")
                || row.text.trim().is_empty()
                || !row.start.is_finite()
                || !row.end.is_finite()
                || row.start < 0.0
                || row.end < row.start
                || !ids.insert(&row.id)
            {
                return Err(StoreError::InvalidAnalysis);
            }
        }
        for row in &slides {
            if row.id.is_empty()
                || !row.start.is_finite()
                || row.start < 0.0
                || crate::materials::clean_school_url(&row.url).as_deref() != Some(row.url.as_str())
                || !ids.insert(&row.id)
            {
                return Err(StoreError::InvalidAnalysis);
            }
        }
        let duration = material
            .get("duration")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or(StoreError::InvalidAnalysis)?;
        let fetched = material
            .get("fetched_at")
            .and_then(Value::as_str)
            .ok_or(StoreError::InvalidAnalysis)?;
        chrono::DateTime::parse_from_rfc3339(fetched).map_err(|_| StoreError::InvalidAnalysis)?;
        let fingerprint =
            serde_json::to_vec(&serde_json::json!({"segments":segments,"slides":slides}))?;
        let digest = format!("{:x}", Sha256::digest(fingerprint));
        if material.get("digest").and_then(Value::as_str) != Some(digest.as_str()) {
            return Err(StoreError::MaterialsChanged);
        }
        let coverage = crate::materials::coverage(&segments, duration)
            .map_err(|_| StoreError::InvalidAnalysis)?;
        let mut stored = serde_json::json!({"lesson_id":lesson,"course_id":course,"segments":segments,"slides":slides,"duration":duration,"coverage":coverage,"digest":digest,"fetched_at":fetched});
        // Only normalized fields cross the durable boundary, never arbitrary host metadata.
        if let Some(value) = material.get("platform_chapters").filter(|v| !v.is_null()) {
            if !value
                .as_array()
                .is_some_and(|rows| rows.iter().all(Value::is_object))
            {
                return Err(StoreError::InvalidAnalysis);
            }
            let chapters: Vec<crate::materials::PlatformChapter> =
                serde_json::from_value(value.clone())?;
            if chapters.iter().any(|chapter| {
                !chapter.start.is_finite()
                    || !chapter.end.is_finite()
                    || chapter.start < 0.0
                    || chapter.start >= chapter.end
                    || chapter.title.trim().is_empty()
                    || chapter.summary.trim().is_empty()
            }) {
                return Err(StoreError::InvalidAnalysis);
            }
            stored["platform_chapters"] = serde_json::to_value(chapters)?;
        }
        if let Some(value) = material.get("platform_summary").filter(|v| !v.is_null()) {
            if !value.is_object()
                || value["qa_pairs"]
                    .as_array()
                    .is_some_and(|pairs| pairs.iter().any(|p| !p.is_object()))
            {
                return Err(StoreError::InvalidAnalysis);
            }
            let summary: crate::materials::PlatformSummary = serde_json::from_value(value.clone())?;
            if summary == crate::materials::PlatformSummary::default()
                || summary
                    .overview
                    .iter()
                    .chain(&summary.keywords)
                    .chain(&summary.key_points)
                    .any(|text| text.trim().is_empty())
                || summary
                    .qa_pairs
                    .iter()
                    .any(|pair| pair.question.trim().is_empty() || pair.answer.trim().is_empty())
            {
                return Err(StoreError::InvalidAnalysis);
            }
            stored["platform_summary"] = serde_json::to_value(summary)?;
        }
        if let Some(rows) = material.get("videos") {
            let mut videos = Vec::new();
            for row in rows.as_array().ok_or(StoreError::InvalidAnalysis)? {
                let url = row
                    .get("url")
                    .and_then(Value::as_str)
                    .ok_or(StoreError::InvalidAnalysis)?;
                if crate::materials::clean_school_url(url).as_deref() != Some(url) {
                    return Err(StoreError::InvalidAnalysis);
                }
                let kind = row
                    .get("type")
                    .and_then(Value::as_str)
                    .filter(|v| ["PPT", "教师"].contains(v))
                    .ok_or(StoreError::InvalidAnalysis)?;
                let duration = row
                    .get("duration")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or(StoreError::InvalidAnalysis)?;
                videos.push(serde_json::json!({"url":url,"type":kind,"duration":duration}));
            }
            stored["videos"] = serde_json::json!(videos);
        }
        let has_chapters = stored
            .get("platform_chapters")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty());
        let has_summary = stored
            .get("platform_summary")
            .and_then(Value::as_object)
            .is_some_and(|obj| !obj.is_empty());
        let has_videos = stored
            .get("videos")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty());
        if segments.is_empty() && slides.is_empty() && !has_videos && !has_chapters && !has_summary
        {
            return Err(StoreError::InvalidAnalysis);
        }
        if let Some(rows) = material.get("limitations") {
            if !rows
                .as_array()
                .ok_or(StoreError::InvalidAnalysis)?
                .iter()
                .all(Value::is_string)
            {
                return Err(StoreError::InvalidAnalysis);
            }
            stored["limitations"] = rows.clone();
        }
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let raw: Option<String> = tx
            .query_row(
                "SELECT body FROM records WHERE owner=?1 AND kind='lesson' AND id=?2",
                params![owner, lesson],
                |r| r.get(0),
            )
            .optional()?;
        let mut row: Value = serde_json::from_str(&raw.ok_or(StoreError::InvalidAnalysis)?)?;
        let parent_exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM records WHERE owner=?1 AND kind='course' AND id=?2)",
            params![owner, course],
            |r| r.get(0),
        )?;
        if !parent_exists
            || row.get("course_id").and_then(Value::as_str) != Some(course)
            || row.get("has_recording").and_then(Value::as_bool) != Some(true)
            || row.get("recording_course_id").and_then(Value::as_str)
                != material.get("recording_course_id").and_then(Value::as_str)
            || row
                .get("recording_course_id")
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .is_none()
        {
            return Err(StoreError::InvalidAnalysis);
        }
        stored["recording_course_id"] = material["recording_course_id"].clone();
        row["materials_at"] = Value::String(fetched.into());
        row["materials_digest"] = Value::String(digest);
        row["segment_count"] = serde_json::json!(segments.len());
        row["slide_count"] = serde_json::json!(slides.len());
        for (kind, body) in [("materials", stored), ("lesson", row)] {
            tx.execute("INSERT INTO records(owner,kind,id,body,updated) VALUES(?1,?2,?3,?4,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(owner,kind,id) DO UPDATE SET body=excluded.body,updated=excluded.updated",params![owner,kind,lesson,serde_json::to_string(&body)?])?;
        }
        tx.commit()?;
        Ok(())
    }
}
