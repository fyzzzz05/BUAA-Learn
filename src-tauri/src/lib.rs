pub mod auth;
pub mod bridge;
pub mod cas_login;
#[cfg(any(desktop, test))]
mod migration;
mod password;
pub mod secrets;
pub mod sso;
pub mod transport;
mod updates;

use std::sync::Arc;

use bridge::{BridgeConfig, StaticAssets};
use buaa_core::store::Store;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
#[cfg(desktop)]
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use url::Url;

fn app_context() -> tauri::Context<tauri::Wry> {
    tauri::tauri_build_context!()
}

fn bundled_assets(context: &tauri::Context<tauri::Wry>) -> StaticAssets {
    // Tauri's iter() yields compressed bytes. Resolve each key with get()
    // so the bridge can serve the same files on desktop and from an APK.
    let assets = context.assets();
    let files = assets
        .iter()
        .filter_map(|(key, _)| {
            let bytes = assets.get(&key.as_ref().into())?;
            Some((
                key.trim_start_matches('/').to_owned(),
                bytes.into_owned().into(),
            ))
        })
        .collect();
    StaticAssets::Bundled(files)
}

fn open_external_if_allowed(handle: &tauri::AppHandle, target: &Url) {
    if updates::external_link(target) || sso::is_school_host(target) {
        let app = handle.clone();
        let link = target.to_string();
        std::thread::spawn(move || {
            if app.opener().open_url(link, None::<&str>).is_err() {
                eprintln!("[external] 无法打开系统浏览器");
            }
        });
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = app_context();
    let assets = bundled_assets(&context);
    let builder = tauri::Builder::default().plugin(
        tauri_plugin_opener::Builder::new()
            .open_js_links_on_click(false)
            .build(),
    );
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_dialog::init());
    let app = builder
        .setup(move |app| {
            let data_directory = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_directory)?;
            let store = Store::open(&data_directory.join("buaa.sqlite3"))?;
            #[cfg(desktop)]
            let store = {
                let mut store = store;
                if let Some(parent) = data_directory.parent() {
                    migration::import_electron(&mut store, parent);
                }
                store
            };
            let config = BridgeConfig {
                data_directory: data_directory.canonicalize()?,
                assets,
                #[cfg(desktop)]
                save_host: Some(Arc::new(NativeSaveHost(app.handle().clone()))),
                #[cfg(not(desktop))]
                save_host: None,
                #[cfg(desktop)]
                update_host: Some(Arc::new(NativeUpdateHost(app.handle().clone()))),
                #[cfg(not(desktop))]
                update_host: None,
            };
            #[cfg(target_os = "windows")]
            let secrets = Arc::new(secrets::OsSecrets);
            #[cfg(not(target_os = "windows"))]
            let secrets = Arc::new(secrets::FileSecretStore::new(&data_directory));
            let auth = auth::AuthManager::restore_from_store(
                store,
                secrets,
                Arc::new(NativeLogin(app.handle().clone())),
                Arc::new(|| Ok(Box::new(transport::ReqwestTransport::new()?))),
            );
            app.manage(auth.clone());
            let handle = tauri::async_runtime::block_on(bridge::start_bridge(config, auth))?;
            let mut url = Url::parse(&format!("http://{}/bootstrap", handle.addr))?;
            url.query_pairs_mut()
                .append_pair("token", &handle.bootstrap_token);
            let origin = url.origin();
            #[cfg(target_os = "macos")]
            let download_origin = origin.clone();
            app.manage(handle.shutdown);
            let nav_handle = app.handle().clone();
            let new_window_handle = app.handle().clone();
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .on_navigation(move |target| {
                    open_external_if_allowed(&nav_handle, target);
                    target.origin() == origin
                })
                .on_new_window(move |target, _| {
                    open_external_if_allowed(&new_window_handle, &target);
                    tauri::webview::NewWindowResponse::Deny
                });
            #[cfg(desktop)]
            let window = window.title("BUAA Learn").inner_size(1200.0, 800.0);
            // WKWebView cancels <a download> without a delegate. Keep WebKit's
            // suggested Downloads destination and its collision handling.
            #[cfg(target_os = "macos")]
            let window = {
                window.on_download(move |_, event| match event {
                    tauri::webview::DownloadEvent::Requested { url, .. } => {
                        url.origin() == download_origin && url.path().starts_with("/api/")
                    }
                    _ => true,
                })
            };
            let _main = window.build()?;
            #[cfg(target_os = "macos")]
            {
                let main = _main.clone();
                _main.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let _ = main.hide();
                        api.prevent_close();
                    }
                });
            }
            #[cfg(all(desktop, not(target_os = "macos")))]
            {
                let main = _main.clone();
                _main.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let auth = main.state::<Arc<auth::AuthManager>>();
                        let resident = auth
                            .db
                            .lock()
                            .ok()
                            .and_then(|db| db.get_setting("daily_preferences").ok())
                            .is_some_and(|v| v["desktop_background_resident"] == true);
                        if resident && main.hide().is_ok() {
                            api.prevent_close()
                        }
                    }
                });
            }
            Ok(())
        })
        .build(context)
        .expect("无法启动 BUAA Learn");
    app.run(|_app_handle, _event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } = _event
        {
            if let Some(main) = _app_handle.get_webview_window("main") {
                let _ = main.unminimize();
                let _ = main.show();
                let _ = main.set_focus();
            }
        }
    });
}

