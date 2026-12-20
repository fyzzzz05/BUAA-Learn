#[path = "lesson_slides.rs"]
pub(super) mod slides;
use super::*;
use crate::auth::{batch_state, Batch};
use buaa_core::{course_pack::*, slide_image};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use sha2::{Digest, Sha256};
use std::{
    fs as disk,
    io::{Cursor, Read, Write},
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
fn safe(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
fn slide_path(root: &FilePath, o: &str, url: &str) -> PathBuf {
    root.join("slide-cache")
        .join(o)
        .join(format!("{:x}", Sha256::digest(url)))
}
pub(crate) fn cache_slides(root: &FilePath, o: &str, m: &Value) {
    if !safe(o) || rows(&m["slides"]).is_empty() {
        return;
    }
    let urls: Vec<String> = rows(&m["slides"])
        .iter()
        .map(|slide| text(&slide["url"]).to_owned())
        .filter(|url| {
            url.starts_with("https://resource.msa.buaa.edu.cn/")
                && !slide_path(root, o, url).exists()
        })
        .collect();
    if urls.is_empty() {
        return;
    }
    let Ok(client) = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(12))
        .build()
    else {
        return;
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = urls.len().min(6);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let idx = next.fetch_add(1, Ordering::Relaxed);
                let Some(url) = urls.get(idx) else {
                    break;
                };
                let path = slide_path(root, o, url);
                if path.exists() {
                    continue;
                }
                let Ok(res) = client.get(url).send().and_then(|r| r.error_for_status()) else {
                    continue;
                };
                let mut data = vec![];
                if res
                    .take(slide_image::MAX_BYTES as u64 + 1)
                    .read_to_end(&mut data)
                    .is_ok()
                    && slide_image::inspect(&data).is_ok()
                    && disk::create_dir_all(path.parent().unwrap()).is_ok()
                {
                    let tmp = path.with_extension(token());
                    if disk::write(&tmp, data)
                        .and_then(|_| disk::rename(&tmp, path))
                        .is_err()
                    {
                        let _ = disk::remove_file(tmp);
                    }
                }
            });
        }
    });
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

fn directory(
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
struct PendingExport(Option<PathBuf>);
impl Drop for PendingExport {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = disk::remove_dir_all(dir);
        }
    }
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
    // The API's incremental baseline is course-wide, even after changing output format.
    if let Some(old) = &mut previous {
        old.config = cfg.clone()
    }
    let included = rows(&view["lessons"])
        .iter()
        .filter(|l| {
            if let PackPreset::Custom(opt) = &cfg.preset {
                if !opt.lesson_ids.iter().any(|i| l["lesson_id"] == *i) {
                    return false;
                }
            }
            mode == IncrementalMode::Full
                || l["status"] == "new"
                || (mode == IncrementalMode::NewAndUpdated && l["status"] == "updated")
        })
        .count();
    if included == 0 {
        if mode == IncrementalMode::Full {
            return Err(bad("没有可导出的课次"));
        }
        return Ok(
            json!({"empty_diff":true,"message":"自上次导出以来没有新增或变更课次","included_lessons":0,"volume_count":0,"artifact_id":null,"filename":null,"download_url":null,"prompts_markdown":render_review_prompts()}),
        );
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
pub(super) async fn download(
    State(s): State<Shared>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let root = s.data_directory.clone();
    let Json(meta) = account(s, move |db, o| {
        db.get(o, Kind::Course, &id)?.ok_or(MISSING)?;
        let mut m = db
            .get(o, Kind::Meta, &format!("pack_artifact:{aid}"))?
            .ok_or(MISSING)?;
        if m["course_id"] != id || m["artifact_id"] != aid {
            return Err(MISSING);
        }
        let dir = directory(&root, o, &id, &aid, false)?;
        let ext = text(&m["filename"]).rsplit('.').next().ok_or(MISSING)?;
        if !matches!(ext, "zip" | "pdf" | "md" | "txt") {
            return Err(MISSING);
        }
        let path = dir.join(format!("course-pack.{ext}"));
        if path.canonicalize().ok().as_ref() != Some(&path) {
            return Err(MISSING);
        }
        m["path"] = json!(path);
        Ok(m)
    })
    .await?;
    let name = text(&meta["filename"]);
    let ext = name.rsplit('.').next().ok_or(MISSING)?;
    let bytes = fs::read(text(&meta["path"])).await.map_err(|_| MISSING)?;
    Ok((
        [
            (header::CONTENT_TYPE, text(&meta["mime_type"]).to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"course-pack.{ext}\"; filename*=UTF-8''{}",
                    utf8_percent_encode(name, NON_ALPHANUMERIC)
                ),
            ),
        ],
        bytes,
    )
        .into_response())
}

fn set_run(s: &Bridge, owner: &str, course_id: &str, value: Value) {
    s.pack_runs
        .lock()
        .unwrap()
        .insert((owner.to_owned(), course_id.to_owned()), value);
}

