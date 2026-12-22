//! Local lesson reads and downloads. All paths share the active account boundary.
use super::*;
use buaa_core::course_pack::sanitize_filename;

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/lessons/{lesson_id}", get(lesson))
        .route("/api/lessons/{lesson_id}/subtitles.vtt", get(subtitles))
        .route("/api/lessons/{lesson_id}/transcript.txt", get(transcript))
        .route("/api/lessons/{lesson_id}/export", get(notes))
}
fn timestamp(seconds: f64) -> String {
    let ms = (seconds * 1000.).round() as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
async fn subtitles(State(s): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let Json(material) = account(s, move |db, o| {
        db.get(o, Kind::Lesson, &id)?.ok_or(MISSING)?;
        Ok(db.get(o, Kind::Material, &id)?.unwrap_or_default())
    })
    .await?;
    let mut cues = vec![];
    for segment in rows(&material["segments"]) {
        let text = segment["text"]
            .as_str()
            .unwrap_or_default()
            .replace("-->", " ")
            .replace(['\r', '\n'], " ");
        if text.trim().is_empty() {
            continue;
        }
        let start = segment["start"].as_f64().unwrap_or_default().max(0.);
        let end = segment["end"]
            .as_f64()
            .filter(|end| *end > start)
            .unwrap_or(start + 3.);
        cues.push((start, end, text))
    }
    cues.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut body = String::from("WEBVTT\n\n");
    for (start, end, text) in cues {
        body.push_str(&format!(
            "{} --> {}\n{}\n\n",
            timestamp(start),
            timestamp(end),
            text.trim()
        ));
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/vtt; charset=utf-8"),
            (header::CACHE_CONTROL, "private, max-age=300"),
        ],
        body,
    )
        .into_response())
}

async fn lesson(State(state): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let root = state.data_directory.clone();
    let shared = state.clone();
    read_account(state, move |store, owner| {
        let mut lesson = store
            .get(owner, Kind::Lesson, &id)?
            .filter(Value::is_object)
            .ok_or(MISSING)?;
        let materials = store.get(owner, Kind::Material, &id)?.unwrap_or_default();
        let analysis = store.get(owner, Kind::Analysis, &id)?.unwrap_or_default();
        let pdf = lesson_slides::current(store, &root, owner, &id, &materials)?.map(
            |(meta, _)| json!({"slide_count":meta["slide_count"],"created_at":meta["created_at"]}),
        );
        let (clues, clue_status) = match clues_service::lesson_report(&shared, store, owner, &id) {
            Ok((clues, status)) => (Some(clues), Some(status)),
            Err(_) => (None, None),
        };
        enrich(&mut lesson, &analysis, &materials);
        Ok(json!({
            "lesson": lesson,
            "materials": materials,
            "analysis": analysis,
            "slides_pdf": pdf,
            "clues": clues,
            "clue_status": clue_status
        }))
    })
    .await
    .map(Json)
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn clock(v: &Value) -> String {
    let secs = v.as_f64().unwrap_or_default() as u64;
    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

fn render_transcript(m: &Value) -> Result<String, ApiError> {
    let mut lines = String::from("\u{feff}");
    for row in rows(&m["segments"]) {
        let content = text(&row["text"]).trim();
        if !content.is_empty() {
            lines.push_str(&format!(
                "[{}–{}] {content}\r\n",
                clock(&row["start"]),
                clock(&row["end"])
            ));
        }
    }
    if lines == "\u{feff}" {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "暂无课堂文本，请先获取材料",
        ));
    }
    Ok(lines)
}

fn render_notes(title: &str, a: &Value) -> Result<String, ApiError> {
    if !a.is_object() {
        return Err(ApiError(StatusCode::NOT_FOUND, "尚未生成学习笔记"));
    }
    let mut body = format!("# {title}\n\n> 课堂笔记由模型整理，作业和重要事项请核对课堂原话。\n");
    for warning in rows(&a["timeline_warnings"]) {
        body.push_str(&format!("\n> {}\n", text(warning)));
    }
    for row in rows(&a["sections"]) {
        body.push_str(&format!(
            "\n## {}–{} {}\n\n{}\n",
            clock(&row["start"]),
            clock(&row["end"]),
            text(&row["title"]),
            text(&row["summary"])
        ));
        for point in rows(&row["knowledge_points"]) {
            body.push_str(&format!("- {}\n", text(&point["text"])));
        }
    }
    if a["timeline_status"] == "partial" || rows(&a["sections"]).is_empty() {
        for row in rows(&a["text_summaries"]) {
            body.push_str(&format!(
                "\n### {}–{} 文本摘要\n\n{}\n",
                clock(&row["start"]),
                clock(&row["end"]),
                text(&row["summary"])
            ));
        }
    }
    for (key, label) in [("assignments", "作业"), ("notices", "重要事项")] {
        let points = rows(&a[key]);
        if !points.is_empty() {
            body.push_str(&format!("\n## {label}\n\n"));
        }
        for point in points {
            body.push_str(&format!("- {}", text(&point["text"])));
            if let Some(due) = point["deadline"]
                .as_str()
                .filter(|s| !s.is_empty() && *s != "未说明")
            {
                body.push_str(&format!("（截止：{due}）"));
            }
            for id in rows(&point["evidence_ids"]) {
                let evidence = &a["evidence"][text(id)];
                if let Some(quote) = evidence["text"].as_str() {
                    body.push_str(&format!("\n  > {} {quote}", clock(&evidence["start"])));
                }
            }
            body.push('\n');
        }
    }
    Ok(body)
}

#[derive(Clone, Copy)]
pub(super) enum Download {
    Transcript,
    Notes,
}
async fn transcript(State(s): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    download(s, id, Download::Transcript).await
}
async fn notes(State(s): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    download(s, id, Download::Notes).await
}
pub(super) async fn resolve_download(
    s: Shared,
    id: String,
    format: Download,
) -> Result<(std::fs::File, String), ApiError> {
    let root = s.data_directory.clone();
    let Json((file, name)) = database(s, move |db, o, _| {
        if o.is_empty() {
            return Err(UNAUTHORIZED_OWNER);
        }
        let l = db.get(o, Kind::Lesson, &id)?.ok_or(MISSING)?;
        let c = db
            .get(o, Kind::Course, text(&l["course_id"]))?
            .ok_or(MISSING)?;
        let title = format!("{} · {}", text(&c["name"]), text(&l["title"]));
        let (label, ext, body) = match format {
            Download::Transcript => (
                "课堂文本",
                "txt",
                render_transcript(&db.get(o, Kind::Material, &id)?.ok_or(MISSING)?)?,
            ),
            Download::Notes => (
                "学习笔记",
                "md",
                render_notes(&title, &db.get(o, Kind::Analysis, &id)?.ok_or(MISSING)?)?,
            ),
        };
        let name = format!("{}-{label}.{ext}", sanitize_filename(&title));
        let file = file_service::save_text(&root, db, o, &id, &name, &body)?;
        Ok((file, name))
    })
    .await?;
    Ok((file, name))
}
async fn download(s: Shared, id: String, format: Download) -> Result<Response, ApiError> {
    let (file, name) = resolve_download(s, id, format).await?;
    file_service::send(file, &name)
}