#[cfg(test)]
#[test]
fn bundled_frontend_includes_uncompressed_spa_entry_points() {
    let StaticAssets::Bundled(files) = bundled_assets(&app_context()) else {
        unreachable!()
    };
    assert!(std::str::from_utf8(&files["index.html"])
        .unwrap()
        .contains("/app.js"));
    assert_eq!(
        &files["app.js"][..],
        include_bytes!("../../frontend/webview/app.js")
    );
    assert_eq!(
        &files["app.css"][..],
        include_bytes!("../../frontend/webview/app.css")
    );
}

const LOGIN: &str = "buaa-login";
// Rust owns the nonce and receives the top-frame evaluation result directly.
// No remote capabilities, URL payloads or loopback requests are needed.
const READ_PORTAL: &str = r#"(() => {
 if (location.origin !== 'https://spoc.buaa.edu.cn') return null;
 try {
 const token=localStorage.getItem('token'), u=JSON.parse(localStorage.getItem('userinfo')||'null');
 if(!token || !u?.jsdm || !u?.yhdm) return null;
 return JSON.stringify({token, refresh_token:localStorage.getItem('refreshToken')||'',role:String(u.jsdm),
 user_id:String(u.yhdm),name:String(u.xm||u.yhmc||u.realname||'北航同学')});
 } catch {return null}
})()"#;