fn cache_slides_with_progress(
    root: &FilePath,
    owner: &str,
    urls: Vec<String>,
    on_tick: impl Fn(usize, usize) + Send + Sync,
) {
    let total = urls.len();
    if !safe(owner) || total == 0 {
        return;
    }
    let Ok(client) = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(12))
        .build()
    else {
        return;
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let workers = total.min(8);
    on_tick(0, total);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let idx = next.fetch_add(1, Ordering::Relaxed);
                let Some(url) = urls.get(idx) else {
                    break;
                };
                let path = slide_path(root, owner, url);
                if !path.exists() {
                    for _attempt in 0..2 {
                        if let Ok(res) = client.get(url).send().and_then(|r| r.error_for_status()) {
                            let mut data = vec![];
                            if res
                                .take(slide_image::MAX_BYTES as u64 + 1)
                                .read_to_end(&mut data)
                                .is_ok()
                                && slide_image::inspect(&data).is_ok()
                                && disk::create_dir_all(path.parent().unwrap()).is_ok()
                            {
                                let tmp = path.with_extension(token());
                                if disk::write(&tmp, data)
                                    .and_then(|_| disk::rename(&tmp, &path))
                                    .is_ok()
                                {
                                    break;
                                }
                                let _ = disk::remove_file(tmp);
                            }
                        }
                    }
                }
                let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                on_tick(finished, total);
            });
        }
    });
}

pub(super) async fn run_status(State(s): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let cid = id.clone();
    let Json(owner_val) = account(s.clone(), move |db, o| {
        db.get(o, Kind::Course, &cid)?.ok_or(MISSING)?;
        Ok(json!(o))
    })
    .await?;
    let owner = text(&owner_val).to_owned();
    let mut current = s
        .pack_runs
        .lock()
        .unwrap()
        .get(&(owner.clone(), id.clone()))
        .cloned()
        .unwrap_or_else(|| {
            json!({
                "run_id": null,
                "status": "idle",
                "stage": "idle",
                "label": "",
                "done": 0,
                "total": 0,
                "percent": 0,
                "result": null,
                "error": null
            })
        });
    // While syncing materials, enrich live lesson counts from batch_state.
    if current["status"] == "running" && current["stage"] == "sync_materials" {
        let db = s.store.lock().map_err(|_| INTERNAL)?;
        if let Ok(b) = batch_state(&db, &owner, &id) {
            let total = b["total"].as_u64().unwrap_or(0);
            let done = b["completed"].as_u64().unwrap_or(0)
                + b["partial"].as_u64().unwrap_or(0)
                + b["no_recording"].as_u64().unwrap_or(0)
                + b["failed"].as_u64().unwrap_or(0);
            if let Some(pct) = (done * 45).checked_div(total) {
                let pct = pct.clamp(4, 45);
                current["done"] = json!(done);
                current["total"] = json!(total);
                current["percent"] = json!(pct);
                current["label"] = json!(format!("正在并行获取课堂材料（{done} / {total} 讲）"));
            }
        }
    }
    Ok(Json(current))
}

