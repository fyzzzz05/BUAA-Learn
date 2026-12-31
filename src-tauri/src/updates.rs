//! Public GitHub metadata and SHA-256 verified in-app installer downloads.
//! Never forward loopback or school credentials.
use reqwest::{redirect::Policy, Client, StatusCode};
use semver::Version;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs as disk,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use url::Url;

const API: &str = "https://api.github.com/repos/fyzzzz05/BUAA-Learn/releases?per_page=30";
const ROOT: &str = "https://github.com/fyzzzz05/BUAA-Learn/releases";
const PROVIDER_LINKS: &[&str] = &[
    "https://open.bigmodel.cn/usercenter/apikeys",
    "https://cloud.siliconflow.cn/account/ak",
    "https://platform.deepseek.com/api_keys",
    "https://bailian.console.aliyun.com/",
    "https://bailian.console.aliyun.com",
    "https://platform.moonshot.cn/console/api-keys",
    "https://openrouter.ai/keys",
    "https://platform.openai.com/api-keys",
    "https://ollama.com/download",
];
const PROJECT_LINKS: &[&str] = &[
    "https://github.com/fyzzzz05/BUAA-Learn",
    "https://github.com/fyzzzz05/BUAA-Learn/issues/new/choose",
    "https://github.com/fyzzzz05/BUAA-Learn/blob/main/CHANGELOG.md",
    "https://github.com/fyzzzz05/BUAA-Learn/releases",
    "https://fyzzzz05.github.io/BUAA-Learn/",
    "https://fyzzzz05.github.io/BUAA-Learn",
];
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const NETWORK: &str = "无法获取 GitHub 发布信息，请稍后重试。";
const INVALID: &str = "GitHub 发布信息格式异常。";
const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

pub fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    }
}

fn target(platform: &str, arch: &str) -> Option<&'static str> {
    match (platform, arch) {
        ("macos", "arm64") => Some("mac-arm64.dmg"),
        ("macos", "x64") => Some("mac-x64.dmg"),
        ("windows", "x64") => Some("win-x64.exe"),
        ("android", "arm64") => Some("android-arm64.apk"),
        _ => None,
    }
}

pub fn install_mode(platform: &str) -> &'static str {
    match platform {
        "windows" => "installer",
        "macos" => "auto_restart",
        _ => "browser",
    }
}

pub fn current_macos_app_bundle() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().ok()?;
        let bundle = find_macos_app_bundle(&exe)?;
        if is_writable_app_bundle(&bundle) {
            return Some(bundle);
        }
    }
    None
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn find_macos_app_bundle(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name().and_then(|s| s.to_str()) != Some("MacOS") {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name().and_then(|s| s.to_str()) != Some("Contents") {
        return None;
    }
    let app_bundle = contents_dir.parent()?;
    if app_bundle.extension().and_then(|s| s.to_str()) != Some("app") {
        return None;
    }
    let text = app_bundle.to_string_lossy();
    if text.starts_with("/Volumes/") || text.contains("/AppTranslocation/") {
        return None;
    }
    Some(app_bundle.to_path_buf())
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn is_writable_app_bundle(bundle: &Path) -> bool {
    let Some(parent) = bundle.parent() else {
        return false;
    };
    let probe = parent.join(format!(
        ".buaa-learn-update-probe-{}-{:x}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    ));
    match disk::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = disk::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn runtime_install_mode() -> &'static str {
    match std::env::consts::OS {
        "windows" => "installer",
        "macos" => {
            if current_macos_app_bundle().is_some() {
                "auto_restart"
            } else {
                "dmg"
            }
        }
        _ => "browser",
    }
}

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "api.github.com"
                    | "github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
            )
        )
}

fn version(tag: &str) -> Option<Version> {
    let version = Version::parse(tag.strip_prefix("desktop-v")?).ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then_some(version)
}

fn installer(v: &Version, suffix: &str) -> (String, String) {
    let name = format!("BUAA-Learn-{v}-{suffix}");
    let url = format!("{ROOT}/download/desktop-v{v}/{name}");
    (name, url)
}

fn checksums_url(v: &Version) -> String {
    format!("{ROOT}/download/desktop-v{v}/SHA256SUMS.txt")
}

fn valid_sha256(raw: &str) -> Option<String> {
    let hex = raw.trim().strip_prefix("sha256:").unwrap_or(raw.trim());
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hex.to_ascii_lowercase())
}

