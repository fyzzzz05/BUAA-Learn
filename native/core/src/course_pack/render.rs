use super::*;
use std::{
    fs,
    io::{Cursor, Write},
    sync::atomic::{AtomicU64, Ordering},
};
use zip::{write::SimpleFileOptions, ZipWriter};

pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::new();
    for c in name
        .trim_matches([' ', '.'])
        .chars()
        .filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c))
    {
        if out.len() + c.len_utf8() > 120 {
            break;
        }
        out.push(c)
    }
    let name = out.trim_matches([' ', '.']);
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    if name.is_empty() {
        "课程".into()
    } else if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|n| matches!(n.parse::<u8>(), Ok(1..=9)))
        })
    {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}
pub fn render_review_prompts() -> String {
    [
        "梳理整门课脉络，按先修关系串联各章概念，指出跨课次联系。",
        "排查期末重点与易错点，区分老师明确强调的内容和你的推断，给出纠错例子。",
        "逐条引用老师原话核对作业和考试要求，列出截止时间、范围和提交方式，将已确认与待核对分开。",
        "围绕各章核心概念出十道自测题，先列题目，再附参考答案和逐题解析。",
    ]
    .map(|q| {
        format!(
            "{q}仅基于资料包作答，每项结论标注课次与时间戳，缺少依据或时间戳时明确说明，不要编造。"
        )
    })
    .join("\n\n")
}
fn stamp(seconds: f64) -> String {
    let s = seconds as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}
