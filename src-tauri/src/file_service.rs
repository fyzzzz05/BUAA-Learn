//! Account-scoped artifacts. The client sees opaque IDs, never filesystem paths.
use super::*;
use buaa_core::course_pack::sanitize_filename;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use sha2::{Digest, Sha256};
use std::{fs as disk, path::Path as FilePath};
pub(super) fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
pub(super) fn directory(
    root: &FilePath,
    o: &str,
    id: &str,
    aid: &str,
    create: bool,
) -> Result<PathBuf, ApiError> {
    if !safe(o) || !safe(id) || aid.is_empty() || !aid.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(MISSING);
    }
    let mut path = root.canonicalize().map_err(|_| INTERNAL)?;
    for (index, part) in ["exports", o, id, aid].into_iter().enumerate() {
        path.push(part);
        if create && (index == 3 || !path.exists()) {
            let mut builder = disk::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            if let Err(e) = builder.create(&path) {
                if index == 3 || e.kind() != io::ErrorKind::AlreadyExists {
                    return Err(INTERNAL);
                }
            }
        }
        if path.canonicalize().ok().as_ref() != Some(&path) {
            return Err(MISSING);
        }
    }
    Ok(path)
}
pub(super) struct PendingExport(pub(super) Option<PathBuf>);
impl Drop for PendingExport {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = disk::remove_dir_all(dir);
        }
    }
}
pub(super) fn folder(id: &str) -> String {
    format!("lesson-{:x}", Sha256::digest(id))
}

pub(super) fn send(file: disk::File, name: &str) -> Result<Response, ApiError> {
    let ext = extension(name)?;
    let mime = match ext {
        "txt" => "text/plain; charset=utf-8",
        "md" => "text/markdown; charset=utf-8",
        "pdf" => "application/pdf",
        _ => "application/zip",
    };
    let stream =
        futures_util::stream::try_unfold(fs::File::from_std(file), |mut file| async move {
            use tokio::io::AsyncReadExt;
            let mut buf = vec![0; 65536];
            let n = file.read(&mut buf).await?;
            buf.truncate(n);
            Ok::<_, io::Error>((n > 0).then_some((buf, file)))
        });
    Ok((
        [
            (header::CONTENT_TYPE, mime.to_owned()),
            (header::CACHE_CONTROL, "private, no-store".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"download.{ext}\"; filename*=UTF-8''{}",
                    utf8_percent_encode(name, NON_ALPHANUMERIC)
                ),
            ),
        ],
        axum::body::Body::from_stream(stream),
    )
        .into_response())
}
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

pub(super) fn slide_filename(course: &Value, title: &str) -> String {
    let course = text(&course["name"]).trim();
    let title = if course.is_empty() {
        title.to_owned()
    } else {
        format!("{course} · {title}")
    };
    format!("{}-去重课件.pdf", sanitize_filename(&title))
}

fn extension(name: &str) -> Result<&str, ApiError> {
    name.rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| matches!(*ext, "zip" | "pdf" | "md" | "txt"))
        .ok_or(MISSING)
}

pub(super) fn pack_path(
    root: &FilePath,
    o: &str,
    id: &str,
    aid: &str,
    name: &str,
) -> Result<PathBuf, ApiError> {
    let ext = extension(name)?;
    Ok(directory(root, o, id, aid, false)?.join(format!("course-pack.{ext}")))
}

fn available(path: &FilePath) -> bool {
    path.is_file() && path.canonicalize().ok().as_deref() == Some(path)
}

pub(super) fn open(path: &FilePath) -> Result<disk::File, ApiError> {
    if !available(path) {
        return Err(MISSING);
    }
    disk::File::open(path).map_err(|_| MISSING)
}

