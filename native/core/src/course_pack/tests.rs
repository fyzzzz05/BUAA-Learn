use super::*;
use crate::materials::PlatformQaPair;
use std::io::{Cursor, Read};

fn lesson(id: &str) -> LessonPackInput {
    LessonPackInput {
        lesson_id: id.into(),
        title: "第一章".into(),
        start_at: 1,
        has_recording: true,
        summary: Some(PlatformSummary {
            overview: Some("概述".into()),
            keywords: vec!["向量".into()],
            key_points: vec!["正交".into()],
            qa_pairs: vec![PlatformQaPair {
                question: "如何求解".into(),
                answer: "消元".into(),
            }],
        }),
        chapters: vec![PlatformChapter {
            start: 0.,
            end: 4.,
            title: "章节标题".into(),
            summary: "章节内容".into(),
        }],
        transcript: ["  原话 ", " ", "原话", "结束"]
            .iter()
            .enumerate()
            .map(|(i, t)| Segment {
                id: String::new(),
                text: t.to_string(),
                start: i as f64,
                end: i as f64 + 1.,
            })
            .collect(),
        slides: vec![Slide {
            id: "p1".into(),
            start: 1.,
            url: "https://school/x?token=secret".into(),
        }],
        slide_image_paths: vec![],
    }
}
fn input() -> CoursePackInput {
    CoursePackInput {
        course_id: "c".into(),
        course_name: "线性代数".into(),
        lessons: vec![lesson("a")],
        clues: [false, true]
            .map(|confirmed| CourseClue {
                confirmed,
                lesson_id: "a".into(),
                kind: "考试".into(),
                text: if confirmed {
                    "闭卷".into()
                } else {
                    "可能加试".into()
                },
                start: 1.,
                end: 3.,
            })
            .into(),
        ..Default::default()
    }
}
fn run(
    b: &CanonicalCoursePack,
    c: &SavedPackConfig,
    old: Option<&PackExportRecord>,
) -> (PackFiles, PackExportRecord) {
    let mut files = PackFiles::new();
    let record = export_course_pack(b, c, old, |f| {
        files = f;
        Ok(())
    })
    .unwrap();
    (files, record)
}
fn body(files: &PackFiles) -> String {
    files
        .iter()
        .filter(|(k, _)| k.starts_with("vol-"))
        .map(|(_, v)| std::str::from_utf8(v).unwrap())
        .collect()
}
#[test]
fn canonical_stable_and_private() {
    let mut i = input();
    i.lessons.push(lesson("b"));
    i.lessons.push(LessonPackInput {
        lesson_id: "z".into(),
        ..Default::default()
    });
    let a = build_course_pack(i.clone()).unwrap();
    i.lessons.reverse();
    i.lessons[2].slides[0].url = "changed".into();
    let b = build_course_pack(i).unwrap();
    assert_eq!(json(&a).unwrap(), json(&b).unwrap());
    assert!(!String::from_utf8(json(&a).unwrap())
        .unwrap()
        .contains("secret"));
    assert_eq!(a.lessons[0].lesson_uid, "c:z");
    let l = &a.lessons[1];
    assert_eq!(l.lesson_uid, "c:a");
    assert_eq!(l.content_hash.len(), 64);
    assert_eq!(l.lesson.transcript.len(), 2);
    assert_eq!(l.lesson.transcript[1].id, "s1");
    assert_eq!(l.lesson.transcript[1].start, 3.);
    for format in [PackFormat::Txt, PackFormat::Markdown, PackFormat::Zip] {
        let c = SavedPackConfig {
            format,
            ..Default::default()
        };
        assert_eq!(run(&a, &c, None), run(&b, &c, None));
    }
}
#[test]
fn rejects_sensitive_text_and_invalid_ids() {
    for text in [
        "Cookie: abc",
        "Bearer abc",
        "/Users/me/secret",
        "C:\\Users\\me",
        "token=abc",
    ] {
        let mut i = input();
        i.lessons[0].title = text.into();
        assert!(matches!(build_course_pack(i), Err(PackError::Sensitive)));
    }
    let mut i = input();
    i.lessons.push(lesson("a"));
    assert!(matches!(build_course_pack(i), Err(PackError::Invalid)));
}
#[test]
fn inventory() {
    let mut i = input();
    i.lessons.extend([
        LessonPackInput {
            lesson_id: "b".into(),
            start_at: 1,
            ..Default::default()
        },
        LessonPackInput {
            summary: None,
            ..lesson("c")
        },
        LessonPackInput {
            slides: vec![],
            ..lesson("d")
        },
    ]);
    let b = build_course_pack(i).unwrap();
    assert!(b.lessons[0].missing.is_empty());
    assert_eq!(b.lessons[1].missing.len(), 4);
    assert_eq!(b.lessons[2].missing, [MissingItem::NoPlatformSummary]);
    assert_eq!(b.lessons[3].missing, [MissingItem::NoSlides]);
    let f = run(&b, &Default::default(), None).0;
    for (name, words) in [
        (
            "00-课程索引.md",
            ["无录播", "无转写", "无平台摘要", "无课件"],
        ),
        (
            "manifest.json",
            [
                "no_recording",
                "no_transcript",
                "no_platform_summary",
                "no_slides",
            ],
        ),
    ] {
        for word in words {
            assert!(std::str::from_utf8(&f[name]).unwrap().contains(word))
        }
    }
}
#[test]
fn presets() {
    let mut i = input();
    i.lessons.push(lesson("b"));
    let b = build_course_pack(i).unwrap();
    let render = |preset| {
        body(
            &run(
                &b,
                &SavedPackConfig {
                    preset,
                    ..Default::default()
                },
                None,
            )
            .0,
        )
    };
    let light = render(PackPreset::Light);
    for w in ["概述", "向量", "正交", "如何求解", "消元", "章节标题"] {
        assert!(light.contains(w))
    }
    for w in ["原话", "闭卷", "p1"] {
        assert!(!light.contains(w))
    }
    let exam = render(PackPreset::ExamReview);
    for w in [
        "[00:00:00–00:00:01] s0 原话",
        "已确认",
        "待核对",
        "可能加试",
        "闭卷",
    ] {
        assert!(exam.contains(w))
    }
    assert!(!exam.contains("p1"));
    let custom = render(PackPreset::Custom(CustomPackOptions {
        lesson_ids: vec!["b".into()],
        include_transcript: true,
        ..Default::default()
    }));
    assert!(custom.contains("c:b") && custom.contains("原话"));
    for w in ["c:a", "概述", "章节标题", "闭卷", "p1"] {
        assert!(!custom.contains(w))
    }
}
#[test]
fn bounded_utf8() {
    let b = build_course_pack(input()).unwrap();
    let mut c = SavedPackConfig {
        max_volume_bytes: 120,
        ..Default::default()
    };
    let f = run(&b, &c, None).0;
    let parts = f
        .iter()
        .filter(|(k, _)| k.starts_with("vol-"))
        .collect::<Vec<_>>();
    assert!(parts.len() > 1);
    for (_, v) in parts {
        assert!(v.len() <= 120 && std::str::from_utf8(v).unwrap().starts_with("# 课次 c:a"))
    }
    for line in body(&run(&b, &Default::default(), None).0)
        .lines()
        .filter(|l| !l.is_empty())
    {
        assert!(body(&f).lines().any(|x| x == line))
    }
    c.max_volume_bytes = 32;
    assert!(matches!(
        export_course_pack(&b, &c, None, |_| panic!()),
        Err(PackError::TooLong)
    ));
}
#[test]
fn zip_roundtrip() {
    assert_eq!(sanitize_filename(" .课/程\\:*?\"<>|\n. "), "课程");
    assert_eq!(sanitize_filename("CON"), "_CON");
    assert_eq!(sanitize_filename(&"课".repeat(60)).len(), 120);
    let b = build_course_pack(input()).unwrap();
    let expected = run(&b, &Default::default(), None).0;
    let zip = run(
        &b,
        &SavedPackConfig {
            format: PackFormat::Zip,
            ..Default::default()
        },
        None,
    )
    .0;
    let mut z = zip::ZipArchive::new(Cursor::new(&zip["线性代数.zip"])).unwrap();
    assert_eq!(z.len(), expected.len());
    for idx in 0..z.len() {
        let mut entry = z.by_index(idx).unwrap();
        let mut bytes = vec![];
        entry.read_to_end(&mut bytes).unwrap();
        assert_eq!(expected[entry.name()], bytes);
    }
    assert_eq!(
        expected["99-复习提示词模板.md"],
        render_review_prompts().as_bytes()
    );
    assert_eq!(render_review_prompts().matches("课次与时间戳").count(), 4);
}
#[test]
fn full_pdf() {
    let path = std::env::temp_dir().join(format!("buaa-test-pack-{}.png", std::process::id()));
    image::RgbImage::new(64, 64).save(&path).unwrap();
    let mut i = input();
    let l = &mut i.lessons[0];
    l.slides.push(Slide {
        id: "p2".into(),
        start: 6.,
        url: String::new(),
    });
    l.slide_image_paths = vec![path.clone(); 2];
    let b = build_course_pack(i).unwrap();
    let mut c = SavedPackConfig {
        preset: PackPreset::Full,
        ..Default::default()
    };
    let files = run(&b, &c, None).0;
    assert!(body(&files).contains("课件 [00:00:06] p2"));
    c.format = PackFormat::Pdf;
    let pdf = run(&b, &c, None).0;
    std::fs::remove_file(path).unwrap();
    assert_eq!(pdf.len(), 1);
    assert_eq!(pdf["线性代数-课件.pdf"], files["线性代数-课件.pdf"]);
    assert!(String::from_utf8_lossy(&pdf["线性代数-课件.pdf"]).contains("/Count 1 "));
}
#[test]
fn split_by_lesson_exports_per_lesson_pdfs() {
    let p1 = std::env::temp_dir().join(format!("buaa-split-pdf-1-{}.jpg", std::process::id()));
    let p2 = std::env::temp_dir().join(format!("buaa-split-pdf-2-{}.jpg", std::process::id()));
    image::RgbImage::from_pixel(64, 64, image::Rgb([10, 20, 30]))
        .save(&p1)
        .unwrap();
    image::RgbImage::from_pixel(64, 64, image::Rgb([200, 180, 160]))
        .save(&p2)
        .unwrap();
    let mut i = input();
    i.lessons[0].title = "第一讲".into();
    i.lessons[0].slide_image_paths = vec![p1.clone()];
    let mut l2 = lesson("b");
    l2.title = "第二讲".into();
    l2.start_at = 2;
    l2.slide_image_paths = vec![p2.clone()];
    i.lessons.push(l2);
    let b = build_course_pack(i).unwrap();
    let c = SavedPackConfig {
        preset: PackPreset::Full,
        format: PackFormat::Markdown,
        split_by_lesson: true,
        ..Default::default()
    };
    let files = run(&b, &c, None).0;
    let events = std::sync::Mutex::new(Vec::new());
    let zip_config = SavedPackConfig {
        format: PackFormat::Zip,
        ..c
    };
    export_course_pack_in_with_progress(
        &b,
        &zip_config,
        None,
        &std::env::temp_dir(),
        |event| {
            events.lock().unwrap().push(match event {
                PackProgress::Pdf { done, total } => (done, total),
                PackProgress::Packaging => (0, 0),
            })
        },
        |files| {
            let mut archive =
                zip::ZipArchive::new(std::io::Cursor::new(files.values().next().unwrap())).unwrap();
            for i in 0..archive.len() {
                let entry = archive.by_index(i).unwrap();
                assert_eq!(
                    entry.compression(),
                    if entry.name().ends_with(".pdf") {
                        zip::CompressionMethod::Stored
                    } else {
                        zip::CompressionMethod::Deflated
                    }
                );
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(events.into_inner().unwrap(), [(1, 2), (2, 2), (0, 0)]);
    let _ = std::fs::remove_file(p1);
    let _ = std::fs::remove_file(p2);
    assert!(files.contains_key("01-第一讲.md"));
    assert!(files.contains_key("02-第二讲.md"));
    assert!(files.contains_key("01-第一讲-课件.pdf"));
    assert!(files.contains_key("02-第二讲-课件.pdf"));
    assert!(!files.contains_key("线性代数-课件.pdf"));
    assert!(String::from_utf8_lossy(&files["01-第一讲-课件.pdf"]).contains("/Filter /DCTDecode"));
}
#[test]
fn incremental_commit() {
    let mut i = input();
    let mut c = SavedPackConfig::default();
    let old = run(&build_course_pack(i.clone()).unwrap(), &c, None).1;
    i.lessons[0].transcript[0].text = "修改".into();
    i.lessons.extend([lesson("b"), lesson("c")]);
    let b = build_course_pack(i).unwrap();
    let d = diff_course_pack(&b, Some(&old));
    assert_eq!(d.new_lessons, ["b", "c"]);
    assert_eq!(d.updated_lessons, ["a"]);
    c.mode = IncrementalMode::NewLessonsOnly;
    let (f, partial) = run(&b, &c, Some(&old));
    assert!(!body(&f).contains("修改"));
    assert_eq!(body(&f).matches("# 课次").count(), 2);
    assert_eq!(diff_course_pack(&b, Some(&partial)).updated_lessons, ["a"]);
    c.mode = IncrementalMode::NewAndUpdated;
    assert!(
        export_course_pack(&b, &c, Some(&old), |_| Err(io::Error::other("disk full"))).is_err()
    );
    assert_eq!(diff_course_pack(&b, Some(&old)), d);
    let (f, done) = run(&b, &c, Some(&old));
    assert!(body(&f).contains("修改"));
    assert_eq!(body(&f).matches("# 课次").count(), 3);
    let d = diff_course_pack(&b, Some(&done));
    assert!(d.new_lessons.is_empty() && d.updated_lessons.is_empty());
    assert_eq!(d.unchanged_lessons.len(), 3);
    assert_eq!(
        export_course_pack(&b, &c, Some(&done), |_| panic!()).unwrap(),
        done
    );
    assert_eq!(
        serde_json::from_slice::<PackExportRecord>(&json(&done).unwrap()).unwrap(),
        done
    );
}

#[test]
fn partial_cache_preserves_alignment_and_revalidates_at_export() {
    let path = std::env::temp_dir().join(format!("partial-{}.png", std::process::id()));
    let missing = path.with_extension("missing");
    image::RgbImage::new(64, 64).save(&path).unwrap();
    let mut i = input();
    let l = &mut i.lessons[0];
    l.slides.push(Slide {
        id: "p2".into(),
        start: 6.,
        url: String::new(),
    });
    l.slide_image_paths = vec![missing.clone(), path.clone()];
    let cache = SlideHashCache::default();
    let b = cache.build(i.clone()).unwrap();
    assert_eq!(b.lessons[0].image_hashes[0], "");
    assert_eq!(b.lessons[0].missing, [MissingItem::PartialSlideImages]);
    let cfg = SavedPackConfig {
        preset: PackPreset::Full,
        format: PackFormat::Pdf,
        split_by_lesson: true,
        ..Default::default()
    };
    let (files, record) = run(&b, &cfg, None);
    assert!(files.values().next().unwrap().starts_with(b"%PDF"));
    assert_eq!(
        cache.build(i.clone()).unwrap().lessons[0].content_hash,
        b.lessons[0].content_hash
    );
    std::fs::copy(&path, &missing).unwrap();
    let complete = cache.build(i.clone()).unwrap();
    assert_eq!(
        diff_course_pack(&complete, Some(&record))
            .updated_lessons
            .len(),
        1
    );
    assert_eq!(
        complete.lessons[0].content_hash,
        build_course_pack(i.clone()).unwrap().lessons[0].content_hash
    );
    std::fs::write(&path, b"changed").unwrap();
    assert_ne!(
        cache.build(i).unwrap().lessons[0].content_hash,
        complete.lessons[0].content_hash
    );
    assert!(matches!(
        export_course_pack(&b, &cfg, None, |_| panic!()),
        Err(PackError::Image)
    ));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(missing).unwrap();
}

#[test]
fn parallel_slide_hashes_match_serial_pack() {
    let mut i = input();
    let l = &mut i.lessons[0];
    l.slides = vec![l.slides[0].clone(); 24];
    for n in 0..24 {
        let path = std::env::temp_dir().join(format!("parallel-{}-{n}.png", std::process::id()));
        image::RgbImage::new(n + 1, 8).save(&path).unwrap();
        l.slide_image_paths.push(path);
    }
    let expected = build_course_pack(i.clone()).unwrap();
    let actual = SlideHashCache::default().build(i.clone()).unwrap();
    assert_eq!(
        serde_json::to_vec(&expected).unwrap(),
        serde_json::to_vec(&actual).unwrap()
    );
    for path in &i.lessons[0].slide_image_paths {
        std::fs::remove_file(path).unwrap();
    }
}
