#[path = "account_service.rs"]
mod account_service;
#[path = "job_service.rs"]
pub(crate) mod job_service;
#[path = "material_cache.rs"]
pub(crate) mod material_cache;
#[path = "state_service.rs"]
mod state_service;
use account_service::{forget_password, login, login_direct, login_options, login_prepare, logout};
use catalogue_service::{course, enrich};
use job_service::{jobs, queue};
use state_service::{app_state, automation_rule, task};
#[path = "analysis_service.rs"]
mod analysis_service;
#[path = "catalogue_service.rs"]
mod catalogue_service;
#[path = "file_service.rs"]
mod file_service;
#[path = "lesson_service.rs"]
mod lesson_service;
#[path = "lesson_slides.rs"]
mod lesson_slides;
#[path = "model_service.rs"]
mod model_service;
#[path = "local_providers.rs"]
mod local_providers;
#[path = "study_memory.rs"]
mod study_memory;
pub(crate) use catalogue_service::teaching_calendar;
use catalogue_service::{apply_lesson_counts, timetable, with_teaching_calendar};
#[path = "assistant_service.rs"]
mod assistant_service;
#[path = "clues_service.rs"]
mod clues_service;
#[path = "daily_service.rs"]
pub(crate) mod daily_service;
#[path = "pack_service.rs"]
pub(crate) mod pack_service;
#[path = "search_service.rs"]
mod search_service;
use crate::auth::{AuthManager, FetchReason, Work};
use crate::cas_login::CasLoginManager;
// Authenticated loopback server. No WebView or Tauri runtime is needed to run it.
use axum::{
    body::Bytes,
    extract::{rejection::JsonRejection, Path, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{get, patch, post, put},
    Json, Router,
};
use buaa_core::{
    automation,
    store::{RecordKind as Kind, Store, StoreError},
};
use chrono::Utc;
use percent_encoding::percent_decode_str;
use rand::{distributions::Alphanumeric, rngs::OsRng, Rng};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use subtle::ConstantTimeEq;
use tokio::{fs, net::TcpListener, sync::oneshot};

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: https://resource.msa.buaa.edu.cn https://*.buaa.edu.cn; media-src 'self' https://resource.msa.buaa.edu.cn https://*.buaa.edu.cn; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";
const SESSION: &str = "buaa_local_session";

pub enum StaticAssets {
    Directory(PathBuf),
    // APK assets need not have ordinary filesystem paths.
    Bundled(HashMap<String, Bytes>),
}

pub trait SaveFileHost: Send + Sync {
    fn pick_save_path(
        &self,
        suggested_name: &str,
        initial_dir: Option<&std::path::Path>,
    ) -> Result<Option<PathBuf>, String>;
}

pub trait UpdateInstallHost: Send + Sync {
    fn launch_installer(&self, path: &std::path::Path) -> Result<&'static str, &'static str>;
}

pub struct BridgeConfig {
    pub data_directory: PathBuf,
    pub assets: StaticAssets,
    pub save_host: Option<Arc<dyn SaveFileHost>>,
    pub update_host: Option<Arc<dyn UpdateInstallHost>>,
}

impl BridgeConfig {
    pub fn new(data_directory: PathBuf) -> Self {
        Self {
            data_directory,
            assets: StaticAssets::Directory(
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../frontend/webview"),
            ),
            save_host: None,
            update_host: None,
        }
    }
}

/// Keep this handle alive while the WebView is using the bridge. Dropping it
/// also closes the shutdown channel. Never log the tokens or bootstrap URL.
pub struct BridgeHandle {
    pub addr: SocketAddr,
    pub port: u16,
    pub bootstrap_token: String,
    pub session_token: String,
    pub shutdown: oneshot::Sender<()>,
}

// Tauri moves shutdown out of BridgeHandle into managed state. Keep the
// publication with the receiver until the sender is dropped or signalled.
struct RuntimeFile {
    runtime_file: Option<PathBuf>,
    session_token: String,
}

impl RuntimeFile {
    fn publish(directory: &std::path::Path, port: u16, session_token: String) -> io::Result<Self> {
        let mut runtime_file = None;
        if !cfg!(any(target_os = "ios", target_os = "android")) {
            let path = directory.join(buaa_core::workspace::BRIDGE_FILENAME);
            let mut temp = tempfile::NamedTempFile::new_in(directory)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                temp.as_file()
                    .set_permissions(std::fs::Permissions::from_mode(0o600))?;
            }
            serde_json::to_writer(
                &mut temp,
                &json!({"port":port,"token":session_token,"pid":std::process::id()}),
            )?;
            temp.persist(&path)?;
            runtime_file = Some(path);
        }
        Ok(Self {
            runtime_file,
            session_token,
        })
    }
}