pub(super) async fn run_start(
    State(s): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<Value>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let cid = id.clone();
    let Json(owner_val) = account(s.clone(), move |db, o| {
        db.get(o, Kind::Course, &cid)?.ok_or(MISSING)?;
        Ok(json!(o))
    })
    .await?;
    let owner = text(&owner_val).to_owned();
    let payload = input?.0;
    {
        let runs = s.pack_runs.lock().unwrap();
        if let Some(existing) = runs.get(&(owner.clone(), id.clone())) {
            if existing["status"] == "running" {
                return Ok((StatusCode::ACCEPTED, Json(existing.clone())));
            }
        }
    }
    let run_id = token();
    let initial = json!({
        "run_id": run_id,
        "status": "running",
        "stage": "sync_materials",
        "label": "正在检查课程材料…",
        "done": 0,
        "total": 0,
        "percent": 4,
        "result": null,
        "error": null
    });
    set_run(&s, &owner, &id, initial.clone());
    let shared = s.clone();
    std::thread::spawn(move || {
        let root = shared.data_directory.clone();
        let auth_status = shared.auth.status();
        let can_fetch =
            auth_status["logged_in"] == true && auth_status["recording_authorized"] == true;
        let force_sync = payload
            .get("sync_before_export")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut export_payload = payload.clone();
        if let Some(obj) = export_payload.as_object_mut() {
            obj.remove("sync_before_export");
        }
        // Stage 1: fetch missing/unfetched lessons automatically when online.
        let need_fetch = {
            let db = shared.store.lock().unwrap();
            batch_state(&db, &owner, &id)
                .map(|b| {
                    b["total"].as_u64().unwrap_or(0) == 0
                        || b["pending"].as_u64().unwrap_or(0) > 0
                        || b["failed"].as_u64().unwrap_or(0) > 0
                })
                .unwrap_or(false)
        };
        if force_sync && can_fetch && need_fetch {
            set_run(
                &shared,
                &owner,
                &id,
                json!({
                    "run_id": run_id,
                    "status": "running",
                    "stage": "sync_materials",
                    "label": "正在并行获取课堂材料…",
                    "done": 0,
                    "total": 0,
                    "percent": 6,
                    "result": null,
                    "error": null
                }),
            );
            if let Err(err_msg) = shared
                .auth
                .run_batch_sync(&id, Batch::default(), root.clone())
            {
                set_run(
                    &shared,
                    &owner,
                    &id,
                    json!({
                        "run_id": run_id,
                        "status": "failed",
                        "stage": "error",
                        "label": "获取材料失败",
                        "done": 0,
                        "total": 0,
                        "percent": 0,
                        "result": null,
                        "error": err_msg
                    }),
                );
                return;
            }
        }
        // Stage 2: if slides PDF is requested, concurrently cache any missing PPT images with live counts.
        let wants_pdf = export_payload["format"] == "pdf"
            || export_payload["custom"]["include_slides_pdf"] == true;
        if wants_pdf {
            let missing_urls: Vec<String> = {
                let db = shared.store.lock().unwrap();
                let allowed_ids: Option<Vec<String>> = export_payload["custom"]["lesson_ids"]
                    .as_array()
                    .filter(|arr| !arr.is_empty())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    });
                let mut seen = std::collections::HashSet::new();
                let mut urls = Vec::new();
                if let Ok(lessons) = db.list(&owner, Kind::Lesson) {
                    for l in lessons.into_iter().filter(|l| l["course_id"] == id) {
                        let lid = text(&l["id"]);
                        if let Some(ref allowed) = allowed_ids {
                            if !allowed.iter().any(|x| x == lid) {
                                continue;
                            }
                        }
                        if let Ok(Some(m)) = db.get(&owner, Kind::Material, lid) {
                            for slide in rows(&m["slides"]) {
                                let u = text(&slide["url"]);
                                if u.starts_with("https://resource.msa.buaa.edu.cn/")
                                    && !slide_path(&root, &owner, u).exists()
                                    && seen.insert(u.to_owned())
                                {
                                    urls.push(u.to_owned());
                                }
                            }
                        }
                    }
                }
                urls
            };
            if !missing_urls.is_empty() {
                cache_slides_with_progress(&root, &owner, missing_urls, |done, total| {
                    let pct = 45 + ((done * 35) / total.max(1));
                    set_run(
                        &shared,
                        &owner,
                        &id,
                        json!({
                            "run_id": run_id,
                            "status": "running",
                            "stage": "cache_slides",
                            "label": format!("正在并行下载 PPT 课件（{done} / {total} 张）"),
                            "done": done,
                            "total": total,
                            "percent": pct,
                            "result": null,
                            "error": null
                        }),
                    );
                });
            }
        }
        // Stage 3: package files (deduplicated PDF + per-lesson Markdown + ZIP).
        set_run(
            &shared,
            &owner,
            &id,
            json!({
                "run_id": run_id,
                "status": "running",
                "stage": "packaging",
                "label": if wants_pdf { "正在生成去重课件 PDF 并打包…" } else { "正在按课次打包资料…" },
                "done": 0,
                "total": 0,
                "percent": 86,
                "result": null,
                "error": null
            }),
        );
        // Ensure custom lesson_ids covers newly fetched lessons when empty.
        if export_payload["preset"] == "custom"
            && export_payload["custom"]["lesson_ids"]
                .as_array()
                .is_some_and(|a| a.is_empty())
        {
            let db = shared.store.lock().unwrap();
            if let Ok(lessons) = db.list(&owner, Kind::Lesson) {
                let ids: Vec<Value> = lessons
                    .into_iter()
                    .filter(|l| l["course_id"] == id)
                    .map(|l| l["id"].clone())
                    .collect();
                export_payload["custom"]["lesson_ids"] = Value::Array(ids);
            }
        }
        let outcome = export_pack_with_store(
            &shared.store,
            &owner,
            &id,
            &root,
            export_payload,
            |event| {
                let (label, done, total, percent) = match event {
                    PackProgress::Pdf { done, total } => (
                        format!("正在生成去重课件 PDF（{done} / {total} 讲）"),
                        done,
                        total,
                        86 + 11 * done / total,
                    ),
                    PackProgress::Packaging => ("正在打包资料…".to_owned(), 0, 0, 98),
                };
                set_run(
                    &shared,
                    &owner,
                    &id,
                    json!({"run_id":run_id,"status":"running","stage":"packaging","label":label,"done":done,"total":total,"percent":percent,"result":null,"error":null}),
                );
            },
        );
        match outcome {
            Ok(res) => set_run(
                &shared,
                &owner,
                &id,
                json!({
                    "run_id": run_id,
                    "status": "completed",
                    "stage": "done",
                    "label": "资料包已生成",
                    "done": 1,
                    "total": 1,
                    "percent": 100,
                    "result": res,
                    "error": null
                }),
            ),
            Err(err) => set_run(
                &shared,
                &owner,
                &id,
                json!({
                    "run_id": run_id,
                    "status": "failed",
                    "stage": "error",
                    "label": "导出失败",
                    "done": 0,
                    "total": 0,
                    "percent": 0,
                    "result": null,
                    "error": err.1
                }),
            ),
        }
    });
    Ok((StatusCode::ACCEPTED, Json(initial)))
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
