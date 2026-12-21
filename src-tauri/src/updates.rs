//! Public GitHub metadata only. Never forward loopback or school credentials.
use reqwest::{redirect::Policy, Client, StatusCode};
use semver::Version;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use url::Url;

const API: &str = "https://api.github.com/repos/fyzzzz05/BUAA-Learn/releases?per_page=30";
const ROOT: &str = "https://github.com/fyzzzz05/BUAA-Learn/releases";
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

// The WebView stays on loopback. Only open this repository's exact project
// pages, release tags, or this device's installer in the system browser.
pub fn external_link(url: &Url) -> bool {
    if PROJECT_LINKS.contains(&url.as_str()) {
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

struct Release {
    version: Version,
    notes: String,
    asset: Option<(String, String)>,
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
            let asset = suffix.map(|s| installer(&v, s)).filter(|(name, url)| {
                row["assets"].as_array().is_some_and(|assets| {
                    assets.iter().any(|a| {
                        a["name"] == *name
                            && a["state"] == "uploaded"
                            && a["browser_download_url"] == *url
                    })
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

fn latest_atom(body: &str) -> Result<Option<Release>, &'static str> {
    if !body.contains("<feed") {
        return Err(INVALID);
    }
    let feed: Feed = quick_xml::de::from_str(body).map_err(|_| INVALID)?;
    let html = regex::Regex::new(r"<[^>]+>").unwrap();
    Ok(feed
        .entry
        .into_iter()
        .filter_map(|entry| {
            let v = version(entry.id.rsplit('/').next()?)?;
            Some(Release {
                version: v,
                notes: html.replace_all(&entry.content, "").into_owned(),
                asset: None,
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version)))
}

fn response(current: &Version, latest: Option<Release>) -> Value {
    let mut result = json!({"current_version":current.to_string(),"update_available":false,
        "latest_version":null,"release_url":ROOT,"download_url":null,"asset_name":null,"notes":""});
    if let Some(release) = latest {
        let v = release.version;
        result["latest_version"] = json!(v.to_string());
        result["update_available"] = json!(v > *current);
        result["release_url"] = json!(format!("{ROOT}/tag/desktop-v{v}"));
        result["notes"] = json!(release.notes.trim().chars().take(8000).collect::<String>());
        if let Some((name, url)) = release.asset {
            result["asset_name"] = json!(name);
            result["download_url"] = json!(url);
        }
    }
    result
}

pub async fn check() -> Result<Value, &'static str> {
    let current = Version::parse(CURRENT).map_err(|_| INVALID)?;
    let suffix = target(std::env::consts::OS, arch());
    let client = Client::builder()
        .user_agent(format!("BUAA-Learn/{CURRENT} (Tauri update check)"))
        .https_only(true)
        .timeout(Duration::from_secs(15))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() < 5 && allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("unsafe release redirect")
            }
        }))
        .build()
        .map_err(|_| NETWORK)?;
    let api = client.get(API).send().await.map_err(|_| NETWORK)?;
    let latest = if matches!(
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
            let asset = installer(&release.version, s);
            if client
                .head(&asset.1)
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                release.asset = Some(asset);
            }
        }
        latest
    } else {
        let api = api.error_for_status().map_err(|_| NETWORK)?;
        latest_json(&api.text().await.map_err(|_| NETWORK)?, suffix)?
    };
    Ok(response(&current, latest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_latest_published_stable_desktop_tag_and_exact_platform_asset() {
        let current = Version::new(0, 9, 9);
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
                    "assets":[{"name":"other","state":"uploaded"},{"name":name,"state":"uploaded","browser_download_url":url}]},
                {"tag_name":"desktop-v0.11.0","draft":true,"published_at":"today"},
                {"tag_name":"desktop-v0.12.0","prerelease":true,"published_at":"today"},
                {"tag_name":"desktop-v0.13.0-beta","published_at":"today"},
                {"tag_name":"desktop-v0.14.0","published_at":null},
                {"tag_name":"v1.0.0","published_at":"today"}
            ]);
            let result = response(
                &current,
                latest_json(&rows.to_string(), Some(suffix)).unwrap(),
            );
            assert_eq!(result["current_version"], "0.9.9");
            assert_eq!(result["latest_version"], "0.10.0");
            assert_eq!(result["update_available"], true);
            assert_eq!(result["notes"], "release notes");
            assert_eq!(result["asset_name"], name);
            assert_eq!(result["download_url"], url);
            assert_eq!(result["release_url"], format!("{ROOT}/tag/desktop-v0.10.0"));
        }
    }

    #[test]
    fn no_downgrade_or_untrusted_download() {
        let rows = json!([{"tag_name":"desktop-v0.4.0","published_at":"today",
            "assets":[{"name":"BUAA-Learn-0.4.0-mac-x64.dmg","state":"uploaded",
                "browser_download_url":"https://evil.test/file"}]}]);
        for current in [Version::new(0, 4, 0), Version::new(1, 0, 0)] {
            let result = response(
                &current,
                latest_json(&rows.to_string(), Some("mac-x64.dmg")).unwrap(),
            );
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
}