fn parse_sha256sums(body: &str, asset_name: &str) -> Option<String> {
    for line in body.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(file) = parts.next() else { continue };
        let cleaned = file.trim_start_matches('*').trim_start_matches("./");
        if cleaned == asset_name {
            return valid_sha256(hash);
        }
    }
    None
}

// The WebView stays on loopback. The system browser may open exact provider
// and project pages, release tags, or this device's installer.
pub fn external_link(url: &Url) -> bool {
    if PROJECT_LINKS.contains(&url.as_str()) || PROVIDER_LINKS.contains(&url.as_str()) {
        return true;
    }
    let Some(path) = url.as_str().strip_prefix(ROOT) else {
        return false;
    };
    if let Some(tag) = path.strip_prefix("/tag/") {
        return version(tag).is_some();
    }
    let Some((tag, _)) = path
        .strip_prefix("/download/")
        .and_then(|p| p.split_once('/'))
    else {
        return false;
    };
    let Some(v) = version(tag) else { return false };
    target(std::env::consts::OS, arch())
        .is_some_and(|suffix| installer(&v, suffix).1 == url.as_str())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReleaseAsset {
    name: String,
    url: String,
    size: Option<u64>,
    sha256: Option<String>,
}

struct Release {
    version: Version,
    notes: String,
    asset: Option<ReleaseAsset>,
}

fn latest_json(body: &str, suffix: Option<&str>) -> Result<Option<Release>, &'static str> {
    let rows: Vec<Value> = serde_json::from_str(body).map_err(|_| INVALID)?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            if row["draft"] == true
                || row["prerelease"] == true
                || row["published_at"].as_str()?.is_empty()
            {
                return None;
            }
            let v = version(row["tag_name"].as_str()?)?;
            let asset = suffix.and_then(|s| {
                let (name, url) = installer(&v, s);
                let found = row["assets"].as_array()?.iter().find(|a| {
                    a["name"] == name
                        && a["state"] == "uploaded"
                        && a["browser_download_url"] == url
                })?;
                Some(ReleaseAsset {
                    name,
                    url,
                    size: found["size"].as_u64().filter(|n| *n > 0),
                    sha256: found["digest"].as_str().and_then(valid_sha256),
                })
            });
            Some(Release {
                version: v,
                notes: row["body"].as_str().unwrap_or_default().to_owned(),
                asset,
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version)))
}

#[derive(Deserialize)]
struct Feed {
    #[serde(default)]
    entry: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    #[serde(default)]
    content: String,
}

