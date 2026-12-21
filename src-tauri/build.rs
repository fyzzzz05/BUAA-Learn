use std::{env, fs, io, path::Path};

fn main() {
    println!("cargo:rerun-if-env-changed=TAURI_ANDROID_PROJECT_PATH");
    if let Some(project) = env::var_os("TAURI_ANDROID_PROJECT_PATH") {
        configure_loopback(Path::new(&project)).expect("无法配置 Android 本地学习服务");
    }
    // Generate embedded assets once, before Cargo builds the library and tests in parallel.
    let attributes = tauri_build::Attributes::new().codegen(tauri_build::CodegenContext::new());
    tauri_build::try_build(attributes).expect("无法生成 Tauri 应用资源");
}

// The Tauri CLI generates the Android project separately. Permit cleartext
// only for the Axum listener, including in release WebViews on Android 9–16.
fn configure_loopback(project: &Path) -> io::Result<()> {
    const ATTRIBUTE: &str = r#"android:networkSecurityConfig="@xml/buaa_loopback""#;
    const CONFIG: &str = r#"<network-security-config>
    <base-config cleartextTrafficPermitted="false" />
    <domain-config cleartextTrafficPermitted="true">
        <domain includeSubdomains="false">127.0.0.1</domain>
    </domain-config>
</network-security-config>
"#;
    let main = project.join("app/src/main");
    let manifest = main.join("AndroidManifest.xml");
    let xml = fs::read_to_string(&manifest)?;
    if !xml.contains(ATTRIBUTE) {
        if xml.contains("android:networkSecurityConfig") || !xml.contains("<application") {
            return Err(io::Error::other(
                "请在现有 Android 网络配置中允许 127.0.0.1",
            ));
        }
        let updated = xml.replacen("<application", &format!("<application {ATTRIBUTE}"), 1);
        fs::write(manifest, updated)?;
    }
    let directory = main.join("res/xml");
    fs::create_dir_all(&directory)?;
    let config = directory.join("buaa_loopback.xml");
    if fs::read_to_string(&config).as_deref().ok() != Some(CONFIG) {
        fs::write(config, CONFIG)?;
    }
    Ok(())
}
