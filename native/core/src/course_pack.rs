//! Offline course exports. Callers supply trusted local slide files separately
//! from platform data and publish a complete set before persisting its record.
use crate::materials::{PlatformChapter, PlatformSummary, Segment, Slide};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io,
    path::{Path, PathBuf},
};

mod render;
pub use render::{pack_compression, render_review_prompts, sanitize_filename};
#[cfg(test)]
mod tests;

pub const PACK_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_MAX_VOLUME_BYTES: usize = 400_000;

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("课次标识、时间或课件对应关系无效")]
    Invalid,
    #[error("材料可能包含凭据或本地路径，请先脱敏")]
    Sensitive,
    #[error("单段内容超过分卷上限，请调大上限")]
    TooLong,
    #[error("没有可导出的本地课件")]
    NoSlides,
    #[error("课件读取失败或内容已变更")]
    Image,
    #[error("无法生成课件 PDF")]
    Pdf,
    #[error("无法生成压缩包")]
    Zip,
    #[error("资料包发布失败")]
    Publish(#[from] io::Error),
}
type Result<T> = std::result::Result<T, PackError>;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CoursePackInput {
    pub course_id: String,
    pub course_name: String,
    pub semester: String,
    pub teachers: String,
    pub lessons: Vec<LessonPackInput>,
    pub clues: Vec<CourseClue>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LessonPackInput {
    pub lesson_id: String,
    pub title: String,
    pub start_at: i64,
    pub has_recording: bool,
    pub summary: Option<PlatformSummary>,
    pub chapters: Vec<PlatformChapter>,
    pub transcript: Vec<Segment>,
    pub slides: Vec<Slide>,
    /// Aligned to slides by index. Never load filesystem paths from JSON.
    #[serde(skip)]
    pub slide_image_paths: Vec<PathBuf>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CourseClue {
    pub confirmed: bool,
    pub kind: String,
    pub text: String,
    pub lesson_id: String,
    pub start: f64,
    pub end: f64,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MissingItem {
    NoRecording,
    NoTranscript,
    NoPlatformSummary,
    NoSlides,
    PartialSlideImages,
}

#[derive(Serialize)]
pub struct CanonicalCoursePack {
    pub schema_version: u32,
    pub course_id: String,
    pub course_name: String,
    pub semester: String,
    pub teachers: String,
    pub lessons: Vec<CanonicalLesson>,
}
#[derive(Serialize)]
pub struct CanonicalLesson {
    pub lesson_uid: String,
    pub content_hash: String,
    pub missing: Vec<MissingItem>,
    #[serde(flatten)]
    pub lesson: LessonPackInput,
    pub clues: Vec<CourseClue>,
    image_hashes: Vec<String>,
}
impl CanonicalLesson {
    /// The index and missing-material notices alone are not lesson content.
    pub fn has_export_content(&self, options: &CustomPackOptions, format: PackFormat) -> bool {
        if format == PackFormat::Pdf {
            return !self.image_hashes.is_empty();
        }
        (options.include_summary
            && self
                .lesson
                .summary
                .as_ref()
                .is_some_and(|s| s != &Default::default()))
            || (options.include_chapters && !self.lesson.chapters.is_empty())
            || (options.include_transcript && !self.lesson.transcript.is_empty())
            || (options.include_clues && !self.clues.is_empty())
            || (options.include_slides_pdf && !self.image_hashes.is_empty())
    }
}

impl PackPreset {
    pub fn options(&self) -> CustomPackOptions {
        render::options(self)
    }
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn json(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| PackError::Invalid)
}
fn read_image(path: &PathBuf) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| PackError::Image)?;
    let meta = file.metadata().map_err(|_| PackError::Image)?;
    if !meta.is_file() || meta.len() > crate::slide_image::MAX_BYTES as u64 {
        return Err(PackError::Image);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(meta.len() + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PackError::Image)?;
    if bytes.len() as u64 != meta.len() {
        return Err(PackError::Image);
    }
    Ok(bytes)
}
fn valid(start: f64, end: f64) -> bool {
    start >= 0. && start <= end && end.is_finite()
}
// Fail closed on recognizable secrets in free text. URLs are removed at source.
fn check_text(value: &serde_json::Value) -> Result<()> {
    match value {
        serde_json::Value::String(s) => {
            let lower = s.to_ascii_lowercase();
            let compact = lower.replace([' ', '\t', '"', '\''], "");
            if lower
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                .any(|w| w.starts_with("sk-") || w.starts_with("ghp-"))
                || [
                    "cookie",
                    "authorization",
                    "token",
                    "password",
                    "passwd",
                    "secret",
                    "sessionid",
                    "apikey",
                    "api_key",
                    "api-key",
                    "credential",
                ]
                .iter()
                .any(|k| compact.contains(&format!("{k}=")) || compact.contains(&format!("{k}:")))
            {
                return Err(PackError::Sensitive);
            }
            if [
                "bearer ",
                "ghp_",
                "github_pat_",
                "eyjhbgcioi",
                "~/",
                "/etc/",
                "/root/",
                "file:",
                "/users/",
                "/home/",
                "/private/",
                "/tmp/",
                "/var/",
                "/storage/",
                "/data/",
                "/sdcard/",
                ":\\",
                ":/",
                "\\\\",
                "-----begin private key",
            ]
            .iter()
            .any(|k| lower.contains(k))
            {
                return Err(PackError::Sensitive);
            }
        }
        serde_json::Value::Array(a) => {
            for v in a {
                check_text(v)?
            }
        }
        serde_json::Value::Object(o) => {
            for v in o.values() {
                check_text(v)?
            }
        }
        _ => {}
    }
    Ok(())
}
#[derive(Default, Serialize, Deserialize)]
pub struct SlideHashCache {
    entries: std::sync::Mutex<BTreeMap<PathBuf, (FileStamp, String)>>,
    #[serde(skip)]
    dirty: std::sync::atomic::AtomicBool,
}

#[derive(PartialEq, Serialize, Deserialize)]
struct FileStamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}
fn stamp(path: &Path) -> io::Result<FileStamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let m = path.symlink_metadata()?;
    if !m.is_file() || m.len() > crate::slide_image::MAX_BYTES as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(FileStamp {
        len: m.len(),
        modified: m.modified()?,
        #[cfg(unix)]
        identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
    })
}
impl SlideHashCache {
    fn digest(&self, path: &PathBuf) -> Result<String> {
        let before = match stamp(path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
            Err(_) => return Err(PackError::Image),
        };
        if let Some((metadata, digest)) = self.entries.lock().unwrap().get(path) {
            if *metadata == before
                && digest.len() == 64
                && digest.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Ok(digest.clone());
            }
        }
        let digest = hash(&read_image(path)?);
        if stamp(path).ok().as_ref() != Some(&before) {
            return Err(PackError::Image);
        }
        let mut cache = self.entries.lock().unwrap();
        if cache.len() >= 32768 {
            cache.clear()
        }
        cache.insert(path.clone(), (before, digest.clone()));
        self.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(digest)
    }
    pub fn is_dirty(&self) -> bool {
        self.dirty.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn mark_saved(&mut self) {
        *self.dirty.get_mut() = false;
    }
    /// Missing cache files retain their slide index. PDF rendering always verifies bytes.
    pub fn build(&self, input: CoursePackInput) -> Result<CanonicalCoursePack> {
        let paths: Vec<_> = input
            .lessons
            .iter()
            .flat_map(|l| &l.slide_image_paths)
            .collect();
        if paths.len() < 12 {
            return build(input, |path| self.digest(path));
        }
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(6);
        // Resolve files independently. Only the serial builder determines slide order.
        let hashes = std::thread::scope(|scope| {
            let jobs: Vec<_> = paths
                .chunks(paths.len().div_ceil(workers))
                .map(|chunk| {
                    scope.spawn(|| {
                        chunk
                            .iter()
                            .map(|path| Ok(((*path).clone(), self.digest(path)?)))
                            .collect::<Result<Vec<_>>>()
                    })
                })
                .collect();
            let mut hashes = BTreeMap::new();
            for job in jobs {
                hashes.extend(job.join().map_err(|_| PackError::Image)??);
            }
            Ok::<_, PackError>(hashes)
        })?;
        build(input, |path| {
            hashes.get(path).cloned().ok_or(PackError::Image)
        })
    }
}