fn atom_html_to_markdown(raw: &str) -> String {
    let h = regex::Regex::new(r"(?is)<h[1-6][^>]*>(.*?)</h[1-6]>").unwrap();
    let strong = regex::Regex::new(r"(?is)<(?:strong|b)[^>]*>(.*?)</(?:strong|b)>").unwrap();
    let code = regex::Regex::new(r"(?is)<code[^>]*>(.*?)</code>").unwrap();
    let li = regex::Regex::new(r"(?is)<li[^>]*>(.*?)</li>").unwrap();
    let p_br = regex::Regex::new(r"(?is)</p>|<br\s*/?>").unwrap();
    let tags = regex::Regex::new(r"<[^>]+>").unwrap();

    let s = h.replace_all(raw, "\n### $1\n");
    let s = strong.replace_all(&s, "**$1**");
    let s = code.replace_all(&s, "`$1`");
    let s = li.replace_all(&s, "\n- $1\n");
    let s = p_br.replace_all(&s, "\n");
    let s = tags.replace_all(&s, "");
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

fn latest_atom(body: &str) -> Result<Option<Release>, &'static str> {
    if !body.contains("<feed") {
        return Err(INVALID);
    }
    let feed: Feed = quick_xml::de::from_str(body).map_err(|_| INVALID)?;
    Ok(feed
        .entry
        .into_iter()
        .filter_map(|entry| {
            let v = version(entry.id.rsplit('/').next()?)?;
            Some(Release {
                version: v,
                notes: atom_html_to_markdown(&entry.content).trim().to_owned(),
                asset: None,
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version)))
}

fn response(current: &Version, latest: Option<&Release>, platform: &str) -> Value {
    let mode = install_mode(platform);
    let mut result = json!({
        "current_version": current.to_string(),
        "update_available": false,
        "latest_version": null,
        "release_url": ROOT,
        "download_url": null,
        "asset_name": null,
        "size": null,
        "sha256": null,
        "install_mode": mode,
        "can_download_in_app": false,
        "notes": ""
    });
    if let Some(release) = latest {
        let v = &release.version;
        let newer = *v > *current;
        result["latest_version"] = json!(v.to_string());
        result["update_available"] = json!(newer);
        result["release_url"] = json!(format!("{ROOT}/tag/desktop-v{v}"));
        result["notes"] = json!(release.notes.trim().chars().take(8000).collect::<String>());
        if let Some(asset) = &release.asset {
            result["asset_name"] = json!(asset.name);
            result["download_url"] = json!(asset.url);
            result["size"] = json!(asset.size);
            result["sha256"] = json!(asset.sha256);
            result["can_download_in_app"] =
                json!(newer && mode != "browser" && asset.sha256.is_some());
        }
    }
    result
}

fn build_client(timeout_secs: u64) -> Result<Client, &'static str> {
    Client::builder()
        .user_agent(format!("BUAA-Learn/{CURRENT} (Tauri update check)"))
        .https_only(true)
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() < 5 && allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("unsafe release redirect")
            }
        }))
        .build()
        .map_err(|_| NETWORK)
}

#[derive(Clone, Debug)]
struct UpdateTarget {
    version: String,
    asset_name: String,
    download_url: String,
    size: Option<u64>,
    sha256: String,
}

#[derive(Clone, Debug)]
struct DownloadState {
    status: &'static str,
    version: Option<String>,
    asset_name: Option<String>,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    error: Option<String>,
}

impl Default for DownloadState {
    fn default() -> Self {
        Self {
            status: "idle",
            version: None,
            asset_name: None,
            downloaded_bytes: 0,
            total_bytes: None,
            error: None,
        }
    }
}

impl DownloadState {
    fn to_json(&self) -> Value {
        let progress = self
            .total_bytes
            .filter(|t| *t > 0)
            .map(|t| ((self.downloaded_bytes as f64 / t as f64) * 100.0).min(100.0));
        json!({
            "status": self.status,
            "version": self.version,
            "asset_name": self.asset_name,
            "downloaded_bytes": self.downloaded_bytes,
            "total_bytes": self.total_bytes,
            "progress": progress,
            "error": self.error,
            "install_mode": runtime_install_mode(),
        })
    }
}

#[derive(Default)]
struct Inner {
    target: Option<UpdateTarget>,
    state: DownloadState,
    cancel: Option<Arc<AtomicBool>>,
    generation: u64,
}

#[derive(Default)]
pub struct UpdateManager {
    inner: Mutex<Inner>,
}

fn updates_dir(data_dir: &Path) -> Result<PathBuf, &'static str> {
    let dir = data_dir.join("updates");
    disk::create_dir_all(&dir).map_err(|_| "无法创建更新缓存目录")?;
    Ok(dir)
}

fn safe_asset_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\', '\0'])
        && name.starts_with("BUAA-Learn-")
        && (name.ends_with(".dmg") || name.ends_with(".exe") || name.ends_with(".apk"))
}