// An export is immutable. The same lesson and identical content reuse the same file.
// Metadata is published only after an atomic write and a successful reopen.
pub(super) fn save_text(
    root: &FilePath,
    db: &mut Store,
    owner: &str,
    id: &str,
    name: &str,
    body: &str,
) -> Result<disk::File, ApiError> {
    use std::io::Write;
    let ext = extension(name)?;
    let digest = format!("{:x}", Sha256::digest(format!("{id}\0{ext}\0{body}")));
    let key = format!("lesson_file:{digest}");
    let parent = folder(id);
    if let Some(old) = db.get(owner, Kind::Meta, &key)? {
        if let Ok(dir) = directory(root, owner, &parent, text(&old["artifact_id"]), false) {
            let path = dir.join(format!("lesson.{ext}"));
            if available(&path)
                && disk::metadata(&path).is_ok_and(|m| m.len() == body.len() as u64)
                && disk::read(&path).is_ok_and(|original| original == body.as_bytes())
            {
                return open(&path);
            }
        }
    }
    let aid = token();
    let dir = directory(root, owner, &parent, &aid, true)?;
    let mut pending = PendingExport(Some(dir.clone()));
    let path = dir.join(format!("lesson.{ext}"));
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| INTERNAL)?;
    tmp.write_all(body.as_bytes()).map_err(|_| INTERNAL)?;
    tmp.as_file().sync_all().map_err(|_| INTERNAL)?;
    tmp.persist_noclobber(&path).map_err(|_| INTERNAL)?;
    let file = open(&path)?;
    db.put(
        owner,
        Kind::Meta,
        &key,
        &json!({"lesson_id":id,"artifact_id":aid,"filename":name,"created_at":Utc::now()}),
    )?;
    pending.0 = None;
    Ok(file)
}

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/library", get(list))
        .route("/api/library/{id}", get(download))
        .route("/api/files/save", post(save_as))
}

struct Entry {
    info: Value,
    path: PathBuf,
}
fn entries(
    root: &FilePath,
    db: &Store,
    o: &str,
    only: Option<&str>,
) -> Result<Vec<Entry>, ApiError> {
    let mut files = Vec::new();
    for (kind, key, meta) in db.exported_files(o)? {
        let aid = text(&meta["artifact_id"]);
        let id = format!("{:x}", Sha256::digest(format!("{o}\0{kind}\0{key}\0{aid}")));
        if only.is_some_and(|expected| expected != id) {
            continue;
        }
        let mut name = text(&meta["filename"]).to_owned();
        let (category, cid, path, created) = if key.starts_with("pack_artifact:") && kind == "meta"
        {
            let cid = text(&meta["course_id"]);
            if key != format!("pack_artifact:{aid}") {
                continue;
            }
            (
                "pack",
                cid.to_owned(),
                pack_path(root, o, cid, aid, &name),
                &meta["exported_at"],
            )
        } else {
            let slides = kind == "slides_pdf";
            let lid = if slides {
                &key
            } else {
                text(&meta["lesson_id"])
            };
            let Some(lesson) = db.get(o, Kind::Lesson, lid)? else {
                continue;
            };
            let cid = text(&lesson["course_id"]);
            let (category, file) = if slides {
                name = text(&lesson["title"]).to_owned();
                ("slides", "slides.pdf")
            } else if name.ends_with(".md") {
                ("notes", "lesson.md")
            } else if name.ends_with(".txt") {
                ("transcript", "lesson.txt")
            } else {
                continue;
            };
            (
                category,
                cid.to_owned(),
                directory(root, o, &folder(lid), aid, false).map(|p| p.join(file)),
                &meta["created_at"],
            )
        };
        let Some(course) = db.get(o, Kind::Course, &cid)? else {
            continue;
        };
        if category == "slides" {
            name = slide_filename(&course, &name);
        }
        let path = path.unwrap_or_default();
        let exists = available(&path);
        let info = json!({"id":id,"course":course["name"],"kind":category,"filename":name,"created_at":created,"available":exists});
        files.push(Entry { info, path });
    }
    Ok(files)
}

async fn list(State(s): State<Shared>) -> ApiResult {
    let root = s.data_directory.clone();
    read_account(s, move |db, o| {
        let files: Vec<_> = entries(&root, db, o, None)?
            .into_iter()
            .map(|f| f.info)
            .collect();
        Ok(json!({"files":files}))
    })
    .await
    .map(Json)
}
async fn resolve_library(s: Shared, id: String) -> Result<(disk::File, String), ApiError> {
    let root = s.data_directory.clone();
    read_account(s, move |db, o| {
        let entry = entries(&root, db, o, Some(&id))?.pop().ok_or(MISSING)?;
        Ok((open(&entry.path)?, text(&entry.info["filename"]).to_owned()))
    })
    .await
}

async fn download(State(s): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let (file, name) = resolve_library(s, id).await?;
    send(file, &name)
}

#[derive(Deserialize)]
struct SaveRequest {
    source: String,
}

fn decode_segment(raw: &str) -> Result<String, ApiError> {
    let decoded = percent_decode_str(raw)
        .decode_utf8()
        .map_err(|_| MISSING)?
        .into_owned();
    if decoded.is_empty()
        || decoded == "."
        || decoded == ".."
        || decoded.contains(['/', '\\', '\0'])
    {
        return Err(MISSING);
    }
    Ok(decoded)
}

