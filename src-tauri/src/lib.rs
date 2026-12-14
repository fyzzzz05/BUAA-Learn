pub mod bridge;
pub mod transport;

use bridge::{BridgeConfig, StaticAssets};
use buaa_core::store::Store;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use url::Url;

fn app_context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = app_context();
    let assets = bundled_assets(&context);
    tauri::Builder::default()
        .setup(move |app| {
            let data_directory = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_directory)?;
            let store = Store::open(&data_directory.join("buaa.sqlite3"))?;
            let config = BridgeConfig {
                data_directory,
                store,
                assets,
            };
            let handle = tauri::async_runtime::block_on(bridge::start_bridge(config))?;
            let mut url = Url::parse(&format!("http://{}/bootstrap", handle.addr))?;
            url.query_pairs_mut()
                .append_pair("token", &handle.bootstrap_token);
            let origin = url.origin();
            app.manage(handle.shutdown);
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .on_navigation(move |target| target.origin() == origin);
            #[cfg(desktop)]
            let window = window.title("BUAA Learn").inner_size(1200.0, 800.0);
            window.build()?;
            Ok(())
        })
        .run(context)
        .expect("无法启动 BUAA Learn");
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
        include_bytes!("../../buaa_agent/static/app.js")
    );
    assert_eq!(
        &files["app.css"][..],
        include_bytes!("../../buaa_agent/static/app.css")
    );
}
