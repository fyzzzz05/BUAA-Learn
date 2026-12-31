#[path = "pack_pipeline.rs"]
pub(super) mod pipeline;
use super::file_service::{directory, safe, PendingExport};
use super::material_cache::{cache_slides_with_progress, slide_path};
use super::*;
use crate::auth::{batch_state, Batch};
use buaa_core::course_pack::*;
use sha2::{Digest, Sha256};
use std::{
    fs as disk,
    io::{Cursor, Write},
    path::Path as FilePath,
};

const INVALID: ApiError = ApiError(StatusCode::BAD_REQUEST, "资料包配置无效");
fn bad(msg: &'static str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg)
}
fn error(e: PackError) -> ApiError {
    bad(match e {
        PackError::Sensitive => "材料可能包含凭据或本地路径，请先脱敏",
        PackError::TooLong => "单段内容超过分卷上限，请调大上限",
        PackError::NoSlides => "没有可导出的本地课件",
        PackError::Image => "课件读取失败或内容已变更",
        PackError::Pdf => "无法生成课件 PDF",
        PackError::Zip => "无法生成压缩包",
        PackError::Publish(_) => "资料包发布失败，请检查存储空间",
        PackError::Invalid => "课次标识、时间或课件对应关系无效",
    })
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub(super) async fn progress(State(s): State<Shared>, Path(id): Path<String>) -> ApiResult {
    account(s, move |db, o| {
        db.get(o, Kind::Course, &id)?.ok_or(MISSING)?;
        Ok(batch_state(db, o, &id)?)
    })
    .await
}
pub(super) async fn batch(
    State(s): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<Batch>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let cid = id.clone();
    let Json(owner) = account(s.clone(), move |db, o| {
        db.get(o, Kind::Course, &cid)?.ok_or(MISSING)?;
        Ok(json!(o))
    })
    .await?;
    let Json(b) = input?;
    if !b.valid() {
        return Err(bad("请选择课次或有效日期范围"));
    }
    let root = s.data_directory.clone();
    queue(s, Work::Batch(id, b, root, text(&owner).into())).await
}

fn config(
    db: &mut Store,
    o: &str,
    id: &str,
    patch: Option<Value>,
) -> Result<(Value, SavedPackConfig), ApiError> {
    db.get(o, Kind::Course, id)?.ok_or(MISSING)?;
    let key = format!("pack_config:{id}");
    let mut v = db.get(o, Kind::Meta, &key)?.unwrap_or_else(|| {
        json!({
        "preset":"exam_review","format":"zip","max_volume_bytes":DEFAULT_MAX_VOLUME_BYTES,
        "split_by_lesson":true,
        "custom":{"lesson_ids":[],"include_summary":true,"include_chapters":true,
        "include_transcript":true,"include_clues":true,"include_slides_pdf":false}
        })
    });
    if v.get("split_by_lesson").is_none() {
        v["split_by_lesson"] = json!(true);
    }
    if let Some(p) = &patch {
        for (k, val) in p.as_object().ok_or(INVALID)? {
            if k == "custom" {
                for (field, x) in val.as_object().ok_or(INVALID)? {
                    if v[k].get(field).is_none() {
                        return Err(INVALID);
                    }
                    v[k][field] = x.clone();
                }
            } else if v.get(k).is_some() {
                v[k] = val.clone()
            } else {
                return Err(INVALID);
            }
        }
    }
    let custom: CustomPackOptions =
        serde_json::from_value(v["custom"].clone()).map_err(|_| INVALID)?;
    for lid in &custom.lesson_ids {
        if !db
            .get(o, Kind::Lesson, lid)?
            .is_some_and(|l| l["course_id"] == id)
        {
            return Err(INVALID);
        }
    }
    let preset = match text(&v["preset"]) {
        "exam_review" => PackPreset::ExamReview,
        "light" => PackPreset::Light,
        "full" => PackPreset::Full,
        "custom" => PackPreset::Custom(custom),
        _ => return Err(INVALID),
    };
    let format = match text(&v["format"]) {
        "markdown" => PackFormat::Markdown,
        "txt" => PackFormat::Txt,
        "pdf" => PackFormat::Pdf,
        "zip" => PackFormat::Zip,
        _ => return Err(INVALID),
    };
    let max_volume_bytes = v["max_volume_bytes"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or(INVALID)?;
    let split_by_lesson = v["split_by_lesson"].as_bool().unwrap_or(true);
    if patch.is_some() {
        db.put(o, Kind::Meta, &key, &v)?
    }
    Ok((
        v,
        SavedPackConfig {
            preset,
            format,
            max_volume_bytes,
            mode: IncrementalMode::Full,
            split_by_lesson,
        },
    ))
}
pub(super) async fn configure(
    State(s): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<Value>, JsonRejection>,
) -> ApiResult {
    account(s, move |db, o| Ok(config(db, o, &id, Some(input?.0))?.0)).await
}

fn material_list<T: serde::de::DeserializeOwned>(value: &Value) -> Result<Vec<T>, ApiError> {
    if value.is_null() {
        return Ok(vec![]);
    }
    serde_json::from_value(value.clone()).map_err(|_| bad("课堂材料格式无效"))
}
struct Pack {
    canonical: CanonicalCoursePack,
    previous: Option<PackExportRecord>,
    view: Value,
}
struct Snapshot {
    course: Value,
    materials: Vec<(Value, Value)>,
    states: Value,
    record: Value,
}

fn snapshot(db: &Store, o: &str, id: &str) -> Result<Snapshot, ApiError> {
    let c = db.get(o, Kind::Course, id)?.ok_or(MISSING)?;
    if !safe(o) || !safe(id) {
        return Err(MISSING);
    }
    let mut materials = vec![];
    let states = clues_service::states(db, o)?;
    for l in db
        .list(o, Kind::Lesson)?
        .into_iter()
        .filter(|l| l["course_id"] == id)
    {
        let lid = text(&l["id"]);
        let m = db.get(o, Kind::Material, lid)?.unwrap_or_default();
        materials.push((l, m));
    }
    let record = db
        .get(o, Kind::Meta, &format!("pack_record:{id}"))?
        .unwrap_or_default();
    Ok(Snapshot {
        course: c,
        materials,
        states,
        record,
    })
}

type OwnerCache = Arc<std::sync::Mutex<Option<SlideHashCache>>>;

fn owner_cache(path: &FilePath) -> OwnerCache {
    static CACHES: std::sync::LazyLock<std::sync::Mutex<HashMap<PathBuf, OwnerCache>>> =
        std::sync::LazyLock::new(Default::default);
    CACHES
        .lock()
        .unwrap()
        .entry(path.to_owned())
        .or_default()
        .clone()
}

fn save_cache(path: &FilePath, cache: &SlideHashCache) -> io::Result<()> {
    let parent = path.parent().unwrap();
    disk::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(&serde_json::to_vec(cache)?)?;
    tmp.persist(path)?;
    Ok(())
}

fn cached_build(
    slot: &OwnerCache,
    path: &FilePath,
    input: CoursePackInput,
) -> Result<CanonicalCoursePack, ApiError> {
    // Serialize updates for this owner only. A missing or damaged index is disposable.
    let mut guard = slot.lock().map_err(|_| INTERNAL)?;
    let cache = guard.get_or_insert_with(|| {
        disk::read(path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    });
    let result = cache.build(input).map_err(error)?;
    if cache.is_dirty() && save_cache(path, cache).is_ok() {
        cache.mark_saved();
    }
    Ok(result)
}

fn load(data: Snapshot, o: &str, id: &str, root: &FilePath) -> Result<Pack, ApiError> {
    let Snapshot {
        course: c,
        materials,
        states,
        record,
    } = data;
    let mut input = CoursePackInput {
        course_id: id.into(),
        course_name: text(&c["name"]).into(),
        teachers: text(&c["teachers"]).into(),
        semester: text(&c["semester"]).into(),
        ..Default::default()
    };
    let mut dates = HashMap::new();
    for (l, m) in materials {
        let lid = text(&l["id"]);
        let mut lesson = LessonPackInput {
            lesson_id: lid.into(),
            title: text(&l["title"]).into(),
            start_at: l["start_at"]
                .as_i64()
                .or_else(|| {
                    chrono::DateTime::parse_from_rfc3339(text(&l["date"]))
                        .ok()
                        .map(|t| t.timestamp())
                })
                .or_else(|| {
                    text(&l["date"])
                        .parse::<chrono::NaiveDate>()
                        .ok()
                        .map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() - 28800)
                })
                .unwrap_or_default(),
            has_recording: l["has_recording"] == true,
            summary: serde_json::from_value(m["platform_summary"].clone())
                .map_err(|_| bad("摘要格式无效"))?,
            ..Default::default()
        };
        lesson.summary = lesson.summary.filter(|v| v != &Default::default());
        lesson.chapters = material_list(&m["platform_chapters"])?;
        lesson.transcript = material_list(&m["segments"])?;
        for clue in buaa_core::clues::extract(id, lid, &lesson.transcript) {
            let status = &states[&clue.id]["status"];
            if status != "ignored" {
                input.clues.push(CourseClue {
                    confirmed: status == "confirmed",
                    kind: clue.kind_label.into(),
                    text: clue.quote,
                    lesson_id: lid.into(),
                    start: clue.start,
                    end: clue.end,
                });
            }
        }
        lesson.slides = material_list(&m["slides"])?;
        let paths: Vec<_> = lesson
            .slides
            .iter()
            .map(|s| slide_path(root, o, &s.url))
            .collect();
        lesson.slide_image_paths = paths;
        dates.insert(lid.to_owned(), l["date"].clone());
        input.lessons.push(lesson);
    }
    let path = root.join("slide-cache").join(o).join("hashes.json");
    let canonical = cached_build(&owner_cache(&path), &path, input)?;
    let previous: Option<PackExportRecord> =
        serde_json::from_value(record["record"].clone()).map_err(|_| INTERNAL)?;
    let diff = diff_course_pack(&canonical, previous.as_ref());
    let mut missing = vec![];
    let mut lessons = vec![];
    let mut available = 0;
    for entry in &canonical.lessons {
        let l = &entry.lesson;
        let lid = &l.lesson_id;
        let status = if diff.new_lessons.contains(lid) {
            "new"
        } else if diff.updated_lessons.contains(lid) {
            "updated"
        } else {
            "unchanged"
        };
        if !entry.missing.is_empty() {
            missing.push(json!({"lesson_id":lid,"title":l.title,"missing":entry.missing}))
        }
        if !l.transcript.is_empty()
            || !l.slides.is_empty()
            || l.summary.is_some()
            || !l.chapters.is_empty()
        {
            available += 1
        }
        lessons.push(json!({"lesson_id":lid,"title":l.title,"date":dates[lid],"status":status,"has_transcript":!l.transcript.is_empty(),"has_summary":l.summary.is_some(),"has_chapters":!l.chapters.is_empty(),"has_slides":!l.slides.is_empty(),"missing":entry.missing}));
    }
    let view = json!({"course_id":id,"course_name":canonical.course_name,"last_export":record["last_export"],"summary":{"total_lessons":lessons.len(),"available_lessons":available,"new_lessons":diff.new_lessons.len(),"updated_lessons":diff.updated_lessons.len(),"unchanged_lessons":diff.unchanged_lessons.len(),"missing_items":missing},"lessons":lessons,"prompts_markdown":render_review_prompts()});
    Ok(Pack {
        canonical,
        previous,
        view,
    })
}
pub(super) async fn preview(State(s): State<Shared>, Path(id): Path<String>) -> ApiResult {
    tokio::task::spawn_blocking(move || {
        preview_with_store(&s.store, &id, |data, o| {
            load(data, o, &id, &s.data_directory)
        })
    })
    .await
    .map_err(|_| INTERNAL)?
}

fn preview_with_store(
    store: &std::sync::Mutex<Store>,
    id: &str,
    build: impl FnOnce(Snapshot, &str) -> Result<Pack, ApiError>,
) -> ApiResult {
    let (owner, data, cfg) = {
        let mut db = store.lock().map_err(|_| INTERNAL)?;
        let profile = db.get_setting("profile")?;
        let o = text(&profile["owner"]).trim();
        if o.is_empty() {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "请先登录北航统一身份认证",
            ));
        }
        (
            o.to_owned(),
            snapshot(&db, o, id)?,
            config(&mut db, o, id, None)?.0,
        )
    };
    let mut view = build(data, &owner)?.view;
    view["config"] = cfg;
    Ok(Json(view))
}