impl Drop for RuntimeFile {
    fn drop(&mut self) {
        let Some(path) = &self.runtime_file else {
            return;
        };
        let current = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        if current.is_some_and(|v| v["token"] == self.session_token) {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Bridge {
    addr: SocketAddr,
    bootstrap_token: String,
    consumed: AtomicBool,
    session_token: String,
    data_directory: PathBuf,
    store: Arc<Mutex<Store>>,
    sync: crate::auth::SyncService,
    auth: Arc<AuthManager>,
    cas: CasLoginManager,
    assets: StaticAssets,
    assistant_runs: assistant_service::Runs,
    refinements: Arc<clues_service::Refinements>,
    pack_runs: Mutex<HashMap<(String, String), Value>>,
    save_host: Option<Arc<dyn SaveFileHost>>,
    update_host: Option<Arc<dyn UpdateInstallHost>>,
    updates: Arc<crate::updates::UpdateManager>,
}

type Shared = Arc<Bridge>;

pub(crate) fn token() -> String {
    OsRng
        .sample_iter(Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}

pub async fn start_bridge(
    config: BridgeConfig,
    auth: Arc<AuthManager>,
) -> io::Result<BridgeHandle> {
    start_with_refinements(config, auth, Default::default(), Default::default()).await
}

async fn start_with_refinements(
    config: BridgeConfig,
    auth: Arc<AuthManager>,
    refinements: Arc<clues_service::Refinements>,
    cas: CasLoginManager,
) -> io::Result<BridgeHandle> {
    let assets = match config.assets {
        StaticAssets::Directory(path) => StaticAssets::Directory(fs::canonicalize(path).await?),
        bundled => bundled,
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let addr = listener.local_addr()?;
    let (shutdown, stop) = oneshot::channel();
    let handle = BridgeHandle {
        addr,
        port: addr.port(),
        bootstrap_token: token(),
        session_token: token(),
        shutdown,
    };
    let runtime = RuntimeFile::publish(
        &config.data_directory,
        handle.port,
        handle.session_token.clone(),
    )?;
    let (tx, events) = tokio::sync::mpsc::unbounded_channel();
    let state = Arc::new(Bridge {
        sync: crate::auth::SyncService::new(auth.clone(), Some(tx)),
        addr,
        bootstrap_token: handle.bootstrap_token.clone(),
        consumed: AtomicBool::new(false),
        session_token: handle.session_token.clone(),
        data_directory: config.data_directory,
        store: auth.db.clone(),
        auth,
        cas,
        assets,
        assistant_runs: Default::default(),
        refinements,
        pack_runs: Mutex::new(HashMap::new()),
        save_host: config.save_host,
        update_host: config.update_host,
        updates: Arc::new(crate::updates::UpdateManager::default()),
    });
    analysis_service::listen(&state, events);
    daily_service::timer(Arc::downgrade(&state));
    let app = Router::new()
        .route("/api/today", get(daily_service::today))
        .route("/api/today/read", post(daily_service::read))
        .route("/api/today/progress", put(daily_service::progress))
        .route(
            "/api/notifications/settings",
            get(daily_service::settings).put(daily_service::save),
        )
        .route("/api/notifications", get(daily_service::notifications))
        .route(
            "/api/notifications/read",
            post(daily_service::read_notifications),
        )
        .route("/api/automations/run-due", post(daily_service::run))
        .route("/api/automations/backfill", post(daily_service::backfill))
        .route("/api/search", get(search_service::search))
        .route(
            "/api/search/history",
            axum::routing::delete(search_service::clear),
        )
        .route(
            "/api/bookmarks",
            get(search_service::list).post(search_service::save),
        )
        .route(
            "/api/bookmarks/{id}",
            axum::routing::delete(search_service::remove),
        )
        .route("/api/app/info", get(app_info))
        .route("/api/diagnostics/school", get(school_diagnostics))
        .route("/api/app/check-update", post(check_update))
        .route("/api/app/update/status", get(update_status))
        .route("/api/app/update/download", post(update_download))
        .route("/api/app/update/cancel", post(update_cancel))
        .route("/api/app/update/install", post(update_install))
        .route("/api/app/open-data-dir", post(open_data_dir))
        .route(
            "/api/app/slide-cache",
            get(slide_cache_stats).delete(clear_slide_cache),
        )
        .route("/api/state", get(app_state))
        .route(
            "/api/timetable/sync",
            post(|State(s): State<Shared>| queue(s, Work::Timetable)),
        )
        .route(
            "/api/courses/{course_id}/batch-fetch",
            get(pack_service::progress).post(pack_service::batch),
        )
        .route("/api/clues", get(clues_service::list))
        .route(
            "/api/clues/refine",
            get(clues_service::refine_status).post(clues_service::refine_start),
        )
        .route("/api/clues/{id}", patch(clues_service::edit))
        .route("/api/clues/{id}/to-task", post(clues_service::to_task))
        .route("/api/courses/{course_id}/pack", get(pack_service::preview))
        .route(
            "/api/courses/{course_id}/pack/config",
            put(pack_service::configure),
        )
        .route(
            "/api/courses/{course_id}/pack/export",
            post(pack_service::export),
        )
        .route(
            "/api/courses/{course_id}/pack/run",
            get(pack_service::pipeline::run_status).post(pack_service::pipeline::run_start),
        )
        .route(
            "/api/courses/{course_id}/pack/download/{artifact_id}",
            get(pack_service::download),
        )
        .route("/api/courses/{course_id}", get(course))
        .route(
            "/api/lessons/{lesson_id}/slides/export",
            post(lesson_slides::export),
        )
        .route(
            "/api/lessons/{lesson_id}/slides/pdf",
            get(lesson_slides::download),
        )
        .route("/api/tasks/{task_id}", patch(task))
        .route("/api/courses/{course_id}/automation", put(automation_rule))
        .merge(assistant_service::routes())
        .merge(model_service::routes())
        .merge(local_providers::routes())
        .merge(study_memory::routes())
        .merge(lesson_service::routes())
        .merge(file_service::routes())
        .route("/api/jobs", get(jobs))
        .route("/api/auth/login", post(login))
        .route("/api/auth/login/prepare", post(login_prepare))
        .route("/api/auth/login/captcha", post(login_prepare))
        .route("/api/auth/login/options", post(login_options))
        .route("/api/auth/login/forget", post(forget_password))
        .route("/api/auth/login/direct", post(login_direct))
        .route("/api/auth/logout", post(logout))
        .route(
            "/api/sync",
            post(|State(s): State<Shared>| queue(s, Work::Sync)),
        )
        .route(
            "/api/courses/{course_id}/sync",
            post(|State(s): State<Shared>, Path(id): Path<String>| queue(s, Work::Course(id))),
        )
        .route(
            "/api/lessons/{lesson_id}/open",
            post(|State(s): State<Shared>, Path(id): Path<String>| {
                queue(s, Work::Materials(id, FetchReason::Open))
            }),
        )
        .route(
            "/api/lessons/{lesson_id}/materials",
            post(|State(s): State<Shared>, Path(id): Path<String>| {
                queue(s, Work::Materials(id, FetchReason::Refresh))
            }),
        )
        .fallback_service(get(static_file).with_state(state.clone()))
        .layer(middleware::from_fn_with_state(state.clone(), boundary))
        .with_state(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = stop.await;
                drop(runtime);
            })
            .await;
    });
    Ok(handle)
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(first)
}

fn matches_token(candidate: &str, secret: &str) -> bool {
    candidate.as_bytes().ct_eq(secret.as_bytes()).into()
}

fn authenticated(headers: &HeaderMap, secret: &str) -> bool {
    single_header(headers, "x-buaa-desktop").is_some_and(|value| matches_token(value, secret))
        || headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|h| h.to_str().ok())
            .flat_map(|cookies| cookies.split(';'))
            .filter_map(|cookie| cookie.trim().split_once('='))
            .any(|(name, value)| name == SESSION && matches_token(value, secret))
}

fn forbidden(detail: &str) -> Response {
    (StatusCode::FORBIDDEN, Json(json!({"detail":detail}))).into_response()
}

fn authorize(state: &Bridge, req: &Request) -> Option<Response> {
    let headers = req.headers();
    let host = single_header(headers, "host").unwrap_or_default();
    let deny = || Some(forbidden("请通过 BUAA Learn 应用访问"));
    if host != state.addr.to_string() && host != format!("localhost:{}", state.addr.port()) {
        return deny();
    }
    let path = req.uri().path();
    if path == "/bootstrap" {
        let candidate = req
            .uri()
            .query()
            .and_then(|s| s.strip_prefix("token="))
            .unwrap_or_default();
        if req.method() != Method::GET
            || !matches_token(candidate, &state.bootstrap_token)
            || state.consumed.swap(true, Ordering::AcqRel)
        {
            return deny();
        }
        let cookie = format!(
            "{SESSION}={}; HttpOnly; SameSite=Strict; Path=/",
            state.session_token
        );
        return Some(([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response());
    }
    if !authenticated(headers, &state.session_token) {
        return deny();
    }
    if path.starts_with("/api/")
        && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
    {
        let valid_origin = !headers.contains_key(header::ORIGIN)
            || single_header(headers, "origin").is_some_and(|origin| {
                origin == format!("http://{host}") || origin == format!("https://{host}")
            });
        if single_header(headers, "x-buaa-local") != Some("1") || !valid_origin {
            return Some(forbidden("请通过本地学习页面发起操作"));
        }
    }
    None
}

async fn boundary(State(state): State<Shared>, req: Request, next: Next) -> Response {
    let mut response = match authorize(&state, &req) {
        Some(response) => response,
        None => next.run(req).await,
    };
    let headers = response.headers_mut();
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    response
}

async fn static_file(State(state): State<Shared>, uri: Uri) -> Result<Response, StatusCode> {
    let missing = StatusCode::NOT_FOUND;
    let decoded = percent_decode_str(uri.path())
        .decode_utf8()
        .map_err(|_| missing)?;
    let name = match decoded.as_ref() {
        "/" => "index.html",
        path => path.strip_prefix('/').ok_or(missing)?,
    };
    if name.contains(['\\', ':', '\0'])
        || name.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(missing);
    }
    let bytes = match &state.assets {
        StaticAssets::Directory(root) => {
            let path = fs::canonicalize(root.join(name))
                .await
                .map_err(|_| missing)?;
            if !path.starts_with(root) || !fs::metadata(&path).await.is_ok_and(|m| m.is_file()) {
                return Err(missing);
            }
            Bytes::from(fs::read(path).await.map_err(|_| missing)?)
        }
        StaticAssets::Bundled(files) => files.get(name).cloned().ok_or(missing)?,
    };
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    Ok(([(header::CONTENT_TYPE, mime.to_string())], bytes).into_response())
}

fn cli_binary_path() -> Option<std::path::PathBuf> {
    if !cfg!(desktop) {
        return None;
    }
    let name = if cfg!(windows) {
        "buaa-learn-cli.exe"
    } else {
        "buaa-learn-cli"
    };
    let sibling = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(name));
    let dev = ["release", "debug"]
        .into_iter()
        .filter(|_| cfg!(debug_assertions))
        .map(|profile| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../native/cli/target")
                .join(profile)
                .join(name)
        });
    let path = std::env::var_os("PATH").unwrap_or_default();
    sibling
        .into_iter()
        .chain(dev)
        .chain(
            std::env::split_paths(&path)
                .filter(|dir| !dir.as_os_str().is_empty())
                .map(|dir| dir.join(name)),
        )
        .find(|candidate| candidate.is_file())
        .and_then(|candidate| std::path::absolute(candidate).ok())
}

