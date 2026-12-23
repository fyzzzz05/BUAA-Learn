//! Resolve desktop data paths without creating files or directories.
use crate::store::{Store, StoreError};
use std::path::{Path, PathBuf};

pub const APP_IDENTIFIER: &str = "io.github.fyzzzz05.buaa-learn";
pub const DATA_DIR_ENV: &str = "BUAA_LEARN_DATA_DIR";
pub const BRIDGE_FILENAME: &str = "runtime-bridge.json";
pub const DB_FILENAME: &str = "buaa.sqlite3";
pub const SEARCH_INDEX_FILENAME: &str = "search-index.sqlite3";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DataPaths {
    pub data_dir: PathBuf,
    pub bridge_file: PathBuf,
    pub db_path: PathBuf,
    pub search_index: PathBuf,
    pub exports_dir: PathBuf,
    pub slide_cache_dir: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("无法确定本地数据目录，请设置 BUAA_LEARN_DATA_DIR")]
    MissingDataDir,
}

pub fn data_paths_from_dir(data_dir: PathBuf) -> DataPaths {
    DataPaths {
        bridge_file: data_dir.join(BRIDGE_FILENAME),
        db_path: data_dir.join(DB_FILENAME),
        search_index: data_dir.join(SEARCH_INDEX_FILENAME),
        exports_dir: data_dir.join("exports"),
        slide_cache_dir: data_dir.join("slide-cache"),
        data_dir,
    }
}

pub fn resolve_data_paths(override_dir: Option<&Path>) -> Result<DataPaths, WorkspaceError> {
    resolve_with(override_dir, |key| std::env::var_os(key).map(PathBuf::from))
}

fn resolve_with(
    override_dir: Option<&Path>,
    lookup: impl Fn(&str) -> Option<PathBuf>,
) -> Result<DataPaths, WorkspaceError> {
    let nonblank = |path: &PathBuf| !path.as_os_str().to_string_lossy().trim().is_empty();
    let env = |key: &str| lookup(key).filter(nonblank);
    let data_dir = override_dir
        .map(Path::to_owned)
        .filter(nonblank)
        .or_else(|| env(DATA_DIR_ENV))
        .or_else(|| {
            let base = if cfg!(target_os = "macos") {
                env("HOME").map(|home| home.join("Library/Application Support"))
            } else if cfg!(windows) {
                env("APPDATA")
            } else {
                env("XDG_DATA_HOME").or_else(|| env("HOME").map(|home| home.join(".local/share")))
            };
            base.map(|dir| dir.join(APP_IDENTIFIER))
        })
        .ok_or(WorkspaceError::MissingDataDir)?;
    Ok(data_paths_from_dir(data_dir))
}

pub fn open_readonly_store(paths: &DataPaths) -> Result<Store, StoreError> {
    Store::open_readonly(&paths.db_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_and_environment_paths_are_app_directories() {
        let lookup = |key: &str| (key == "BUAA_LEARN_DATA_DIR").then(|| PathBuf::from("env"));
        let paths = resolve_with(Some(Path::new("explicit")), lookup).unwrap();
        let root = Path::new("explicit");
        assert_eq!(paths.data_dir, root);
        assert_eq!(paths.bridge_file, root.join("runtime-bridge.json"));
        assert_eq!(paths.db_path, root.join("buaa.sqlite3"));
        assert_eq!(paths.search_index, root.join("search-index.sqlite3"));
        assert_eq!(paths.exports_dir, root.join("exports"));
        assert_eq!(paths.slide_cache_dir, root.join("slide-cache"));
        assert_eq!(
            resolve_with(Some(Path::new("  ")), lookup)
                .unwrap()
                .data_dir,
            Path::new("env")
        );
        assert!(matches!(
            resolve_with(None, |_| None),
            Err(WorkspaceError::MissingDataDir)
        ));
    }

    #[test]
    fn platform_defaults() {
        let paths = resolve_with(None, |key| match key {
            DATA_DIR_ENV => Some(" ".into()),
            "HOME" => Some("home".into()),
            "APPDATA" => Some("roaming".into()),
            _ => None,
        })
        .unwrap();
        let base = if cfg!(windows) {
            PathBuf::from("roaming")
        } else if cfg!(target_os = "macos") {
            PathBuf::from("home").join("Library/Application Support")
        } else {
            PathBuf::from("home").join(".local/share")
        };
        assert_eq!(paths.data_dir, base.join("io.github.fyzzzz05.buaa-learn"));
        if !cfg!(any(windows, target_os = "macos")) {
            let paths = resolve_with(None, |key| {
                (key == "XDG_DATA_HOME").then(|| PathBuf::from("xdg"))
            })
            .unwrap();
            assert_eq!(paths.data_dir, Path::new("xdg").join(APP_IDENTIFIER));
        }
    }
}