pub fn build_course_pack(input: CoursePackInput) -> Result<CanonicalCoursePack> {
    build(input, |p| Ok(hash(&read_image(p)?)))
}
fn build(
    mut input: CoursePackInput,
    digest: impl Fn(&PathBuf) -> Result<String>,
) -> Result<CanonicalCoursePack> {
    if input.course_id.trim().is_empty() {
        return Err(PackError::Invalid);
    }
    input
        .lessons
        .sort_by(|a, b| (a.start_at, &a.lesson_id).cmp(&(b.start_at, &b.lesson_id)));
    let mut by_id = BTreeMap::<String, Vec<CourseClue>>::new();
    for clue in input.clues {
        if !valid(clue.start, clue.end) {
            return Err(PackError::Invalid);
        }
        by_id.entry(clue.lesson_id.clone()).or_default().push(clue);
    }
    let mut seen = HashSet::new();
    let mut lessons = Vec::new();
    for mut lesson in input.lessons {
        if lesson.lesson_id.trim().is_empty()
            || !seen.insert(lesson.lesson_id.clone())
            || lesson.chapters.iter().any(|c| !valid(c.start, c.end))
            || lesson.slides.iter().any(|s| !valid(s.start, s.start))
            || (!lesson.slide_image_paths.is_empty()
                && lesson.slide_image_paths.len() != lesson.slides.len())
        {
            return Err(PackError::Invalid);
        }
        let mut clean = Vec::<Segment>::new();
        for mut s in lesson.transcript {
            s.text = s.text.trim().to_owned();
            if s.text.is_empty() || clean.last().is_some_and(|prev| prev.text == s.text) {
                continue;
            }
            if !valid(s.start, s.end) {
                return Err(PackError::Invalid);
            }
            s.id = format!("s{}", clean.len());
            clean.push(s);
        }
        lesson.transcript = clean;
        for slide in &mut lesson.slides {
            slide.url.clear()
        }
        if lesson.summary == Some(PlatformSummary::default()) {
            lesson.summary = None
        }
        let mut missing = Vec::new();
        if !lesson.has_recording {
            missing.push(MissingItem::NoRecording)
        }
        if lesson.transcript.is_empty() {
            missing.push(MissingItem::NoTranscript)
        }
        if lesson.summary.is_none() {
            missing.push(MissingItem::NoPlatformSummary)
        }
        if lesson.slides.is_empty() {
            missing.push(MissingItem::NoSlides)
        }
        let clues = by_id.remove(&lesson.lesson_id).unwrap_or_default();
        let mut image_hashes = lesson
            .slide_image_paths
            .iter()
            .map(&digest)
            .collect::<Result<Vec<_>>>()?;
        // Preserve the previous empty-cache snapshot and all complete snapshots.
        if image_hashes.iter().all(String::is_empty) {
            image_hashes.clear();
            lesson.slide_image_paths.clear();
        }
        if image_hashes.iter().any(String::is_empty) {
            missing.push(MissingItem::PartialSlideImages);
        }
        let content_hash = hash(&json(&(
            PACK_SCHEMA_VERSION,
            &lesson,
            &clues,
            &image_hashes,
        ))?);
        lessons.push(CanonicalLesson {
            lesson_uid: format!("{}:{}", input.course_id, lesson.lesson_id),
            lesson,
            clues,
            missing,
            content_hash,
            image_hashes,
        });
    }
    if !by_id.is_empty() {
        return Err(PackError::Invalid);
    }
    let bundle = CanonicalCoursePack {
        schema_version: PACK_SCHEMA_VERSION,
        course_id: input.course_id,
        course_name: input.course_name,
        semester: input.semester,
        teachers: input.teachers,
        lessons,
    };
    check_text(&serde_json::to_value(&bundle).map_err(|_| PackError::Invalid)?)?;
    Ok(bundle)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CustomPackOptions {
    pub lesson_ids: Vec<String>,
    pub include_summary: bool,
    pub include_chapters: bool,
    pub include_transcript: bool,
    pub include_clues: bool,
    pub include_slides_pdf: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PackPreset {
    Light,
    ExamReview,
    Full,
    Custom(CustomPackOptions),
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PackFormat {
    Markdown,
    Txt,
    Pdf,
    Zip,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum IncrementalMode {
    Full,
    NewLessonsOnly,
    NewAndUpdated,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SavedPackConfig {
    pub preset: PackPreset,
    pub format: PackFormat,
    pub max_volume_bytes: usize,
    pub mode: IncrementalMode,
    pub split_by_lesson: bool,
}
impl Default for SavedPackConfig {
    fn default() -> Self {
        Self {
            preset: PackPreset::ExamReview,
            format: PackFormat::Markdown,
            max_volume_bytes: DEFAULT_MAX_VOLUME_BYTES,
            mode: IncrementalMode::Full,
            split_by_lesson: false,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LessonExportSnapshot {
    pub lesson_id: String,
    pub lesson_uid: String,
    pub content_hash: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackExportRecord {
    pub course_id: String,
    pub config: SavedPackConfig,
    pub lessons: Vec<LessonExportSnapshot>,
}
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackDiff {
    pub new_lessons: Vec<String>,
    pub updated_lessons: Vec<String>,
    pub unchanged_lessons: Vec<String>,
}
pub fn diff_course_pack(
    bundle: &CanonicalCoursePack,
    previous: Option<&PackExportRecord>,
) -> PackDiff {
    let old: BTreeMap<_, _> = previous
        .filter(|p| p.course_id == bundle.course_id)
        .into_iter()
        .flat_map(|p| &p.lessons)
        .map(|l| (&l.lesson_id, &l.content_hash))
        .collect();
    let mut diff = PackDiff::default();
    for l in &bundle.lessons {
        let id = &l.lesson.lesson_id;
        match old.get(id) {
            None => &mut diff.new_lessons,
            Some(h) if **h == l.content_hash => &mut diff.unchanged_lessons,
            _ => &mut diff.updated_lessons,
        }
        .push(id.clone());
    }
    diff
}

pub type PackFiles = BTreeMap<String, Vec<u8>>;
/// Publish atomically in the host (e.g. rename a staged directory). Persist
/// only the returned record. No callback is made for an empty increment.
pub fn export_course_pack(
    bundle: &CanonicalCoursePack,
    config: &SavedPackConfig,
    previous: Option<&PackExportRecord>,
    publish: impl FnOnce(PackFiles) -> io::Result<()>,
) -> Result<PackExportRecord> {
    export_course_pack_in(bundle, config, previous, &std::env::temp_dir(), publish)
}

/// Supply an app-private writable cache directory on sandboxed hosts such as Android.
pub fn export_course_pack_in(
    bundle: &CanonicalCoursePack,
    config: &SavedPackConfig,
    previous: Option<&PackExportRecord>,
    cache_dir: &std::path::Path,
    publish: impl FnOnce(PackFiles) -> io::Result<()>,
) -> Result<PackExportRecord> {
    export_course_pack_in_with_progress(bundle, config, previous, cache_dir, |_| {}, publish)
}
pub enum PackProgress {
    Pdf { done: usize, total: usize },
    Packaging,
}
pub fn export_course_pack_in_with_progress(
    bundle: &CanonicalCoursePack,
    config: &SavedPackConfig,
    previous: Option<&PackExportRecord>,
    cache_dir: &std::path::Path,
    progress: impl Fn(PackProgress) + Sync,
    publish: impl FnOnce(PackFiles) -> io::Result<()>,
) -> Result<PackExportRecord> {
    check_text(&serde_json::to_value(bundle).map_err(|_| PackError::Invalid)?)?;
    let previous = previous.filter(|p| {
        p.course_id == bundle.course_id
            && p.config.preset == config.preset
            && p.config.format == config.format
    });
    let old: BTreeMap<_, _> = previous
        .into_iter()
        .flat_map(|p| &p.lessons)
        .map(|s| (&s.lesson_id, s))
        .collect();
    let mut selected = Vec::new();
    let mut lessons = Vec::new();
    for l in &bundle.lessons {
        let id = &l.lesson.lesson_id;
        if let PackPreset::Custom(opts) = &config.preset {
            if !opts.lesson_ids.contains(id) {
                continue;
            }
        }
        if let Some(s) = old.get(id) {
            if config.mode == IncrementalMode::NewLessonsOnly
                || (config.mode == IncrementalMode::NewAndUpdated
                    && s.content_hash == l.content_hash)
            {
                lessons.push((*s).clone());
                continue;
            }
        }
        selected.push(l);
        lessons.push(LessonExportSnapshot {
            lesson_id: id.clone(),
            lesson_uid: l.lesson_uid.clone(),
            content_hash: l.content_hash.clone(),
        });
    }
    if !selected.is_empty() {
        publish(render::files(
            bundle, config, &selected, cache_dir, &progress,
        )?)?;
    }
    Ok(PackExportRecord {
        course_id: bundle.course_id.clone(),
        config: config.clone(),
        lessons,
    })
}
