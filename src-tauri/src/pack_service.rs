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
            url.starts_with("https://resource.msa.buaa.edu.cn/") && !slide_path(root, o, url).exists()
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
                    if disk::write(&tmp, data).is_ok() {
                        let _ = disk::rename(&tmp, path);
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
fn load(db: &Store, o: &str, id: &str, root: &FilePath) -> Result<Pack, ApiError> {
    let c = db.get(o, Kind::Course, id)?.ok_or(MISSING)?;
    if !safe(o) || !safe(id) {
        return Err(MISSING);
    }
    let mut input = CoursePackInput {
        course_id: id.into(),
        course_name: text(&c["name"]).into(),
        teachers: text(&c["teachers"]).into(),
        semester: text(&c["semester"]).into(),
        ..Default::default()
    };
    let mut dates = HashMap::new();
    for l in db
        .list(o, Kind::Lesson)?
        .into_iter()
        .filter(|l| l["course_id"] == id)
    {
        let lid = text(&l["id"]);
        let m = db.get(o, Kind::Material, lid)?.unwrap_or_default();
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
        lesson.slides = material_list(&m["slides"])?;
        let paths: Vec<_> = lesson
            .slides
            .iter()
            .map(|s| slide_path(root, o, &s.url))
            .collect();
        if paths.iter().all(|p| p.is_file()) {
            lesson.slide_image_paths = paths
        }
        dates.insert(lid.to_owned(), l["date"].clone());
        input.lessons.push(lesson);
    }
    let canonical = build_course_pack(input).map_err(error)?;
    let record = db
        .get(o, Kind::Meta, &format!("pack_record:{id}"))?
        .unwrap_or_default();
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
    let root = s.data_directory.clone();
    account(s, move |db, o| {
        let mut v = load(db, o, &id, &root)?.view;
        v["config"] = config(db, o, &id, None)?.0;
        Ok(v)
    })
    .await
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
            zip.start_file(name, zip::write::SimpleFileOptions::default())?;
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
    for part in ["exports", o, id, aid] {
        path.push(part);
        if create && !path.exists() {
            let mut builder = disk::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&path).map_err(|_| INTERNAL)?
        }
        if path.canonicalize().ok().as_ref() != Some(&path) {
            return Err(MISSING);
        }
    }
    Ok(path)
}
pub(super) async fn export(
    State(s): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<Value>, JsonRejection>,
) -> ApiResult {
    let root = s.data_directory.clone();
    account(s, move |db, o| export_pack(db, o, &id, &root, input?.0)).await
}
fn export_pack(
    db: &mut Store,
    o: &str,
    id: &str,
    root: &FilePath,
    mut patch: Value,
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
    let (v, mut cfg) = config(db, o, id, Some(patch))?;
    cfg.mode = mode;
    let Pack {
        canonical,
        mut previous,
        view,
    } = load(db, o, id, root)?;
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
    let mut output = None;
    let result = export_course_pack_in(&canonical, &cfg, previous.as_ref(), &dir, |files| {
        output = Some(publish(files, &dir)?);
        Ok(())
    });
    let record = result.map_err(|e| {
        let _ = disk::remove_dir_all(&dir);
        error(e)
    })?;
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
    db.put_batch(
        o,
        &[
            json!({"kind":"meta","id":format!("pack_record:{id}"),"body":last}),
            json!({"kind":"meta","id":format!("pack_artifact:{aid}"),"body":meta}),
        ],
    )?;
    Ok(
        json!({"empty_diff":false,"artifact_id":aid,"filename":filename,"download_url":url,"included_lessons":included,"volume_count":volumes,"prompts_markdown":render_review_prompts(),"missing_items":view["summary"]["missing_items"]}),
    )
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