async fn app_info(State(state): State<Shared>) -> Json<Value> {
    let cli = cli_binary_path();
    Json(json!({
        "cli_available":cli.is_some(), "cli_binary_path":cli,
        "version":env!("CARGO_PKG_VERSION"), "runtime":"tauri",
        "platform":std::env::consts::OS, "arch":crate::updates::arch(),
        "can_open_data_dir":cfg!(desktop),
        "can_pick_save_path":state.save_host.is_some()
    }))
}

async fn school_diagnostics(State(state): State<Shared>) -> ApiResult {
    let auth_raw = state.auth.status();
    let auth_message = buaa_core::network::redact_diagnostic_text(
        auth_raw["message"].as_str().unwrap_or_default(),
    );
    let auth = json!({
        "state": auth_raw["state"],
        "logged_in": auth_raw["logged_in"],
        "recording_authorized": auth_raw["recording_authorized"],
        "message": auth_message,
    });
    let school_events = buaa_core::network::recent_school_diagnostics();
    database(state, move |store, owner, _| {
        let mut failed_jobs: Vec<Value> = if owner.is_empty() {
            Vec::new()
        } else {
            store
                .list(owner, Kind::Job)?
                .into_iter()
                .filter(|job| matches!(job["status"].as_str(), Some("failed" | "interrupted")))
                .collect()
        };
        failed_jobs.sort_by(|a, b| {
            b["updated_at"]
                .as_str()
                .unwrap_or_default()
                .cmp(a["updated_at"].as_str().unwrap_or_default())
        });
        let failed_jobs: Vec<Value> = failed_jobs
            .into_iter()
            .take(10)
            .map(|job| {
                let message = buaa_core::network::redact_diagnostic_text(
                    job["message"].as_str().unwrap_or_default(),
                );
                let mut item = json!({
                    "kind": job["kind"].as_str().unwrap_or_default(),
                    "status": job["status"].as_str().unwrap_or_default(),
                    "updated_at": job["updated_at"].as_str().unwrap_or_default(),
                    "message": message,
                });
                if let Some(label) = job["target_label"]
                    .as_str()
                    .map(buaa_core::network::redact_diagnostic_text)
                    .filter(|s| !s.is_empty())
                {
                    item["target_label"] = json!(label);
                }
                item
            })
            .collect();
        Ok(json!({
            "auth": auth,
            "failed_jobs": failed_jobs,
            "school_events": school_events,
        }))
    })
    .await
}