fn range(a: f64, b: f64) -> String {
    format!("[{}–{}]", stamp(a), stamp(b))
}
pub(super) fn options(p: &PackPreset) -> CustomPackOptions {
    if let PackPreset::Custom(o) = p {
        return o.clone();
    }
    CustomPackOptions {
        lesson_ids: vec![],
        include_summary: true,
        include_chapters: true,
        include_transcript: *p != PackPreset::Light,
        include_clues: *p != PackPreset::Light,
        include_slides_pdf: *p == PackPreset::Full,
    }
}
fn paragraphs(l: &CanonicalLesson, o: &CustomPackOptions, md: bool) -> Vec<String> {
    let lesson = &l.lesson;
    let heading = if md { "## " } else { "" };
    let mut lines = Vec::new();
    if o.include_summary {
        if let Some(s) = &lesson.summary {
            if let Some(t) = &s.overview {
                lines.push(format!("{heading}知学概览\n{t}"))
            }
            if !s.keywords.is_empty() {
                lines.push(format!("关键词：{}", s.keywords.join("、")))
            }
            for k in &s.key_points {
                lines.push(format!("要点：{k}"))
            }
            for q in &s.qa_pairs {
                lines.push(format!("问：{}\n答：{}", q.question, q.answer))
            }
        }
    }
    if o.include_chapters {
        for c in &lesson.chapters {
            lines.push(format!(
                "{heading}章节 {} {}\n{}",
                range(c.start, c.end),
                c.title,
                c.summary
            ))
        }
    }
    if o.include_transcript {
        for s in &lesson.transcript {
            lines.push(format!("{} {} {}", range(s.start, s.end), s.id, s.text))
        }
    }
    if o.include_clues {
        for confirmed in [true, false] {
            let status = if confirmed { "已确认" } else { "待核对" };
            for c in l.clues.iter().filter(|c| c.confirmed == confirmed) {
                lines.push(format!(
                    "{heading}作业与考试线索 · {status}\n{} {}：{}",
                    range(c.start, c.end),
                    c.kind,
                    c.text
                ))
            }
        }
    }
    if o.include_slides_pdf {
        for s in &lesson.slides {
            lines.push(format!("课件 [{}] {}", stamp(s.start), s.id))
        }
    }
    lines
}
// Keep each source paragraph intact. Repeat the lesson heading on continuation.
fn volumes(
    selected: &[&CanonicalLesson],
    o: &CustomPackOptions,
    md: bool,
    limit: usize,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut current = String::new();
    for l in selected {
        let header = format!(
            "{}课次 {} {}\n\n",
            if md { "# " } else { "" },
            l.lesson_uid,
            l.lesson.title
        );
        let chunks = paragraphs(l, o, md);
        let size = header.len() + chunks.iter().map(|p| p.len() + 2).sum::<usize>();
        if header.len() > limit {
            return Err(PackError::TooLong);
        }
        if !current.is_empty() && current.len() + size > limit {
            out.push(std::mem::take(&mut current))
        }
        current.push_str(&header);
        for p in chunks {
            if header.len() + p.len() + 2 > limit {
                return Err(PackError::TooLong);
            }
            if current.len() + p.len() + 2 > limit {
                out.push(std::mem::replace(&mut current, header.clone()))
            }
            current.push_str(&p);
            current.push_str("\n\n");
        }
    }
    if !current.is_empty() {
        out.push(current)
    }
    Ok(out)
}
fn pdf(selected: &[&CanonicalLesson], cache_dir: &std::path::Path) -> Result<Vec<u8>> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let dir = cache_dir.join(format!(
        "buaa-pack-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).map_err(|_| PackError::Pdf)?;
    let path = dir.join("slides.pdf");
    let result = (|| {
        let snapshot = hash(&json(
            &selected.iter().map(|l| &l.content_hash).collect::<Vec<_>>(),
        )?);
        let mut pdf =
            crate::slide_pdf::SlidePdf::create(&path, &snapshot).map_err(|_| PackError::Pdf)?;
        for l in selected {
            for ((slide, p), expected) in l
                .lesson
                .slides
                .iter()
                .zip(&l.lesson.slide_image_paths)
                .zip(&l.image_hashes)
            {
                if expected.is_empty() {
                    continue;
                }
                let bytes = read_image(p)?;
                if hash(&bytes) != *expected {
                    return Err(PackError::Image);
                }
                pdf.add(&bytes, slide.start as u64)
                    .map_err(|_| PackError::Pdf)?;
            }
        }
        pdf.finish().map_err(|_| PackError::Pdf)?;
        drop(pdf);
        fs::read(&path).map_err(|_| PackError::Pdf)
    })();
    let _ = fs::remove_file(path);
    let _ = fs::remove_dir(dir);
    result
}
pub fn pack_compression(name: &str) -> zip::CompressionMethod {
    if name.ends_with(".pdf") {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    }
}
fn archive(files: PackFiles) -> Result<Vec<u8>> {
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        z.start_file(
            &name,
            SimpleFileOptions::default().compression_method(pack_compression(&name)),
        )
        .map_err(|_| PackError::Zip)?;
        z.write_all(&bytes).map_err(|_| PackError::Zip)?;
    }
    Ok(z.finish().map_err(|_| PackError::Zip)?.into_inner())
}
pub(super) fn files(
    b: &CanonicalCoursePack,
    c: &SavedPackConfig,
    selected: &[&CanonicalLesson],
    cache_dir: &std::path::Path,
    progress: &(impl Fn(PackProgress) + Sync),
) -> Result<PackFiles> {
    let o = options(&c.preset);
    let mut files = PackFiles::new();
    let name = sanitize_filename(&b.course_name);
    if o.include_slides_pdf || c.format == PackFormat::Pdf {
        if c.split_by_lesson {
            let targets: Vec<(usize, &CanonicalLesson)> = selected
                .iter()
                .enumerate()
                .filter(|(_, l)| !l.image_hashes.is_empty())
                .map(|(i, l)| (i, *l))
                .collect();
            if !targets.is_empty() {
                let next = std::sync::atomic::AtomicUsize::new(0);
                let workers = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4)
                    .clamp(1, 6)
                    .min(targets.len());
                let results = std::sync::Mutex::new(Vec::<Result<(String, Vec<u8>)>>::new());
                std::thread::scope(|scope| {
                    for _ in 0..workers {
                        scope.spawn(|| loop {
                            let idx = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&(i, lesson)) = targets.get(idx) else {
                                break;
                            };
                            let title_part = sanitize_filename(&lesson.lesson.title);
                            let filename = format!("{:02}-{title_part}-课件.pdf", i + 1);
                            let item = pdf(&[lesson], cache_dir).map(|bytes| (filename, bytes));
                            let mut completed = results.lock().unwrap();
                            completed.push(item);
                            if completed.iter().all(Result::is_ok) {
                                progress(PackProgress::Pdf {
                                    done: completed.len(),
                                    total: targets.len(),
                                })
                            }
                        });
                    }
                });
                for item in results.into_inner().unwrap() {
                    let (filename, bytes) = item?;
                    files.insert(filename, bytes);
                }
            }
        } else if selected.iter().any(|l| !l.image_hashes.is_empty()) {
            files.insert(format!("{name}-课件.pdf"), pdf(selected, cache_dir)?);
        }
    }
    progress(PackProgress::Packaging);
    if c.format == PackFormat::Pdf {
        return if files.is_empty() {
            Err(PackError::NoSlides)
        } else {
            Ok(files)
        };
    }
    let md = c.format != PackFormat::Txt;
    let ext = if md { "md" } else { "txt" };
    let mut index = format!(
        "{}{}\n\n{} · {} · {}\n\n",
        if md { "# " } else { "" },
        b.course_name,
        b.course_id,
        b.semester,
        b.teachers
    );
    let mut gaps = String::new();
    let mut manifest = Vec::new();
    for l in &b.lessons {
        let mut labels = l
            .missing
            .iter()
            .map(|m| match m {
                MissingItem::NoRecording => "无录播",
                MissingItem::NoTranscript => "无转写",
                MissingItem::NoPlatformSummary => "无平台摘要",
                MissingItem::PartialSlideImages => "部分本地课件图片缺失",
                MissingItem::NoSlides => "无课件",
            })
            .collect::<Vec<_>>();
        if o.include_slides_pdf && !l.lesson.slides.is_empty() && l.image_hashes.is_empty() {
            labels.push("无本地课件图片")
        }
        let included = selected.iter().any(|s| s.lesson_uid == l.lesson_uid);
        let line = format!(
            "- {} {} · {} · {}\n",
            l.lesson_uid,
            l.lesson.title,
            if included {
                "本次导出"
            } else {
                "本次未选"
            },
            if labels.is_empty() {
                "材料齐全".into()
            } else {
                labels.join("、")
            }
        );
        index.push_str(&line);
        if !labels.is_empty() {
            gaps.push_str(&line)
        }
        manifest.push(serde_json::json!({"lesson_id":l.lesson.lesson_id,"lesson_uid":l.lesson_uid,"content_hash":l.content_hash,"start_at":l.lesson.start_at,"missing":l.missing,"included":included,"local_images":l.image_hashes.iter().filter(|h|!h.is_empty()).count()}));
    }
    if gaps.is_empty() {
        gaps.push_str("无缺失材料\n")
    }
    if c.split_by_lesson {
        for (i, l) in selected.iter().enumerate() {
            let mut body = format!(
                "{}课次 {} {}\n\n",
                if md { "# " } else { "" },
                l.lesson_uid,
                l.lesson.title
            );
            for p in paragraphs(l, &o, md) {
                body.push_str(&p);
                body.push_str("\n\n");
            }
            let title_part = sanitize_filename(&l.lesson.title);
            files.insert(
                format!("{:02}-{title_part}.{ext}", i + 1),
                body.into_bytes(),
            );
        }
        files.insert(format!("00-课程索引.{ext}"), index.into_bytes());
        files.insert(format!("98-缺失材料.{ext}"), gaps.into_bytes());
    } else {
        let parts = volumes(selected, &o, md, c.max_volume_bytes)?;
        for (i, part) in parts.into_iter().enumerate() {
            files.insert(format!("vol-{:02}-{name}.{ext}", i + 1), part.into_bytes());
        }
        files.insert(format!("00-课程索引.{ext}"), index.into_bytes());
        files.insert(format!("98-缺失材料.{ext}"), gaps.into_bytes());
        files.insert(
            format!("99-复习提示词模板.{ext}"),
            render_review_prompts().into_bytes(),
        );
    }
    files.insert("manifest.json".into(),json(&serde_json::json!({"schema_version":b.schema_version,"course_id":b.course_id,"lessons":manifest}))?);
    if c.format == PackFormat::Zip {
        return Ok(BTreeMap::from([(format!("{name}.zip"), archive(files)?)]));
    }
    Ok(files)
}
