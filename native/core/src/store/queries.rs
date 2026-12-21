//! Bounded projections for frequent UI reads. Never deserialize all chat or job history to poll.
use super::*;

impl Store {
    pub fn recent_jobs(&self, owner: &str) -> Result<Vec<Value>, StoreError> {
        let mut stmt = self.db.prepare(
            "WITH jobs AS (SELECT id, updated, body,
             COALESCE(json_extract(body,'$.status') IN ('queued','running'),0) AS active
             FROM records WHERE owner=?1 AND kind='job')
             SELECT body FROM jobs ORDER BY active DESC,updated DESC,id
             LIMIT (SELECT count(*)+30 FROM jobs WHERE active=1)",
        )?;
        let rows = stmt.query_map([owner], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    pub fn chat_diagnostics(&self, owner: &str) -> Result<Vec<Value>, StoreError> {
        let mut stmt = self.db.prepare(
            "SELECT json_object('id',id,'status','completed','model',json_extract(body,'$.model'),
            'question',json_extract(body,'$.question'),'requests',json_extract(body,'$.progress.model_requests'))
            FROM records WHERE owner=?1 AND kind='chat' ORDER BY updated DESC,id LIMIT 50")?;
        let rows = stmt.query_map([owner], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
    }

    pub fn exported_files(&self, owner: &str) -> Result<Vec<(String, String, Value)>, StoreError> {
        let mut stmt = self.db.prepare(
            "SELECT kind,id,body FROM records WHERE owner=?1 AND (kind='slides_pdf' OR
            (kind='meta' AND (id GLOB 'pack_artifact:*' OR id GLOB 'lesson_file:*'))) ORDER BY updated DESC,id")?;
        let rows = stmt.query_map([owner], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
        })?;
        rows.map(|r| {
            let (kind, id, raw) = r?;
            Ok((kind, id, serde_json::from_str(&raw)?))
        })
        .collect()
    }
}