async fn check_update(State(state): State<Shared>) -> ApiResult {
    crate::updates::check(&state.updates, &state.data_directory)
        .await
        .map(Json)
        .map_err(|msg| ApiError(StatusCode::BAD_GATEWAY, msg))
}

async fn update_status(State(state): State<Shared>) -> Json<Value> {
    Json(state.updates.status())
}

async fn update_download(State(state): State<Shared>) -> ApiResult {
    if !state.updates.has_target() {
        crate::updates::check(&state.updates, &state.data_directory)
            .await
            .map_err(|msg| ApiError(StatusCode::BAD_GATEWAY, msg))?;
    }
    state
        .updates
        .start_download(state.data_directory.clone())
        .map(Json)
        .map_err(|msg| ApiError(StatusCode::BAD_REQUEST, msg))
}

async fn update_cancel(State(state): State<Shared>) -> Json<Value> {
    Json(state.updates.cancel())
}

async fn update_install(State(state): State<Shared>) -> ApiResult {
    let Some(host) = state.update_host.clone() else {
        return Err(ApiError(
            StatusCode::NOT_IMPLEMENTED,
            "当前平台暂不支持应用内拉起安装程序",
        ));
    };
    let updates = state.updates.clone();
    let root = state.data_directory.clone();
    tokio::task::spawn_blocking(move || {
        let path = updates
            .verified_installer(&root)
            .map_err(|msg| ApiError(StatusCode::BAD_REQUEST, msg))?;
        let mode = host
            .launch_installer(&path)
            .map_err(|msg| ApiError(StatusCode::INTERNAL_SERVER_ERROR, msg))?;
        Ok(json!({
            "ok": true,
            "install_mode": mode
        }))
    })
    .await
    .map_err(|_| INTERNAL)?
    .map(Json)
}