fn is_lesson_file(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b'-'
        && !name.starts_with("00-")
        && !name.starts_with("98-")
        && !name.starts_with("99-")
}

fn publish(files: PackFiles, dir: &FilePath) -> io::Result<(String, usize)> {
    let mut volumes = files
        .keys()
        .filter(|k| k.starts_with("vol-") || is_lesson_file(k))
        .count();
    let (ext, bytes) = if files.len() == 1 {
        let (name, bytes) = files.into_iter().next().unwrap();
        if name.ends_with(".zip") {
            let archive = zip::ZipArchive::new(Cursor::new(&bytes))?;
            volumes = archive
                .file_names()
                .filter(|k| k.starts_with("vol-") || is_lesson_file(k))
                .count();
            ("zip", bytes)
        } else {
            ("pdf", bytes)
        }
    } else if volumes == 1 && !files.keys().any(|k| k.ends_with(".pdf")) {
        let mut bytes = vec![];
        let mut ext = "md";
        for (name, data) in files
            .iter()
            .filter(|(k, _)| k.starts_with("00-"))
            .chain(files.iter().filter(|(k, _)| k.starts_with("vol-")))
            .chain(
                files
                    .iter()
                    .filter(|(k, _)| k.starts_with("98-") || k.starts_with("99-")),
            )
        {
            if name.ends_with(".txt") {
                ext = "txt"
            }
            bytes.extend(data);
            bytes.extend(b"\n\n");
        }
        (ext, bytes)
    } else {
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        for (name, data) in files {
            zip.start_file(
                &name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(pack_compression(&name)),
            )?;
            zip.write_all(&data)?
        }
        ("zip", zip.finish()?.into_inner())
    };
    disk::write(dir.join(format!("course-pack.{ext}")), bytes)?;
    Ok((ext.into(), volumes.max(1)))
}