fn verify_file_sha256(
    path: &Path,
    expected_sha256: &str,
    expected_size: Option<u64>,
) -> Result<u64, &'static str> {
    let mut file = disk::File::open(path).map_err(|_| "找不到已下载的安装包")?;
    let meta = file.metadata().map_err(|_| "无法读取安装包信息")?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_INSTALLER_BYTES {
        return Err("安装包大小异常，请重新下载");
    }
    if let Some(size) = expected_size {
        if meta.len() != size {
            return Err("安装包大小与官方发布不一致，请重新下载");
        }
    }
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|_| "读取安装包失败")?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    let digest = format!("{:x}", hasher.finalize());
    if digest != expected_sha256 {
        return Err("安装包 SHA-256 校验未通过，请重新下载");
    }
    Ok(total)
}

fn cleanup_old_updates(dir: &Path, keep_name: &str) {
    let Ok(entries) = disk::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name != keep_name
            && (name.ends_with(".dmg") || name.ends_with(".exe") || name.ends_with(".part"))
        {
            let _ = disk::remove_file(path);
        }
    }
}

impl UpdateManager {
    pub fn has_target(&self) -> bool {
        self.inner.lock().is_ok_and(|g| g.target.is_some())
    }

    pub fn status(&self) -> Value {
        self.inner
            .lock()
            .map(|g| g.state.to_json())
            .unwrap_or_else(|_| DownloadState::default().to_json())
    }

    fn record_target(&self, data_dir: &Path, target: Option<UpdateTarget>) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        let is_running = guard.state.status == "downloading" || guard.state.status == "verifying";
        guard.target = target.clone();
        if is_running {
            return;
        }
        if let Some(t) = target {
            let cached = data_dir.join("updates").join(&t.asset_name);
            if cached.is_file() && verify_file_sha256(&cached, &t.sha256, t.size).is_ok() {
                let len = disk::metadata(&cached).map(|m| m.len()).unwrap_or(0);
                guard.state = DownloadState {
                    status: "ready",
                    version: Some(t.version),
                    asset_name: Some(t.asset_name),
                    downloaded_bytes: len,
                    total_bytes: Some(len),
                    error: None,
                };
                return;
            }
        }
        guard.state = DownloadState::default();
    }

    pub fn cancel(&self) -> Value {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(flag) = &guard.cancel {
                flag.store(true, Ordering::SeqCst);
            }
            guard.generation = guard.generation.wrapping_add(1);
            guard.cancel = None;
            if guard.state.status == "downloading" || guard.state.status == "verifying" {
                guard.state = DownloadState::default();
            }
            return guard.state.to_json();
        }
        DownloadState::default().to_json()
    }

    pub fn start_download(self: &Arc<Self>, data_dir: PathBuf) -> Result<Value, &'static str> {
        if install_mode(std::env::consts::OS) == "browser" {
            return Err("当前平台请通过浏览器下载安装包");
        }
        let (target, cancel_flag, generation) = {
            let mut guard = self.inner.lock().map_err(|_| "更新状态异常")?;
            if guard.state.status == "downloading" || guard.state.status == "verifying" {
                return Ok(guard.state.to_json());
            }
            let Some(target) = guard.target.clone() else {
                return Err("请先检查更新并确认存在可下载的新版本");
            };
            if !safe_asset_name(&target.asset_name) {
                return Err("安装包文件名异常");
            }
            let cached = data_dir.join("updates").join(&target.asset_name);
            if cached.is_file() && verify_file_sha256(&cached, &target.sha256, target.size).is_ok()
            {
                let len = disk::metadata(&cached).map(|m| m.len()).unwrap_or(0);
                guard.state = DownloadState {
                    status: "ready",
                    version: Some(target.version.clone()),
                    asset_name: Some(target.asset_name.clone()),
                    downloaded_bytes: len,
                    total_bytes: Some(len),
                    error: None,
                };
                return Ok(guard.state.to_json());
            }
            let cancel = Arc::new(AtomicBool::new(false));
            guard.generation = guard.generation.wrapping_add(1);
            let generation = guard.generation;
            guard.cancel = Some(cancel.clone());
            guard.state = DownloadState {
                status: "downloading",
                version: Some(target.version.clone()),
                asset_name: Some(target.asset_name.clone()),
                downloaded_bytes: 0,
                total_bytes: target.size,
                error: None,
            };
            (target, cancel, generation)
        };

        let manager = Arc::clone(self);
        tokio::spawn(async move {
            let outcome =
                download_and_verify(&manager, &data_dir, &target, &cancel_flag, generation).await;
            if let Ok(mut guard) = manager.inner.lock() {
                if guard.generation != generation {
                    return;
                }
                guard.cancel = None;
                match outcome {
                    Ok(total) => {
                        guard.state = DownloadState {
                            status: "ready",
                            version: Some(target.version),
                            asset_name: Some(target.asset_name),
                            downloaded_bytes: total,
                            total_bytes: Some(total),
                            error: None,
                        };
                    }
                    Err(DownloadErr::Cancelled) => {
                        guard.state = DownloadState::default();
                    }
                    Err(DownloadErr::Failed(msg)) => {
                        guard.state.status = "error";
                        guard.state.error = Some(msg.to_owned());
                    }
                }
            }
        });

        Ok(self.status())
    }

    pub fn verified_installer(&self, data_dir: &Path) -> Result<PathBuf, &'static str> {
        let target = {
            let guard = self.inner.lock().map_err(|_| "更新状态异常")?;
            guard.target.clone().ok_or("请先检查并下载新版本安装包")?
        };
        if !safe_asset_name(&target.asset_name) {
            return Err("安装包文件名异常");
        }
        let path = data_dir.join("updates").join(&target.asset_name);
        verify_file_sha256(&path, &target.sha256, target.size)?;
        Ok(path)
    }
}

