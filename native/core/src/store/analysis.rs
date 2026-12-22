use super::*;
impl Store {
    /// Atomically save a validated analysis, reconcile its tasks, and mark the lesson analyzed.
    pub fn save_analysis(
        &mut self,
        owner: &str,
        analysis: &Value,
    ) -> Result<Vec<Value>, StoreError> {
        self.save_analysis_checked(owner, analysis, None)
    }

    /// Project notices without copying every lesson transcript across the ABI.
    pub fn list_notice_groups(&self, owner: &str) -> Result<Vec<Value>, StoreError> {
        let mut statement = self.db.prepare("SELECT body FROM records WHERE owner=?1 AND kind='analysis' AND json_type(body,'$.notices')='array' AND json_array_length(body,'$.notices')>0 ORDER BY updated DESC, id")?;
        let bodies = statement.query_map([owner], |row| row.get::<_, String>(0))?;
        let mut result = Vec::new();
        for body in bodies {
            let analysis: Value = serde_json::from_str(&body?)?;
            let canonical = serde_json::to_string(&analysis)?;
            let version: String = Sha256::digest(canonical.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            result.push(serde_json::json!({
                "course_id":analysis["course_id"], "course_name":analysis["course_name"],
                "lesson_id":analysis["lesson_id"], "lesson_title":analysis["lesson_title"],
                "notices":analysis["notices"], "source_version":version
            }));
        }
        Ok(result)
    }

    /// Update only completion inside a transaction; never overwrite a newer
    /// analysis' task fields with a host's stale read/modify/write snapshot.
    pub fn set_task_done(
        &mut self,
        owner: &str,
        id: &str,
        done: bool,
    ) -> Result<Value, StoreError> {
        if owner.trim().is_empty() || id.trim().is_empty() {
            return Err(StoreError::InvalidIdentifier);
        }
        let tx = self.db.transaction()?;
        let body: Option<String> = tx
            .query_row(
                "SELECT body FROM records WHERE owner=?1 AND kind='task' AND id=?2",
                params![owner, id],
                |row| row.get(0),
            )
            .optional()?;
        let mut task: Value = serde_json::from_str(&body.ok_or(StoreError::InvalidTask)?)?;
        if task.get("superseded").and_then(Value::as_bool) == Some(true) {
            return Err(StoreError::InvalidTask);
        }
        task.as_object_mut()
            .ok_or(StoreError::InvalidTask)?
            .insert("done".into(), Value::Bool(done));
        tx.execute("UPDATE records SET body=?3,updated=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE owner=?1 AND kind='task' AND id=?2", params![owner,id,serde_json::to_string(&task)?])?;
        tx.commit()?;
        Ok(task)
    }

    pub fn save_analysis_checked(
        &mut self,
        owner: &str,
        analysis: &Value,
        expected_digest: Option<&str>,
    ) -> Result<Vec<Value>, StoreError> {
        if owner.trim().is_empty() {
            return Err(StoreError::InvalidIdentifier);
        }
        let required = |key: &str| {
            analysis
                .get(key)
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
                .ok_or(StoreError::InvalidAnalysis)
        };
        let lesson_id = required("lesson_id")?;
        let course_id = required("course_id")?;
        let course_name = required("course_name")?;
        let lesson_title = required("lesson_title")?;
        let analyzed_at = required("created_at")?;
        let assignments = analysis
            .get("assignments")
            .and_then(Value::as_array)
            .ok_or(StoreError::InvalidAnalysis)?;
        if analysis.get("sections").and_then(Value::as_array).is_none()
            || analysis
                .get("evidence")
                .and_then(Value::as_object)
                .is_none()
        {
            return Err(StoreError::InvalidAnalysis);
        }
        let tx = self.db.transaction()?;
        if let Some(expected) = expected_digest {
            if expected.is_empty()
                || analysis.get("digest").and_then(Value::as_str) != Some(expected)
            {
                return Err(StoreError::MaterialsChanged);
            }
            let material: Option<String> = tx
                .query_row(
                    "SELECT body FROM records WHERE owner=?1 AND kind='materials' AND id=?2",
                    params![owner, lesson_id],
                    |row| row.get(0),
                )
                .optional()?;
            let current = material
                .as_deref()
                .map(serde_json::from_str::<Value>)
                .transpose()?;
            if current
                .as_ref()
                .and_then(|value| value.get("digest"))
                .and_then(Value::as_str)
                != Some(expected)
            {
                return Err(StoreError::MaterialsChanged);
            }
        }
        let lesson: Option<String> = tx
            .query_row(
                "SELECT body FROM records WHERE owner=?1 AND kind='lesson' AND id=?2",
                params![owner, lesson_id],
                |row| row.get(0),
            )
            .optional()?;
        let course_exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM records WHERE owner=?1 AND kind='course' AND id=?2)",
            params![owner, course_id],
            |row| row.get(0),
        )?;
        let mut lesson: Value = serde_json::from_str(&lesson.ok_or(StoreError::InvalidAnalysis)?)?;
        if !course_exists || lesson.get("course_id").and_then(Value::as_str) != Some(course_id) {
            return Err(StoreError::InvalidAnalysis);
        }
        // Clues explicitly promoted by the student are independent of model drafts.
        let mut previous = HashMap::new();
        {
            let mut statement =
                tx.prepare("SELECT id,body FROM records WHERE owner=?1 AND kind='task'")?;
            let rows = statement.query_map([owner], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, body) = row?;
                let task: Value = serde_json::from_str(&body)?;
                if task["source_clue_id"].is_null() {
                    previous.insert(id, task);
                }
            }
        }
        // One immutable original-text snapshot per analysis, shared by all its
        // tasks. Superseded tasks keep their original snapshot after reanalysis.
        fn snapshot(
            tx: &rusqlite::Transaction<'_>,
            owner: &str,
            analysis: &Value,
        ) -> Result<String, StoreError> {
            let encoded = serde_json::to_string(analysis)?;
            let hash: String = Sha256::digest(encoded.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let id = format!("task-source:{hash}");
            let body = serde_json::json!({"lesson_id":analysis["lesson_id"],"created_at":analysis["created_at"],"evidence":analysis["evidence"]});
            write(tx, owner, "meta", &id, &body)?;
            Ok(id)
        }
        let new_source = if assignments.is_empty() {
            None
        } else {
            Some(snapshot(&tx, owner, analysis)?)
        };
        let old_analysis: Option<String> = tx
            .query_row(
                "SELECT body FROM records WHERE owner=?1 AND kind='analysis' AND id=?2",
                params![owner, lesson_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(old) = old_analysis {
            let old: Value = serde_json::from_str(&old)?;
            if old.get("evidence").is_some_and(Value::is_object) {
                let mut old_source: Option<String> = None;
                for task in previous.values_mut() {
                    if task.get("lesson_id").and_then(Value::as_str) == Some(lesson_id)
                        && task.get("superseded").and_then(Value::as_bool) != Some(true)
                        && task.get("source_snapshot").is_none()
                        && old
                            .get("assignments")
                            .and_then(Value::as_array)
                            .is_some_and(|rows| {
                                rows.iter().any(|row| {
                                    row.get("text") == task.get("text")
                                        && row.get("evidence_ids") == task.get("evidence_ids")
                                })
                            })
                    {
                        let source = match &old_source {
                            Some(id) => id.clone(),
                            None => {
                                let id = snapshot(&tx, owner, &old)?;
                                old_source = Some(id.clone());
                                id
                            }
                        };
                        task.as_object_mut()
                            .ok_or(StoreError::InvalidTask)?
                            .insert("source_snapshot".into(), Value::String(source));
                    }
                }
            }
        }
        let mut active = HashSet::new();
        let mut tasks = Vec::new();
        for assignment in assignments {
            let mut task = assignment
                .as_object()
                .cloned()
                .ok_or(StoreError::InvalidAnalysis)?;
            let text = task
                .get("text")
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
                .ok_or(StoreError::InvalidAnalysis)?;
            let refs = task
                .get("evidence_ids")
                .and_then(Value::as_array)
                .filter(|v| !v.is_empty())
                .ok_or(StoreError::InvalidAnalysis)?;
            let evidence = analysis["evidence"]
                .as_object()
                .ok_or(StoreError::InvalidAnalysis)?;
            if refs
                .iter()
                .any(|id| id.as_str().is_none_or(|id| !evidence.contains_key(id)))
            {
                return Err(StoreError::InvalidAnalysis);
            }
            // Preserve an existing identity only when both lesson and text
            // match. Frame new identities so ("ab","c") != ("a","bc").
            let digest = Sha256::digest(serde_json::to_vec(&(lesson_id, text))?);
            let generated: String = digest[..12]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            let id = previous
                .iter()
                .filter(|(_, old)| {
                    old.get("lesson_id").and_then(Value::as_str) == Some(lesson_id)
                        && old.get("text").and_then(Value::as_str) == Some(text)
                })
                .min_by_key(|(id, old)| {
                    (
                        old.get("superseded").and_then(Value::as_bool) == Some(true),
                        *id,
                    )
                })
                .map(|(id, _)| id.clone())
                .unwrap_or(generated);
            if !active.insert(id.clone()) {
                continue;
            }
            let done = previous
                .get(&id)
                .and_then(|old| old.get("done"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            task.insert("id".into(), Value::String(id));
            task.insert("lesson_id".into(), Value::String(lesson_id.into()));
            task.insert("course_id".into(), Value::String(course_id.into()));
            task.insert("course_name".into(), Value::String(course_name.into()));
            task.insert("lesson_title".into(), Value::String(lesson_title.into()));
            task.insert("done".into(), Value::Bool(done));
            task.insert("superseded".into(), Value::Bool(false));
            task.insert(
                "source_snapshot".into(),
                Value::String(new_source.clone().ok_or(StoreError::InvalidAnalysis)?),
            );
            tasks.push(Value::Object(task));
        }
        fn write(
            tx: &rusqlite::Transaction<'_>,
            owner: &str,
            kind: &str,
            id: &str,
            body: &Value,
        ) -> Result<(), StoreError> {
            tx.execute("INSERT INTO records(owner,kind,id,body,updated) VALUES (?1,?2,?3,?4,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(owner,kind,id) DO UPDATE SET body=excluded.body,updated=excluded.updated",params![owner,kind,id,serde_json::to_string(body)?])?;
            Ok(())
        }
        for (id, mut old) in previous {
            if old.get("lesson_id").and_then(Value::as_str) == Some(lesson_id)
                && !active.contains(&id)
            {
                old.as_object_mut()
                    .ok_or(StoreError::InvalidAnalysis)?
                    .insert("superseded".into(), Value::Bool(true));
                write(&tx, owner, "task", &id, &old)?;
            }
        }
        for task in &tasks {
            write(
                &tx,
                owner,
                "task",
                task["id"].as_str().ok_or(StoreError::InvalidAnalysis)?,
                task,
            )?;
        }
        lesson
            .as_object_mut()
            .ok_or(StoreError::InvalidAnalysis)?
            .insert("analysis_at".into(), Value::String(analyzed_at.into()));
        write(&tx, owner, "analysis", lesson_id, analysis)?;
        write(&tx, owner, "lesson", lesson_id, &lesson)?;
        tx.commit()?;
        Ok(tasks)
    }
}