async fn open_data_dir(State(state): State<Shared>) -> ApiResult {
    if !cfg!(desktop) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "移动端不支持打开数据目录",
        ));
    }
    // Only the canonical directory captured at startup. Never accept a client path.
    let root = &state.data_directory;
    if !root.is_dir() || fs::canonicalize(root).await.map_err(|_| INTERNAL)? != *root {
        return Err(INTERNAL);
    }
    tauri_plugin_opener::open_path(root, None::<&str>)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "无法打开数据目录"))?;
    Ok(Json(json!({"ok":true})))
}

async fn slide_cache_stats(State(state): State<Shared>) -> ApiResult {
    let root = state.data_directory.clone();
    read_account(state, move |_, owner| {
        let (bytes, files) = material_cache::slide_cache_stats(&root, owner);
        Ok(json!({"bytes": bytes, "files": files}))
    })
    .await
    .map(Json)
}

async fn clear_slide_cache(State(state): State<Shared>) -> ApiResult {
    let root = state.data_directory.clone();
    account(state, move |_, owner| {
        let (cleared_bytes, cleared_files) =
            material_cache::clear_slide_cache(&root, owner).map_err(|_| INTERNAL)?;
        Ok(json!({
            "ok": true,
            "cleared_bytes": cleared_bytes,
            "cleared_files": cleared_files,
            "bytes": 0,
            "files": 0,
        }))
    })
    .await
}