async fn resolve_source(s: Shared, source: &str) -> Result<(disk::File, String), ApiError> {
    let trimmed = source.trim();
    if !trimmed.starts_with("/api/")
        || trimmed.contains(['?', '#', '\\', '\0'])
        || trimmed.starts_with("//")
    {
        return Err(MISSING);
    }
    let parts: Vec<&str> = trimmed.trim_start_matches('/').split('/').collect();
    match parts.as_slice() {
        ["api", "library", id] => resolve_library(s, decode_segment(id)?).await,
        ["api", "courses", course_id, "pack", "download", artifact_id] => {
            pack_service::resolve_download(
                s,
                decode_segment(course_id)?,
                decode_segment(artifact_id)?,
            )
            .await
        }
        ["api", "lessons", lesson_id, "transcript.txt"] => {
            lesson_service::resolve_download(
                s,
                decode_segment(lesson_id)?,
                lesson_service::Download::Transcript,
            )
            .await
        }
        ["api", "lessons", lesson_id, "export"] => {
            lesson_service::resolve_download(
                s,
                decode_segment(lesson_id)?,
                lesson_service::Download::Notes,
            )
            .await
        }
        ["api", "lessons", lesson_id, "slides", "pdf"] => {
            lesson_slides::resolve_download(s, decode_segment(lesson_id)?).await
        }
        _ => Err(MISSING),
    }
}

fn copy_to_destination(mut source: disk::File, dest: &FilePath) -> Result<(), ApiError> {
    if dest.is_dir() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "请选择具体文件保存位置，不能覆盖文件夹",
        ));
    }
    let parent = dest.parent().filter(|p| p.is_dir());
    if let Some(dir) = parent {
        if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir) {
            if io::copy(&mut source, tmp.as_file_mut()).is_ok()
                && tmp.as_file().sync_all().is_ok()
                && tmp.persist(dest).is_ok()
            {
                return Ok(());
            }
            let _ = io::Seek::seek(&mut source, io::SeekFrom::Start(0));
        }
    }
    let mut target = disk::File::create(dest).map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "无法写入所选导出位置，请检查文件夹权限",
        )
    })?;
    io::copy(&mut source, &mut target).map_err(|_| {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "写入导出文件失败，请稍后重试",
        )
    })?;
    let _ = target.sync_all();
    Ok(())
}

async fn save_as(
    State(s): State<Shared>,
    input: Result<Json<SaveRequest>, JsonRejection>,
) -> ApiResult {
    let Some(host) = s.save_host.clone() else {
        return Err(ApiError(
            StatusCode::NOT_IMPLEMENTED,
            "当前平台不支持选择导出位置",
        ));
    };
    let req = input?.0;
    let (file, suggested_name) = resolve_source(s.clone(), &req.source).await?;
    let initial_dir = {
        let store = s.store.lock().map_err(|_| INTERNAL)?;
        store
            .get_setting("export_preferences")
            .ok()
            .and_then(|v| v["last_dir"].as_str().map(PathBuf::from))
            .filter(|p| p.is_dir())
    };
    let store = s.store.clone();
    let result = tokio::task::spawn_blocking(move || -> Result<Value, ApiError> {
        let picked = host
            .pick_save_path(&suggested_name, initial_dir.as_deref())
            .map_err(|_| {
                ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "无法打开导出位置选择窗口",
                )
            })?;
        let Some(dest) = picked else {
            return Ok(json!({"saved": false, "cancelled": true}));
        };
        copy_to_destination(file, &dest)?;
        let parent_dir = dest.parent().map(FilePath::to_path_buf);
        if let Some(dir) = parent_dir.as_deref().and_then(FilePath::to_str) {
            if let Ok(db) = store.lock() {
                let mut prefs = db
                    .get_setting("export_preferences")
                    .ok()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                prefs["last_dir"] = json!(dir);
                let _ = db.set_setting("export_preferences", &prefs);
            }
        }
        let saved_name = dest
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&suggested_name)
            .to_owned();
        let saved_dir = parent_dir
            .as_deref()
            .and_then(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .or_else(|| p.to_str())
            })
            .unwrap_or_default()
            .to_owned();
        Ok(json!({
            "saved": true,
            "cancelled": false,
            "filename": saved_name,
            "directory": saved_dir
        }))
    })
    .await
    .map_err(|_| INTERNAL)??;
    Ok(Json(result))
}