fn export_pack_with_store(
    store: &std::sync::Mutex<Store>,
    o: &str,
    id: &str,
    root: &FilePath,
    mut patch: Value,
    progress: impl Fn(PackProgress) + Sync,
) -> Result<Value, ApiError> {
    let mode = match patch
        .as_object_mut()
        .ok_or(INVALID)?
        .remove("mode")
        .as_ref()
        .map(text)
        .unwrap_or("full")
    {
        "full" => IncrementalMode::Full,
        "new_and_updated" => IncrementalMode::NewAndUpdated,
        "new_lessons_only" => IncrementalMode::NewLessonsOnly,
        _ => return Err(INVALID),
    };
    let (v, mut cfg, data) = {
        let mut db = store.lock().map_err(|_| INTERNAL)?;
        let (v, mut cfg) = config(&mut db, o, id, Some(patch))?;
        cfg.mode = mode;
        (v, cfg, snapshot(&db, o, id)?)
    };
    let Pack {
        canonical,
        mut previous,
        view,
    } = load(data, o, id, root)?;
    if cfg.format == PackFormat::Pdf {
        match &mut cfg.preset {
            PackPreset::Custom(opt) => opt.include_slides_pdf = true,
            _ => cfg.preset = PackPreset::Full,
        }
    }
    // Resolve "all lessons" against this snapshot without saving a fixed selection.
    // Keep the full catalogue in the manifest, but never publish empty lesson files.
    let mut options = cfg.preset.options();
    let mut candidates = 0;
    let mut included = 0;
    let mut ids = Vec::new();
    for (entry, row) in canonical.lessons.iter().zip(rows(&view["lessons"])) {
        let lid = &entry.lesson.lesson_id;
        if !options.lesson_ids.is_empty() && !options.lesson_ids.contains(lid) {
            continue;
        }
        let changed = mode == IncrementalMode::Full
            || row["status"] == "new"
            || (mode == IncrementalMode::NewAndUpdated && row["status"] == "updated");
        candidates += usize::from(changed);
        if entry.has_export_content(&options, cfg.format) {
            ids.push(lid.clone());
            included += usize::from(changed);
        }
    }
    if included == 0 {
        if mode == IncrementalMode::Full || candidates > 0 {
            return Err(if cfg.format == PackFormat::Pdf {
                error(PackError::NoSlides)
            } else {
                bad("所选课次暂无可导出的材料，请重新获取或调整导出内容")
            });
        }
        return Ok(
            json!({"empty_diff":true,"message":"自上次导出以来没有新增或变更课次","included_lessons":0,"volume_count":0,"artifact_id":null,"filename":null,"download_url":null,"prompts_markdown":render_review_prompts()}),
        );
    }
    options.lesson_ids = ids;
    cfg.preset = PackPreset::Custom(options);
    if let Some(old) = &mut previous {
        old.config = cfg.clone()
    }
    let aid = token();
    let dir = directory(root, o, id, &aid, true)?;
    let mut pending = PendingExport(Some(dir.clone()));
    let mut output = None;
    let result = export_course_pack_in_with_progress(
        &canonical,
        &cfg,
        previous.as_ref(),
        &dir,
        progress,
        |files| {
            output = Some(publish(files, &dir)?);
            Ok(())
        },
    );
    let record = result.map_err(error)?;
    let (ext, volumes) = output.ok_or(INTERNAL)?;
    let filename = format!(
        "{}-课程资料包.{ext}",
        sanitize_filename(&canonical.course_name)
    );
    let url = format!("/api/courses/{id}/pack/download/{aid}");
    let mut meta = json!({
        "course_id":id,"artifact_id":aid,"filename":filename,"download_url":url,
        "included_lessons":included,"exported_at":Utc::now(),"preset":v["preset"],"format":v["format"]
    });
    let last = json!({"record":record,"last_export":meta});
    meta["rel_path"] = json!(format!("{id}/{aid}/course-pack.{ext}"));
    meta["mime_type"] = json!(mime_guess::from_ext(&ext)
        .first_or_octet_stream()
        .to_string());
    {
        let mut db = store.lock().map_err(|_| INTERNAL)?;
        db.put_batch(
            o,
            &[
                json!({"kind":"meta","id":format!("pack_record:{id}"),"body":last}),
                json!({"kind":"meta","id":format!("pack_artifact:{aid}"),"body":meta}),
            ],
        )?;
    }
    pending.0 = None;
    Ok(
        json!({"empty_diff":false,"artifact_id":aid,"filename":filename,"download_url":url,"included_lessons":included,"volume_count":volumes,"prompts_markdown":render_review_prompts(),"missing_items":view["summary"]["missing_items"]}),
    )
}
pub(super) async fn export(
    State(s): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<Value>, JsonRejection>,
) -> ApiResult {
    let root = s.data_directory.clone();
    let patch = input?.0;
    let cid = id.clone();
    let Json(owner_val) = account(s.clone(), move |db, o| {
        db.get(o, Kind::Course, &cid)?.ok_or(MISSING)?;
        Ok(json!(o))
    })
    .await?;
    let owner = text(&owner_val).to_owned();
    let shared = s.clone();
    tokio::task::spawn_blocking(move || {
        export_pack_with_store(&shared.store, &owner, &id, &root, patch, |_| {})
    })
    .await
    .map_err(|_| INTERNAL)?
    .map(Json)
}
pub(super) async fn resolve_download(
    s: Shared,
    id: String,
    aid: String,
) -> Result<(disk::File, String), ApiError> {
    let root = s.data_directory.clone();
    read_account(s, move |db, o| {
        db.get(o, Kind::Course, &id)?.ok_or(MISSING)?;
        let meta = db
            .get(o, Kind::Meta, &format!("pack_artifact:{aid}"))?
            .ok_or(MISSING)?;
        if meta["course_id"] != id || meta["artifact_id"] != aid {
            return Err(MISSING);
        }
        let name = text(&meta["filename"]);
        let path = file_service::pack_path(&root, o, &id, &aid, name)?;
        Ok((file_service::open(&path)?, name.to_owned()))
    })
    .await
}
pub(super) async fn download(
    State(s): State<Shared>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let (file, name) = resolve_download(s, id, aid).await?;
    file_service::send(file, &name)
}

