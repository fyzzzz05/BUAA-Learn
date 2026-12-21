//! One slide cache and retry policy for lesson PDFs, course packs and background fetches.
use super::{file_service::safe, rows, token};
use buaa_core::slide_image;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs as disk,
    io::Read,
    path::{Path as FilePath, PathBuf},
    sync::atomic::Ordering,
};

pub(super) fn slide_path(root: &FilePath, o: &str, url: &str) -> PathBuf {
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
        .map(|slide| slide["url"].as_str().unwrap_or_default().to_owned())
        .filter(|url| {
            url.starts_with("https://resource.msa.buaa.edu.cn/")
                && !slide_path(root, o, url).exists()
        })
        .collect();
    cache_slides_with_progress(root, o, urls, |_, _| {});
}

pub(super) fn cache_slides_with_progress(
    root: &FilePath,
    owner: &str,
    urls: Vec<String>,
    on_tick: impl Fn(usize, usize) + Send + Sync,
) {
    let mut seen = std::collections::HashSet::new();
    let urls: Vec<_> = urls
        .into_iter()
        .filter(|url| {
            url.starts_with("https://resource.msa.buaa.edu.cn/") && seen.insert(url.clone())
        })
        .collect();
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