pub(crate) struct ApiError(StatusCode, &'static str);
const MISSING: ApiError = ApiError(StatusCode::NOT_FOUND, "未找到本地记录");
const INTERNAL: ApiError = ApiError(StatusCode::INTERNAL_SERVER_ERROR, "本地数据操作失败");

impl From<JsonRejection> for ApiError {
    fn from(error: JsonRejection) -> Self {
        Self(error.status(), "请求内容格式不正确")
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::InvalidTask | StoreError::InvalidIdentifier => MISSING,
            _ => INTERNAL,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"detail":self.1}))).into_response()
    }
}

type ApiResult = Result<Json<Value>, ApiError>;

// Resolve the owner inside the same lock as the operation. An offline profile
// may read its cached records, but callers can never select a different owner.
async fn database<T: Send + 'static>(
    state: Shared,
    operation: impl FnOnce(&mut Store, &str, &str) -> Result<T, ApiError> + Send + 'static,
) -> Result<Json<T>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let mut store = state.store.lock().map_err(|_| INTERNAL)?;
        let profile = store.get_setting("profile")?;
        let owner = profile["owner"].as_str().unwrap_or_default().trim();
        let name = profile["name"].as_str().unwrap_or_default();
        operation(&mut store, owner, name).map(Json)
    })
    .await
    .map_err(|_| INTERNAL)?
}

async fn read_account<T: Send + 'static>(
    s: Shared,
    read: impl FnOnce(&Store, &str) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    let Json((snapshot, owner)) = database(s, |db, o, _| {
        if o.is_empty() {
            return Err(UNAUTHORIZED_OWNER);
        }
        Ok((db.read_snapshot()?, o.to_owned()))
    })
    .await?;
    tokio::task::spawn_blocking(move || read(&snapshot, &owner))
        .await
        .map_err(|_| INTERNAL)?
}

const UNAUTHORIZED_OWNER: ApiError = ApiError(StatusCode::UNAUTHORIZED, "请先登录北航统一身份认证");
async fn account(
    state: Shared,
    operation: impl FnOnce(&mut Store, &str) -> Result<Value, ApiError> + Send + 'static,
) -> ApiResult {
    database(state, move |store, owner, _| {
        if owner.is_empty() {
            return Err(UNAUTHORIZED_OWNER);
        }
        operation(store, owner)
    })
    .await
}

fn rows(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