#[test]
fn publish_split_pdf_stores_pages_in_multi_lesson_zip() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = PackFiles::from([("01-first.pdf".into(), b"%PDF-a".to_vec())]);
    assert_eq!(
        publish(files.clone(), dir.path()).unwrap(),
        ("pdf".into(), 1)
    );
    files.insert("02-second.pdf".into(), b"%PDF-b".to_vec());
    assert_eq!(publish(files, dir.path()).unwrap(), ("zip".into(), 2));
    let mut archive =
        zip::ZipArchive::new(disk::File::open(dir.path().join("course-pack.zip")).unwrap())
            .unwrap();
    assert_eq!(archive.len(), 2);
    for i in 0..2 {
        assert_eq!(
            archive.by_index(i).unwrap().compression(),
            zip::CompressionMethod::Stored
        );
    }
}

pub(super) fn updates(db: &Store, o: &str, id: &str, root: &FilePath) -> Option<Value> {
    static UPDATES: clues_service::Cache<Option<Value>> =
        std::sync::LazyLock::new(Default::default);
    let record = db
        .raw_record(o, Kind::Meta, &format!("pack_record:{id}"))
        .ok()??;
    let mut hash = Sha256::new()
        .chain_update(root.as_os_str().as_encoded_bytes())
        .chain_update(record);
    // Slide downloads add files without rewriting the lesson material.
    if safe(o) {
        if let Ok(modified) =
            disk::metadata(root.join("slide-cache").join(o)).and_then(|m| m.modified())
        {
            hash.update(
                modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
                    .to_le_bytes(),
            );
        }
    }
    hash.update(db.raw_record(o, Kind::Course, id).ok()??);
    hash.update(
        db.raw_record(o, Kind::Meta, "clue_states")
            .ok()?
            .unwrap_or_default(),
    );
    for lesson in db
        .list(o, Kind::Lesson)
        .ok()?
        .iter()
        .filter(|l| l["course_id"] == id)
    {
        hash.update(lesson.to_string());
        hash.update(
            db.raw_record(o, Kind::Material, text(&lesson["id"]))
                .ok()?
                .unwrap_or_default(),
        );
    }
    clues_service::cached(&UPDATES, o, id, hash.finalize().into(), || {
        compute_updates(db, o, id, root)
    })
    .ok()
    .flatten()
}
fn compute_updates(
    db: &Store,
    o: &str,
    id: &str,
    root: &FilePath,
) -> Result<Option<Value>, ApiError> {
    let mut view = load(snapshot(db, o, id)?, o, id, root)?.view;
    let summary = &view["summary"];
    if ["new_lessons", "updated_lessons"]
        .iter()
        .all(|k| summary[*k] == 0)
    {
        return Ok(None);
    }
    let fields = view.as_object_mut().ok_or(INTERNAL)?;
    fields.remove("lessons");
    fields.remove("prompts_markdown");
    view["href"] = json!(format!("#/pack/{id}"));
    Ok(Some(view))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_hashes_survive_restart_and_expire_on_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hashes.json");
        let slide = dir.path().join("slide");
        disk::write(&slide, b"abc").unwrap();
        let mut input:CoursePackInput=serde_json::from_value(json!({"course_id":"c","lessons":[{"lesson_id":"l","slides":[{"id":"s","url":"","start":0}]}]})).unwrap();
        input.lessons[0].slide_image_paths.push(slide.clone());
        let restart = || {
            cached_build(&OwnerCache::default(), &path, input.clone())
                .ok()
                .unwrap()
                .lessons[0]
                .content_hash
                .clone()
        };
        let original = restart();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        // A sentinel digest distinguishes a disk hit from a redundant rehash.
        let saved = disk::read_to_string(&path).unwrap();
        let sentinel = saved.replace(&format!("{:x}", Sha256::digest(b"abc")), &"0".repeat(64));
        disk::write(&path, sentinel).unwrap();
        assert_ne!(original, restart());
        disk::File::options()
            .write(true)
            .open(&slide)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000000000))
            .unwrap();
        assert_eq!(original, restart());
        disk::write(&slide, b"longer").unwrap();
        assert_ne!(original, restart());
        assert_eq!(
            restart(),
            build_course_pack(input.clone()).unwrap().lessons[0].content_hash
        );
    }

    #[test]
    fn preview_releases_store_before_building() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Store::open(&dir.path().join("test.sqlite3")).unwrap();
        db.set_setting("profile", &json!({"owner":"a"})).unwrap();
        db.put("a", Kind::Course, "c", &json!({"id":"c","name":"课程"}))
            .unwrap();
        db.put(
            "a",
            Kind::Lesson,
            "l",
            &json!({"id":"l","course_id":"c","title":"课堂"}),
        )
        .unwrap();
        let store = std::sync::Mutex::new(db);
        let Json(view) = preview_with_store(&store, "c", |data, o| {
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let db = store.try_lock().expect("preview blocked another request");
                    assert!(db.get(o, Kind::Course, "c").unwrap().is_some());
                });
            });
            load(data, o, "c", dir.path())
        })
        .ok()
        .unwrap();
        assert_eq!(view["course_name"], "课程");
        assert_eq!(view["config"]["preset"], "exam_review");
        assert_eq!(view["summary"]["new_lessons"], 1);
        assert_eq!(view["lessons"][0]["lesson_id"], "l");
    }
}
