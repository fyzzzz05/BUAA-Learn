use super::*;
impl Store {
    /// Cheap preflight before preparing a potentially large snapshot. The
    /// import transaction still checks both tables again before writing.
    pub fn can_import_legacy(&self) -> Result<bool, StoreError> {
        Ok(self.db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM records) AND NOT EXISTS(SELECT 1 FROM settings)",
            [],
            |row| row.get(0),
        )?)
    }

    /// Copy an old database into an empty native database. The source is opened
    /// read-only; malformed rows or conflicts roll back the entire destination.
    /// The caller is responsible for backing up the old database before calling.
    pub fn import_legacy(&mut self, source: &Path) -> Result<usize, StoreError> {
        let destination = self.db.path().ok_or(StoreError::InvalidPath)?;
        let source_path = source.canonicalize().map_err(|_| StoreError::InvalidPath)?;
        let destination_path = Path::new(destination)
            .canonicalize()
            .map_err(|_| StoreError::InvalidPath)?;
        if source_path == destination_path {
            return Err(StoreError::UnsafeImport);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let left = source_path
                .metadata()
                .map_err(|_| StoreError::InvalidPath)?;
            let right = destination_path
                .metadata()
                .map_err(|_| StoreError::InvalidPath)?;
            if left.dev() == right.dev() && left.ino() == right.ino() {
                return Err(StoreError::UnsafeImport);
            }
        }
        let mut old = Connection::open_with_flags(source_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let snapshot = old.transaction()?;
        let target = self.db.transaction()?;
        let occupied: i64 = target.query_row(
            "SELECT (SELECT count(*) FROM records) + (SELECT count(*) FROM settings)",
            [],
            |row| row.get(0),
        )?;
        if occupied != 0 {
            return Err(StoreError::UnsafeImport);
        }
        let mut count = 0;
        {
            let mut rows = snapshot.prepare("SELECT owner,kind,id,body,updated FROM records")?;
            let iter = rows.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?;
            for row in iter {
                let (owner, kind, id, body, updated) = row?;
                let _: Value = serde_json::from_str(&body)?;
                target.execute(
                    "INSERT INTO records(owner,kind,id,body,updated) VALUES (?1,?2,?3,?4,?5)",
                    params![owner, kind, id, body, updated],
                )?;
                count += 1;
            }
        }
        {
            let mut rows = snapshot.prepare("SELECT key,value FROM settings")?;
            let iter = rows.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in iter {
                let (key, value) = row?;
                let _: Value = serde_json::from_str(&value)?;
                target.execute(
                    "INSERT INTO settings(key,value) VALUES (?1,?2)",
                    params![key, value],
                )?;
            }
        }
        snapshot.commit()?;
        target.commit()?;
        Ok(count)
    }

    /// Merge a read-only snapshot without overwriting any existing record or setting.
    /// A conflicting value rolls back the whole import. The caller must first make
    /// independent backups of both databases and handle exported files separately.
    pub fn merge_legacy(&mut self, source: &Path) -> Result<MergeReport, StoreError> {
        let destination = self.db.path().ok_or(StoreError::InvalidPath)?;
        let source = source.canonicalize().map_err(|_| StoreError::InvalidPath)?;
        let destination = Path::new(destination)
            .canonicalize()
            .map_err(|_| StoreError::InvalidPath)?;
        if source == destination {
            return Err(StoreError::UnsafeImport);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let a = source.metadata().map_err(|_| StoreError::InvalidPath)?;
            let b = destination
                .metadata()
                .map_err(|_| StoreError::InvalidPath)?;
            if a.dev() == b.dev() && a.ino() == b.ino() {
                return Err(StoreError::UnsafeImport);
            }
        }
        let mut old = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let snapshot = old.transaction()?;
        let target = self.db.transaction()?;
        let mut result = MergeReport::default();
        {
            let mut stmt = snapshot.prepare("SELECT owner,kind,id,body,updated FROM records")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            for row in rows {
                let (owner, kind, id, body, updated) = row?;
                let parsed: Value = serde_json::from_str(&body)?;
                let current: Option<String> = target
                    .query_row(
                        "SELECT body FROM records WHERE owner=?1 AND kind=?2 AND id=?3",
                        params![owner, kind, id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(existing) = current {
                    if serde_json::from_str::<Value>(&existing)? != parsed {
                        return Err(StoreError::MergeConflict);
                    }
                    result.records_unchanged += 1;
                } else {
                    target.execute(
                        "INSERT INTO records(owner,kind,id,body,updated) VALUES (?1,?2,?3,?4,?5)",
                        params![owner, kind, id, body, updated],
                    )?;
                    result.records_inserted += 1;
                }
            }
        }
        {
            let mut stmt = snapshot.prepare("SELECT key,value FROM settings")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (key, value) = row?;
                let parsed: Value = serde_json::from_str(&value)?;
                let current: Option<String> = target
                    .query_row(
                        "SELECT value FROM settings WHERE key=?1",
                        params![key],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(existing) = current {
                    if serde_json::from_str::<Value>(&existing)? != parsed {
                        return Err(StoreError::MergeConflict);
                    }
                    result.settings_unchanged += 1;
                } else {
                    target.execute(
                        "INSERT INTO settings(key,value) VALUES (?1,?2)",
                        params![key, value],
                    )?;
                    result.settings_inserted += 1;
                }
            }
        }
        snapshot.commit()?;
        target.commit()?;
        Ok(result)
    }

    /// The old Python application used SHA-256(account)[:24] as its owner.
    /// Compare only that account against the native owner without writing either database.
    pub fn preview_legacy_account(
        &self,
        source: &Path,
        account: &str,
    ) -> Result<LegacyAccountPreview, StoreError> {
        if account.trim().is_empty() {
            return Err(StoreError::InvalidIdentifier);
        }
        let destination = self.db.path().ok_or(StoreError::InvalidPath)?;
        let source = source.canonicalize().map_err(|_| StoreError::InvalidPath)?;
        let destination = Path::new(destination)
            .canonicalize()
            .map_err(|_| StoreError::InvalidPath)?;
        if source == destination {
            return Err(StoreError::UnsafeImport);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let a = source.metadata().map_err(|_| StoreError::InvalidPath)?;
            let b = destination
                .metadata()
                .map_err(|_| StoreError::InvalidPath)?;
            if a.dev() == b.dev() && a.ino() == b.ino() {
                return Err(StoreError::UnsafeImport);
            }
        }
        let digest = Sha256::digest(account.as_bytes());
        let old_owner: String = digest[..12].iter().map(|b| format!("{b:02x}")).collect();
        let old = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut result = LegacyAccountPreview {
            other_account_records: old.query_row(
                "SELECT count(*) FROM records WHERE owner != ?1",
                params![old_owner],
                |row| row.get(0),
            )?,
            ..Default::default()
        };
        let mut stmt = old.prepare("SELECT kind,id,body FROM records WHERE owner=?1")?;
        let rows = stmt.query_map(params![old_owner], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (kind, id, body) = row?;
            let parsed: Value = serde_json::from_str(&body)?;
            result.matching_records += 1;
            let current: Option<String> = self
                .db
                .query_row(
                    "SELECT body FROM records WHERE owner=?1 AND kind=?2 AND id=?3",
                    params![account, kind, id],
                    |r| r.get(0),
                )
                .optional()?;
            match current {
                None => result.new_records += 1,
                Some(existing) if serde_json::from_str::<Value>(&existing)? == parsed => {
                    result.identical_records += 1
                }
                Some(_) => {
                    result.conflicting_records += 1;
                    *result.conflicts_by_kind.entry(kind).or_default() += 1;
                }
            }
        }
        Ok(result)
    }
}