enum DownloadErr {
    Cancelled,
    Failed(&'static str),
}

async fn download_and_verify(
    manager: &UpdateManager,
    data_dir: &Path,
    target: &UpdateTarget,
    cancel: &AtomicBool,
    generation: u64,
) -> Result<u64, DownloadErr> {
    let dir = updates_dir(data_dir).map_err(DownloadErr::Failed)?;
    cleanup_old_updates(&dir, &target.asset_name);
    let final_path = dir.join(&target.asset_name);
    let part_path = dir.join(format!("{}.{generation}.part", target.asset_name));
    let _ = disk::remove_file(&part_path);

    let parsed = Url::parse(&target.download_url).map_err(|_| DownloadErr::Failed(INVALID))?;
    if !allowed(&parsed) || !external_link(&parsed) {
        return Err(DownloadErr::Failed("拒绝下载非官方发布地址"));
    }

    let client = build_client(300).map_err(DownloadErr::Failed)?;
    let mut resp = client
        .get(parsed)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| DownloadErr::Failed("下载安装包失败，请检查网络或改用浏览器下载"))?;

    if cancel.load(Ordering::SeqCst) {
        return Err(DownloadErr::Cancelled);
    }

    let total_bytes = target.size.or(resp.content_length());
    if let Some(total) = total_bytes {
        if total > MAX_INSTALLER_BYTES {
            return Err(DownloadErr::Failed("安装包体积超出限制"));
        }
        if let Ok(mut g) = manager.inner.lock() {
            if g.generation == generation {
                g.state.total_bytes = Some(total);
            }
        }
    }

