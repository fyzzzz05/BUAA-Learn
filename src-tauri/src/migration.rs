//! One-way import from the Electron userData directory, before auth restoration.
use buaa_core::store::{Store, StoreError};
use serde_json::json;
use std::{fs, io, path::Path, time::SystemTime};

const MARKER: &str = "electron_migration_v1";
const LEGACY: &str = "BUAA Learn/data/learning.sqlite3";

pub fn import_electron(store: &mut Store, parent: &Path) {
    if let Err(error) = try_import(store, parent) {
        eprintln!("[migration] 旧版学习数据导入未完成: {error}");
    }
}

fn stamp(path: &Path) -> io::Result<Option<(u64, SystemTime)>> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(Some((m.len(), m.modified()?))),
        Ok(_) => Err(io::Error::other("旧数据库路径异常")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn try_import(store: &mut Store, parent: &Path) -> Result<(), StoreError> {
    if !store.get_setting(MARKER)?.is_null() || !store.can_import_legacy()? {
        return Ok(());
    }
    let db = parent.join(LEGACY);
    let Some(before) = stamp(&db)? else {
        return Ok(());
    };

    // SQLite may create -shm or -wal even for a read-only WAL connection.
    // Only open a private copy. Include committed, uncheckpointed frames and
    // reject concurrent changes instead of importing an inconsistent snapshot.
    let wal = db.with_extension("sqlite3-wal");
    let wal_before = stamp(&wal)?;
    let temp = tempfile::tempdir()?;
    let copy = temp.path().join("learning.sqlite3");
    fs::copy(&db, &copy)?;
    if wal_before.is_some() {
        fs::copy(&wal, copy.with_extension("sqlite3-wal"))?;
    }
    if stamp(&db)? != Some(before) || stamp(&wal)? != wal_before {
        return Err(StoreError::UnsafeImport);
    }
    let count = store.import_legacy(&copy)?;
    store.set_setting(MARKER, &json!({"records":count}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use buaa_core::store::RecordKind;

    fn fixture() -> (tempfile::TempDir, Store, Store) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(LEGACY);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut old = Store::open(&path).unwrap();
        old.put("a", RecordKind::Course, "c", &json!({"name":"old"}))
            .unwrap();
        old.put("b", RecordKind::Lesson, "l", &json!({"id":"l"}))
            .unwrap();
        old.set_setting("profile", &json!({"owner":"a"})).unwrap();
        let new = Store::open(&root.path().join("buaa.sqlite3")).unwrap();
        (root, old, new)
    }

    #[test]
    fn imports_live_wal_accounts_and_settings_without_changing_source() {
        let (root, _old, mut new) = fixture();
        let db = root.path().join(LEGACY);
        let source = || {
            // Windows locks byte ranges of live shared-memory files.
            (
                fs::read(&db).unwrap(),
                fs::read(db.with_extension("sqlite3-wal")).unwrap(),
                stamp(&db.with_extension("sqlite3-shm")).unwrap(),
            )
        };
        let before = source();
        import_electron(&mut new, root.path());
        assert_eq!(source(), before);
        assert_eq!(
            new.get("a", RecordKind::Course, "c").unwrap().unwrap()["name"],
            "old"
        );
        assert!(new.get("b", RecordKind::Lesson, "l").unwrap().is_some());
        assert!(new.get("a", RecordKind::Lesson, "l").unwrap().is_none());
        assert_eq!(new.get_setting("profile").unwrap()["owner"], "a");
        assert_eq!(new.get_setting(MARKER).unwrap()["records"], 2);
    }

    #[test]
    fn restart_preserves_changes_and_does_not_create_source_sidecars() {
        let (root, old, mut new) = fixture();
        drop(old);
        import_electron(&mut new, root.path());
        new.put("a", RecordKind::Course, "c", &json!({"name":"edited"}))
            .unwrap();
        drop(new);
        let mut new = Store::open(&root.path().join("buaa.sqlite3")).unwrap();
        import_electron(&mut new, root.path());
        assert_eq!(
            new.get("a", RecordKind::Course, "c").unwrap().unwrap()["name"],
            "edited"
        );
        assert_eq!(new.get_setting(MARKER).unwrap()["records"], 2);
        assert_eq!(
            root.path()
                .join(LEGACY)
                .parent()
                .unwrap()
                .read_dir()
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn skips_any_existing_account_or_completion_marker() {
        let (root, _old, mut new) = fixture();
        new.put("different", RecordKind::Lesson, "l", &json!({}))
            .unwrap();
        import_electron(&mut new, root.path());
        assert!(new
            .get("different", RecordKind::Lesson, "l")
            .unwrap()
            .is_some());
        assert!(new.get_setting(MARKER).unwrap().is_null());
        assert!(new.get_setting("profile").unwrap().is_null());
        let mut marked = Store::open(&root.path().join("marked.sqlite3")).unwrap();
        marked.set_setting(MARKER, &json!({"records":0})).unwrap();
        import_electron(&mut marked, root.path());
        assert!(marked.get_setting("profile").unwrap().is_null());
    }

    #[test]
    fn missing_or_broken_database_does_not_block_startup_or_mark_success() {
        let root = tempfile::tempdir().unwrap();
        let mut new = Store::open(&root.path().join("buaa.sqlite3")).unwrap();
        import_electron(&mut new, root.path());
        assert!(new.can_import_legacy().unwrap());
        let path = root.path().join(LEGACY);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"broken").unwrap();
        import_electron(&mut new, root.path());
        assert!(new.can_import_legacy().unwrap());
        assert_eq!(fs::read(path).unwrap(), b"broken");
    }
}
