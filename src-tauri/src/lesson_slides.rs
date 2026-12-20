use super::*;
use buaa_core::slide_pdf::SlidePdf;

const NO_SLIDES: ApiError = ApiError(
    StatusCode::BAD_REQUEST,
    "本节暂无 PPT 截图，请先获取或刷新材料",
);
const CHANGED: ApiError = ApiError(StatusCode::CONFLICT, "课件已更新，请重新导出");

fn snapshot(m: &Value) -> String {
    format!("{:x}", Sha256::digest(m["slides"].to_string()))
}

fn folder(id: &str) -> String {
    format!("lesson-{:x}", Sha256::digest(id))
}

pub(in crate::bridge) fn current(
    db: &Store,
    root: &FilePath,
    o: &str,
    id: &str,
    m: &Value,
) -> Result<Option<(Value, PathBuf)>, ApiError> {
    let Some(meta) = db.get(o, Kind::SlidesPdf, id)? else {
        return Ok(None);
    };
    if meta["snapshot"] != snapshot(m) || rows(&m["slides"]).is_empty() {
        return Ok(None);
    }
    let Ok(dir) = directory(root, o, &folder(id), text(&meta["artifact_id"]), false) else {
        return Ok(None);
    };
    let path = dir.join("slides.pdf");
    Ok(
        (path.is_file() && path.canonicalize().ok().as_ref() == Some(&path))
            .then_some((meta, path)),
    )
}

// The cache and renderer are shared with course packs. Only publish a complete
// PDF, and never hold the SQLite writer during network or image processing.
fn render(s: &Bridge, owner: &str, id: &str, material: Value) -> Result<usize, ApiError> {
    let root = &s.data_directory;
    let slides = rows(&material["slides"]);
    if slides.len() > 10_000 {
        return Err(bad("课件页数超过导出上限"));
    }
    let mut missing = std::collections::HashSet::new();
    for slide in slides {
        let url = text(&slide["url"]);
        if !url.starts_with("https://resource.msa.buaa.edu.cn/") {
            return Err(bad("课件图片地址无效，请刷新材料"));
        }
        if !slide_path(root, owner, url).is_file() {
            missing.insert(url.to_owned());
        }
    }
    cache_slides_with_progress(root, owner, missing.into_iter().collect(), |_, _| {});
    let aid = token();
    let dir = directory(root, owner, &folder(id), &aid, true)?;
    let mut pending = PendingExport(Some(dir.clone()));
    let digest = snapshot(&material);
    let mut pdf = SlidePdf::create(&dir.join("slides.pdf"), &digest).map_err(|_| INTERNAL)?;
    let cache = root.canonicalize().map_err(|_| INTERNAL)?;
    for slide in slides {
        let path = slide_path(&cache, owner, text(&slide["url"]));
        if path.canonicalize().ok().as_ref() != Some(&path) {
            return Err(bad("课件图片未下载完整，请检查校园网连接后重试"));
        }
        let mut bytes = Vec::new();
        disk::File::open(&path)
            .and_then(|f| {
                f.take(slide_image::MAX_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|_| bad("课件图片读取失败"))?;
        pdf.add(&bytes, slide["start"].as_f64().unwrap_or_default() as u64)
            .map_err(|_| bad("课件图片无效或超过导出限制"))?;
    }
    let count = pdf
        .finish()
        .map_err(|_| bad("无法写入 PDF，请检查存储空间"))?;
    drop(pdf);
    let mut db = s.store.lock().map_err(|_| INTERNAL)?;
    if db.get_setting("profile")?["owner"] != owner
        || db.get(owner, Kind::Lesson, id)?.is_none()
        || snapshot(&db.get(owner, Kind::Material, id)?.ok_or(CHANGED)?) != digest
    {
        return Err(CHANGED);
    }
    let old = db.get(owner, Kind::SlidesPdf, id)?;
    db.put(
        owner,
        Kind::SlidesPdf,
        id,
        &json!({"artifact_id":aid,"snapshot":digest,
        "created_at":Utc::now(),"slide_count":count}),
    )?;
    pending.0 = None;
    drop(db);
    if let Some(old) = old {
        if let Ok(previous) = directory(root, owner, &folder(id), text(&old["artifact_id"]), false)
        {
            let _ = disk::remove_file(previous.join("slides.pdf"));
            let _ = disk::remove_dir(previous);
        }
    }
    Ok(count)
}

pub(in crate::bridge) async fn export(
    State(s): State<Shared>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let Json((owner, job, input)) =
        database(s.clone(), move |db, o, _| {
            if o.is_empty() {
                return Err(UNAUTHORIZED_OWNER);
            }
            if !safe(o) {
                return Err(MISSING);
            }
            db.get(o, Kind::Lesson, &id)?.ok_or(MISSING)?;
            let m = db
                .get(o, Kind::Material, &id)?
                .filter(|m| !rows(&m["slides"]).is_empty())
                .ok_or(NO_SLIDES)?;
            if let Some(job) = db.list(o, Kind::Job)?.into_iter().find(|j| {
                j["kind"] == "slides-pdf" && j["target"] == id && j["status"] == "running"
            }) {
                return Ok((o.to_owned(), job, None));
            }
            let key = token();
            let now = Utc::now();
            let job = json!({"id":key,"target":id,"kind":"slides-pdf","status":"running",
            "message":"正在生成去重课件 PDF","created_at":now,"updated_at":now});
            db.put(o, Kind::Job, &key, &job)?;
            Ok((o.to_owned(), job, Some((id, key, m))))
        })
        .await?;
    if let Some((id, key, m)) = input {
        let mut record = job.clone();
        tokio::task::spawn_blocking(move || {
            let (status, message) = match render(&s, &owner, &id, m) {
                Ok(n) => ("completed", format!("去重课件 PDF 已生成，共 {n} 页")),
                Err(e) => ("failed", e.1.to_owned()),
            };
            record["status"] = json!(status);
            record["message"] = json!(message);
            record["updated_at"] = json!(Utc::now());
            if let Ok(mut db) = s.store.lock() {
                let _ = db.put(&owner, Kind::Job, &key, &record);
            }
        });
    }
    Ok((StatusCode::ACCEPTED, Json(job)))
}

pub(in crate::bridge) async fn download(
    State(s): State<Shared>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let root = s.data_directory.clone();
    let (file, name) = read_account(s, move |db, o| {
        let l = db.get(o, Kind::Lesson, &id)?.ok_or(MISSING)?;
        let m = db.get(o, Kind::Material, &id)?.ok_or(MISSING)?;
        let (_, path) = current(db, &root, o, &id, &m)?.ok_or(MISSING)?;
        let name = format!(
            "{}-{}-去重课件.pdf",
            text(&l["course_name"]),
            text(&l["title"])
        );
        Ok((disk::File::open(path).map_err(|_| MISSING)?, name))
    })
    .await?;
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
            (header::CONTENT_TYPE, "application/pdf".to_owned()),
            (header::CACHE_CONTROL, "private, no-store".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"slides.pdf\"; filename*=UTF-8''{}",
                    utf8_percent_encode(&name, NON_ALPHANUMERIC)
                ),
            ),
        ],
        axum::body::Body::from_stream(stream),
    )
        .into_response())
}