struct NativeLogin(tauri::AppHandle);
impl NativeLogin {
    fn window(&self) -> Result<tauri::WebviewWindow, String> {
        self.0
            .get_webview_window(LOGIN)
            .ok_or_else(|| "登录窗口已关闭".into())
    }
}
impl auth::LoginHost for NativeLogin {
    fn start_login(&self, nonce: String) -> Result<(), String> {
        let app = self.0.clone();
        let auth = self.0.state::<Arc<auth::AuthManager>>().inner().clone();
        let builder = WebviewWindowBuilder::new(
            &self.0,
            LOGIN,
            WebviewUrl::External(Url::parse(sso::SPOC_CAS_URL).unwrap()),
        )
        .incognito(true)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_navigation(move |u| {
            if let Some(secure) = sso::upgrade_recording_url(u) {
                if let Some(w) = app.get_webview_window(LOGIN) {
                    std::thread::spawn(move || {
                        let _ = w.navigate(secure);
                    });
                }
                return false;
            }
            sso::is_school_host(u)
        });
        // Android WebView has no incognito profile. Discard previous SPOC
        // localStorage on the CAS entry before accepting a fresh response.
        #[cfg(target_os = "android")]
        let builder = builder.initialization_script(
            r#"
          if(window.top===window && location.origin==='https://spoc.buaa.edu.cn' &&
             location.pathname==='/spocnewht/cas'){
             for(const k of ['token','refreshToken','userinfo']) localStorage.removeItem(k);
          }
        "#,
        );
        #[cfg(desktop)]
        let builder = builder.title("北航统一身份认证").inner_size(1024., 760.);
        let window = builder.build().map_err(|_| "无法打开登录窗口")?;
        let closed = nonce.clone();
        let manager = auth.clone();
        window.on_window_event(move |event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                manager.closed(&closed)
            }
        });
        if !auth.waiting(&nonce) {
            let _ = window.destroy();
            return Ok(());
        }
        std::thread::spawn(move || {
            let mut last_origin = String::new();
            while auth.waiting(&nonce) {
                let current_url = match window.url() {
                    Ok(u) => u,
                    Err(_) => {
                        auth.closed(&nonce);
                        let _ = window.destroy();
                        break;
                    }
                };
                let origin_tag = format!(
                    "{}://{}{}",
                    current_url.scheme(),
                    current_url.host_str().unwrap_or_default(),
                    current_url.path()
                );
                if origin_tag != last_origin {
                    eprintln!("[buaa-login] navigated to {origin_tag}");
                    last_origin = origin_tag;
                }
                if current_url.scheme() == "https"
                    && current_url.host_str() == Some("spoc.buaa.edu.cn")
                    && !current_url.path().starts_with("/spocnewht/cas")
                {
                    let (tx, rx) = std::sync::mpsc::channel();
                    if window
                        .eval_with_callback(READ_PORTAL, move |raw| {
                            let _ = tx.send(raw);
                        })
                        .is_err()
                    {
                        auth.closed(&nonce);
                        let _ = window.destroy();
                        break;
                    }
                    if let Ok(raw) = rx.recv_timeout(std::time::Duration::from_secs(2)) {
                        if let Some(payload) = sso::PortalLoginPayload::parse_eval_result(&raw) {
                            eprintln!("[buaa-login] captured spoc portal session");
                            auth.submit(&nonce, payload);
                            break;
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
        Ok(())
    }
    fn navigate_recording(&self, u: Url) -> Result<(), String> {
        eprintln!(
            "[buaa-login] navigating recording auth host={}",
            u.host_str().unwrap_or_default()
        );
        self.window()?
            .navigate(u)
            .map_err(|_| "录播连接失败".into())
    }
    fn read_recording_cookies(&self) -> Result<Vec<(String, String, String)>, String> {
        let w = self.window()?;
        let mut result = Vec::new();
        // On WKWebView (macOS), wry's cookies_for_url checks exact domain equality and
        // misses parent-domain cookies such as `.msa.buaa.edu.cn`. Read the isolated
        // login window's cookie store directly on desktop, then apply strict allowlist
        // filtering in `sso::extract_recording_bearer`.
        #[cfg(not(target_os = "android"))]
        {
            for c in w.cookies().map_err(|_| "无法读取录播授权")? {
                if c.name() == "_token" {
                    result.push((
                        c.name().into(),
                        c.domain().unwrap_or_default().into(),
                        c.value().into(),
                    ));
                }
            }
        }
        #[cfg(target_os = "android")]
        {
            for host in [
                "msa.buaa.edu.cn",
                "buaa.edu.cn",
                "classroom.msa.buaa.edu.cn",
                "yjapi.msa.buaa.edu.cn",
                "portal.msa.buaa.edu.cn",
            ] {
                let u = Url::parse(&format!("https://{host}/")).unwrap();
                for c in w.cookies_for_url(u).map_err(|_| "无法读取录播授权")? {
                    if c.name() == "_token" {
                        result.push((
                            c.name().into(),
                            c.domain().unwrap_or(host).into(),
                            c.value().into(),
                        ));
                    }
                }
            }
        }
        Ok(result)
    }
    fn close_login(&self) {
        if let Ok(w) = self.window() {
            let _ = w.destroy();
        }
    }
}

#[cfg(desktop)]
struct NativeSaveHost(tauri::AppHandle);

#[cfg(desktop)]
impl bridge::SaveFileHost for NativeSaveHost {
    fn pick_save_path(
        &self,
        suggested_name: &str,
        initial_dir: Option<&std::path::Path>,
    ) -> Result<Option<std::path::PathBuf>, String> {
        let mut dialog = self.0.dialog().file().set_file_name(suggested_name);
        if let Some(dir) = initial_dir.filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some((_, ext)) = suggested_name.rsplit_once('.') {
            let label = match ext {
                "zip" => "ZIP 压缩包",
                "pdf" => "PDF 文档",
                "txt" => "文本文件",
                "md" => "Markdown 文档",
                _ => "导出文件",
            };
            dialog = dialog.add_filter(label, &[ext]);
        }
        let picked = dialog.blocking_save_file();
        match picked {
            None => Ok(None),
            Some(file_path) => file_path
                .into_path()
                .map(Some)
                .map_err(|_| "无法解析所选导出路径".into()),
        }
    }
}

#[cfg(desktop)]
struct NativeUpdateHost(tauri::AppHandle);

#[cfg(target_os = "macos")]
struct DmgMountGuard(std::path::PathBuf);

#[cfg(target_os = "macos")]
impl Drop for DmgMountGuard {
    fn drop(&mut self) {
        let detached = std::process::Command::new("/usr/bin/hdiutil")
            .args(["detach", "-quiet"])
            .arg(&self.0)
            .status()
            .is_ok_and(|s| s.success());
        if !detached {
            let _ = std::process::Command::new("/usr/bin/hdiutil")
                .args(["detach", "-force", "-quiet"])
                .arg(&self.0)
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(target_os = "macos")]
fn find_app_bundle_in_mount(mount_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let preferred = mount_dir.join("BUAA Learn.app");
    if preferred.is_dir() {
        return Some(preferred);
    }
    let mut bundles = Vec::new();
    for entry in std::fs::read_dir(mount_dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() && path.extension().and_then(|s| s.to_str()) == Some("app") {
            bundles.push(path);
        }
    }
    (bundles.len() == 1).then(|| bundles.remove(0))
}

#[cfg(target_os = "macos")]
fn install_macos_dmg_in_place(
    app: &tauri::AppHandle,
    dmg_path: &std::path::Path,
) -> Result<&'static str, &'static str> {
    use std::process::{Command, Stdio};

    let Some(target_app) = updates::current_macos_app_bundle() else {
        tauri_plugin_opener::open_path(dmg_path, None::<&str>).map_err(|_| "无法打开安装包镜像")?;
        return Ok("dmg");
    };
    let parent = target_app
        .parent()
        .ok_or("无法定位应用所在目录，请改用浏览器下载")?;
    let pid = std::process::id();
    let nonce = bridge::token();
    let mount_dir = std::env::temp_dir().join(format!("buaa-learn-mount-{pid}-{nonce}"));
    std::fs::create_dir_all(&mount_dir).map_err(|_| "无法创建临时挂载目录")?;

    let attach_ok = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-quiet", "-mountpoint"])
        .arg(&mount_dir)
        .arg(dmg_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !attach_ok {
        let _ = std::fs::remove_dir_all(&mount_dir);
        return Err("挂载安装包镜像失败，请稍后重试或改用浏览器下载");
    }
    let mount_guard = DmgMountGuard(mount_dir.clone());

    let source_app = find_app_bundle_in_mount(&mount_dir).ok_or("安装包内未找到 BUAA Learn.app")?;
    if !source_app.join("Contents").join("Info.plist").is_file()
        || !source_app.join("Contents").join("MacOS").is_dir()
    {
        return Err("安装包应用结构异常，请改用浏览器下载");
    }

    let staged_app = parent.join(format!(".buaa-learn-update-{pid}-{nonce}.app"));
    let copy_ok = Command::new("/usr/bin/ditto")
        .arg(&source_app)
        .arg(&staged_app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    drop(mount_guard);
    if !copy_ok {
        let _ = std::fs::remove_dir_all(&staged_app);
        return Err("复制新版本应用失败，请确认「应用程序」目录可写");
    }

    let _ = Command::new("/usr/bin/xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&staged_app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let backup_app = parent.join(format!(".buaa-learn-backup-{pid}-{nonce}.app"));
    if std::fs::rename(&target_app, &backup_app).is_err() {
        let _ = std::fs::remove_dir_all(&staged_app);
        return Err("无法替换当前应用，请确认应用位于可写目录后重试");
    }
    if std::fs::rename(&staged_app, &target_app).is_err() {
        let _ = std::fs::rename(&backup_app, &target_app);
        let _ = std::fs::remove_dir_all(&staged_app);
        return Err("切换新版本应用失败，已自动保留原版本");
    }

    // Wait for current PID to exit, remove backup bundle, then relaunch the updated app.
    let helper = r#"pid="$1"; app="$2"; bak="$3"; i=0; while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 100 ]; do sleep 0.1; i=$((i+1)); done; rm -rf "$bak"; open "$app""#;
    if Command::new("/bin/sh")
        .args(["-c", helper, "_"])
        .arg(pid.to_string())
        .arg(&target_app)
        .arg(&backup_app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_err()
    {
        let _ = std::fs::remove_dir_all(&backup_app);
        return Err("新版本已就绪，请手动重新打开 BUAA Learn");
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(350));
        handle.exit(0);
    });
    Ok("auto_restart")
}

#[cfg(desktop)]
impl bridge::UpdateInstallHost for NativeUpdateHost {
    fn launch_installer(&self, path: &std::path::Path) -> Result<&'static str, &'static str> {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            std::process::Command::new(path)
                .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
                .spawn()
                .map_err(|_| "无法启动 Windows 安装向导")?;
            let app = self.0.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                app.exit(0);
            });
            Ok("installer")
        }
        #[cfg(target_os = "macos")]
        {
            install_macos_dmg_in_place(&self.0, path)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = &self.0;
            tauri_plugin_opener::open_path(path, None::<&str>).map_err(|_| "无法打开安装包镜像")?;
            Ok("dmg")
        }
    }
}