    let mut file = disk::File::create(&part_path)
        .map_err(|_| DownloadErr::Failed("无法创建本地临时安装包文件"))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| DownloadErr::Failed("下载中断，请重试"))?
    {
        if cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = disk::remove_file(&part_path);
            return Err(DownloadErr::Cancelled);
        }
        downloaded += chunk.len() as u64;
        if downloaded > MAX_INSTALLER_BYTES {
            drop(file);
            let _ = disk::remove_file(&part_path);
            return Err(DownloadErr::Failed("安装包体积超出限制"));
        }
        if file.write_all(&chunk).is_err() {
            drop(file);
            let _ = disk::remove_file(&part_path);
            return Err(DownloadErr::Failed("写入安装包失败，请检查磁盘空间"));
        }
        hasher.update(&chunk);
        if let Ok(mut g) = manager.inner.lock() {
            if g.generation == generation {
                g.state.downloaded_bytes = downloaded;
            }
        }
    }

    if cancel.load(Ordering::SeqCst) {
        drop(file);
        let _ = disk::remove_file(&part_path);
        return Err(DownloadErr::Cancelled);
    }

    if let Ok(mut g) = manager.inner.lock() {
        if g.generation == generation {
            g.state.status = "verifying";
        }
    }
    if file.sync_all().is_err() {
        drop(file);
        let _ = disk::remove_file(&part_path);
        return Err(DownloadErr::Failed("保存安装包失败，请重试"));
    }
    drop(file);

    if let Some(expected_size) = target.size {
        if downloaded != expected_size {
            let _ = disk::remove_file(&part_path);
            return Err(DownloadErr::Failed("安装包大小与官方发布不一致，请重试"));
        }
    }
    let digest = format!("{:x}", hasher.finalize());
    if digest != target.sha256 {
        let _ = disk::remove_file(&part_path);
        return Err(DownloadErr::Failed("安装包 SHA-256 校验未通过，请重试"));
    }
    if cancel.load(Ordering::SeqCst) {
        let _ = disk::remove_file(&part_path);
        return Err(DownloadErr::Cancelled);
    }
    if disk::rename(&part_path, &final_path).is_err() {
        let _ = disk::remove_file(&part_path);
        return Err(DownloadErr::Failed("保存安装包失败，请重试"));
    }
    Ok(downloaded)
}

pub async fn check(manager: &UpdateManager, data_dir: &Path) -> Result<Value, &'static str> {
    let current = Version::parse(CURRENT).map_err(|_| INVALID)?;
    let suffix = target(std::env::consts::OS, arch());
    let client = build_client(15)?;
    let api = client.get(API).send().await.map_err(|_| NETWORK)?;
    let mut latest = if matches!(
        api.status(),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
    ) {
        let feed = client
            .get(format!("{ROOT}.atom"))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|_| NETWORK)?;
        let mut latest = latest_atom(&feed.text().await.map_err(|_| NETWORK)?)?;
        // Atom has no asset list. Verify the canonical asset exists before offering it.
        if let (Some(release), Some(s)) = (&mut latest, suffix) {
            let (name, url) = installer(&release.version, s);
            if let Ok(head) = client.head(&url).send().await {
                if head.status().is_success() {
                    let size = head
                        .headers()
                        .get(reqwest::header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok())
                        .filter(|n| *n > 0);
                    release.asset = Some(ReleaseAsset {
                        name,
                        url,
                        size,
                        sha256: None,
                    });
                }
            }
        }
        latest
    } else {
        let api = api.error_for_status().map_err(|_| NETWORK)?;
        latest_json(&api.text().await.map_err(|_| NETWORK)?, suffix)?
    };

    if let Some(release) = &mut latest {
        if release.version > current {
            if let Some(asset) = &mut release.asset {
                if asset.sha256.is_none() {
                    if let Ok(resp) = client.get(checksums_url(&release.version)).send().await {
                        if resp.status().is_success() {
                            if let Ok(sums) = resp.text().await {
                                asset.sha256 = parse_sha256sums(&sums, &asset.name);
                            }
                        }
                    }
                }
            }
        }
    }

    let update_target = latest.as_ref().and_then(|r| {
        if r.version <= current {
            return None;
        }
        let asset = r.asset.as_ref()?;
        let sha256 = asset.sha256.clone()?;
        Some(UpdateTarget {
            version: r.version.to_string(),
            asset_name: asset.name.clone(),
            download_url: asset.url.clone(),
            size: asset.size,
            sha256,
        })
    });
    manager.record_target(data_dir, update_target);

    let mut payload = response(&current, latest.as_ref(), std::env::consts::OS);
    payload["install_mode"] = json!(runtime_install_mode());
    payload["download_state"] = manager.status();
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_latest_published_stable_desktop_tag_and_exact_platform_asset() {
        let current = Version::new(0, 9, 9);
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        for (os, arch, suffix) in [
            ("macos", "arm64", "mac-arm64.dmg"),
            ("macos", "x64", "mac-x64.dmg"),
            ("windows", "x64", "win-x64.exe"),
            ("android", "arm64", "android-arm64.apk"),
        ] {
            assert_eq!(target(os, arch), Some(suffix));
            let (name, url) = installer(&Version::new(0, 10, 0), suffix);
            let rows = json!([
                {"tag_name":"desktop-v0.9.9","published_at":"today"},
                {"tag_name":"desktop-v0.10.0","published_at":"today","body":"release notes",
                    "assets":[{"name":"other","state":"uploaded"},{"name":name,"state":"uploaded","size":12345,"digest":format!("sha256:{digest}"),"browser_download_url":url}]},
                {"tag_name":"desktop-v0.11.0","draft":true,"published_at":"today"},
                {"tag_name":"desktop-v0.12.0","prerelease":true,"published_at":"today"},
                {"tag_name":"desktop-v0.13.0-beta","published_at":"today"},
                {"tag_name":"desktop-v0.14.0","published_at":null},
                {"tag_name":"v1.0.0","published_at":"today"}
            ]);
            let release = latest_json(&rows.to_string(), Some(suffix)).unwrap();
            let result = response(&current, release.as_ref(), os);
            assert_eq!(result["current_version"], "0.9.9");
            assert_eq!(result["latest_version"], "0.10.0");
            assert_eq!(result["update_available"], true);
            assert_eq!(result["notes"], "release notes");
            assert_eq!(result["asset_name"], name);
            assert_eq!(result["download_url"], url);
            assert_eq!(result["size"], 12345);
            assert_eq!(result["sha256"], digest);
            assert_eq!(result["can_download_in_app"], os != "android");
            assert_eq!(result["release_url"], format!("{ROOT}/tag/desktop-v0.10.0"));
        }
    }

    #[test]
    fn no_downgrade_or_untrusted_download() {
        let rows = json!([{"tag_name":"desktop-v0.4.0","published_at":"today",
            "assets":[{"name":"BUAA-Learn-0.4.0-mac-x64.dmg","state":"uploaded",
                "browser_download_url":"https://evil.test/file"}]}]);
        for current in [Version::new(0, 4, 0), Version::new(1, 0, 0)] {
            let release = latest_json(&rows.to_string(), Some("mac-x64.dmg")).unwrap();
            let result = response(&current, release.as_ref(), "macos");
            assert_eq!(result["update_available"], false);
            assert!(result["download_url"].is_null());
        }
        assert!(latest_json("{}", None).is_err());
        assert!(latest_json("[]", None).unwrap().is_none());
        assert_eq!(target("linux", "x64"), None);
    }

    #[test]
    fn atom_uses_exact_tag_and_plain_text_without_inventing_assets() {
        let body = r#"<?xml version="1.0"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
        <entry><id>tag:github.com,2008:Repository/1/desktop-v0.10.0</id>
        <content type="html">&lt;p&gt;亮点&lt;/p&gt;</content></entry>
        <entry><id>repo/desktop-v0.9.0</id></entry>
        <entry><id>repo/v1.0.0</id></entry>
        </feed>"#;
        let release = latest_atom(body).unwrap().unwrap();
        assert_eq!(release.version, Version::new(0, 10, 0));
        assert_eq!(release.notes, "亮点");
        assert!(release.asset.is_none());
        assert!(latest_atom("<html>error</html>").is_err());
    }

    #[test]
    fn sha256sums_parser_and_cached_installer_verification() {
        let dir = tempfile::tempdir().unwrap();
        let updates = updates_dir(dir.path()).unwrap();
        let file = updates.join("BUAA-Learn-0.9.9-mac-arm64.dmg");
        let payload = b"installer-bytes-v0.9.9";
        disk::write(&file, payload).unwrap();
        let hash = format!("{:x}", Sha256::digest(payload));
        let sums = format!(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  other.dmg\n{hash}  BUAA-Learn-0.9.9-mac-arm64.dmg\n"
        );
        assert_eq!(
            parse_sha256sums(&sums, "BUAA-Learn-0.9.9-mac-arm64.dmg").as_deref(),
            Some(hash.as_str())
        );
        assert!(parse_sha256sums(&sums, "missing.dmg").is_none());

        let manager = UpdateManager::default();
        manager.record_target(
            dir.path(),
            Some(UpdateTarget {
                version: "0.9.9".into(),
                asset_name: "BUAA-Learn-0.9.9-mac-arm64.dmg".into(),
                download_url: "https://github.com/fyzzzz05/BUAA-Learn/releases/download/desktop-v0.9.9/BUAA-Learn-0.9.9-mac-arm64.dmg".into(),
                size: Some(payload.len() as u64),
                sha256: hash,
            }),
        );
        assert_eq!(manager.status()["status"], "ready");
        assert_eq!(manager.verified_installer(dir.path()).unwrap(), file);

        // Tampering with the cached file fails verification before launch.
        disk::write(&file, b"tampered-bytes-v0.9.9!").unwrap();
        assert!(manager.verified_installer(dir.path()).is_err());
    }

    #[test]
    fn redirects_and_external_navigation_are_restricted() {
        for url in [
            API,
            ROOT,
            "https://release-assets.githubusercontent.com/file",
            "https://objects.githubusercontent.com/file",
        ] {
            assert!(allowed(&Url::parse(url).unwrap()));
        }
        for url in [
            "http://github.com/",
            "https://github.com.evil.test/",
            "https://github.com:444/",
            "https://other@github.com/",
            "https://evil.test/",
        ] {
            assert!(!allowed(&Url::parse(url).unwrap()));
        }
        for path in [
            "tag/v1.0.0",
            "tag/desktop-v1.0.0?url=evil",
            "download/desktop-v0.4.0/other.exe",
        ] {
            assert!(!external_link(
                &Url::parse(&format!("{ROOT}/{path}")).unwrap()
            ));
        }
        for url in [
            "https://github.com/fyzzzz05/BUAA-Learn",
            "https://github.com/fyzzzz05/BUAA-Learn/issues/new/choose",
            "https://github.com/fyzzzz05/BUAA-Learn/blob/main/CHANGELOG.md",
            "https://github.com/fyzzzz05/BUAA-Learn/releases",
            "https://fyzzzz05.github.io/BUAA-Learn/",
        ] {
            assert!(
                external_link(&Url::parse(url).unwrap()),
                "should allow {url}"
            );
        }
        for url in [
            "https://github.com/fyzzzz05/BUAA-Learn/issues/new/choose?template=evil",
            "https://github.com/fyzzzz05/BUAA-Learn/settings",
            "https://fyzzzz05.github.io/other/",
            "http://fyzzzz05.github.io/BUAA-Learn/",
        ] {
            assert!(
                !external_link(&Url::parse(url).unwrap()),
                "should reject {url}"
            );
        }
        assert!(external_link(
            &Url::parse(&format!("{ROOT}/tag/desktop-v0.4.0")).unwrap()
        ));
        if let Some(suffix) = target(std::env::consts::OS, arch()) {
            assert!(external_link(
                &Url::parse(&installer(&Version::new(0, 4, 0), suffix).1).unwrap()
            ));
        }
    }

    #[test]
    fn macos_app_bundle_detection_rejects_dmg_and_translocated_paths() {
        assert_eq!(
            find_macos_app_bundle(Path::new(
                "/Applications/BUAA Learn.app/Contents/MacOS/buaa-learn"
            )),
            Some(PathBuf::from("/Applications/BUAA Learn.app"))
        );
        assert_eq!(
            find_macos_app_bundle(Path::new(
                "/Volumes/BUAA Learn/BUAA Learn.app/Contents/MacOS/buaa-learn"
            )),
            None
        );
        assert_eq!(
            find_macos_app_bundle(Path::new(
                "/private/var/folders/xx/AppTranslocation/123/d/BUAA Learn.app/Contents/MacOS/buaa-learn"
            )),
            None
        );
        assert_eq!(
            find_macos_app_bundle(Path::new("/Users/dev/target/debug/buaa-learn")),
            None
        );
    }
}
