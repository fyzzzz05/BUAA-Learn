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
use crate::auth::{AuthManager, Work};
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

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: https://resource.msa.buaa.edu.cn; media-src 'self' https://resource.msa.buaa.edu.cn; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";
const SESSION: &str = "buaa_local_session";

pub enum StaticAssets {
    Directory(PathBuf),
    // APK assets need not have ordinary filesystem paths.
    Bundled(HashMap<String, Bytes>),
}

pub struct BridgeConfig {
    pub data_directory: PathBuf,
    pub assets: StaticAssets,
}

impl BridgeConfig {
    pub fn new(data_directory: PathBuf) -> Self {
        Self {
            data_directory,
            assets: StaticAssets::Directory(
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../buaa_agent/static"),
            ),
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

struct Bridge {
    addr: SocketAddr,
    bootstrap_token: String,
    consumed: AtomicBool,
    session_token: String,
    data_directory: PathBuf,
    store: Arc<Mutex<Store>>,
    auth: Arc<AuthManager>,
    cas: CasLoginManager,
    assets: StaticAssets,
    assistant_runs: assistant_service::Runs,
    refinements: Arc<clues_service::Refinements>,
    pack_runs: Mutex<HashMap<(String, String), Value>>,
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
    let state = Arc::new(Bridge {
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
    });
    clues_service::listen(&state);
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
        .route("/api/desktop/health", get(health))
        .route("/api/app/info", get(app_info))
        .route("/api/app/check-update", post(check_update))
        .route("/api/app/open-data-dir", post(open_data_dir))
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
            get(pack_service::run_status).post(pack_service::run_start),
        )
        .route(
            "/api/courses/{course_id}/pack/download/{artifact_id}",
            get(pack_service::download),
        )
        .route("/api/courses/{course_id}", get(course))
        .route("/api/lessons/{lesson_id}", get(lesson))
        .route("/api/lessons/{lesson_id}/subtitles.vtt", get(subtitles))
        .route(
            "/api/lessons/{lesson_id}/slides/export",
            post(pack_service::slides::export),
        )
        .route(
            "/api/lessons/{lesson_id}/slides/pdf",
            get(pack_service::slides::download),
        )
        .route("/api/tasks/{task_id}", patch(task))
        .route("/api/courses/{course_id}/automation", put(automation_rule))
        .merge(assistant_service::routes())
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
            post(|State(s): State<Shared>, Path(id): Path<String>| queue(s, Work::OpenLesson(id))),
        )
        .route(
            "/api/lessons/{lesson_id}/materials",
            post(|State(s): State<Shared>, Path(id): Path<String>| queue(s, Work::Materials(id))),
        )
        .fallback_service(get(static_file).with_state(state.clone()))
        .layer(middleware::from_fn_with_state(state.clone(), boundary))
        .with_state(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stop.await;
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

async fn app_info() -> Json<Value> {
    Json(json!({
        "version":env!("CARGO_PKG_VERSION"), "runtime":"tauri",
        "platform":std::env::consts::OS, "arch":crate::updates::arch(),
        "can_open_data_dir":cfg!(desktop)
    }))
}

async fn check_update() -> ApiResult {
    crate::updates::check()
        .await
        .map(Json)
        .map_err(|msg| ApiError(StatusCode::BAD_GATEWAY, msg))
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

async fn health(State(state): State<Shared>) -> Json<Value> {
    Json(
        json!({"status":"ready","version":env!("CARGO_PKG_VERSION"),"runtime":"tauri-rust",
        "data_directory":state.data_directory}),
    )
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

// Use the same teaching calendar as the existing Python and macOS clients.
// A rolling schedule can begin mid-semester, so its first row isn't week one.
fn with_teaching_calendar(mut data: Value, semester: &Value) -> Value {
    if data["start"].is_string() && data["weeks"].is_number() {
        return data;
    }
    let (start, weeks) = match semester["id"].as_str() {
        Some("2026-20271") => ("2026-09-07", 19),
        Some("2026-20272") => ("2027-03-01", 18),
        Some("2026-20273") => ("2027-07-05", 8),
        _ => return data,
    };
    data["start"] = json!(start);
    data["weeks"] = json!(weeks);
    data
}

fn timetable(
    store: &Store,
    owner: &str,
    semester: &Value,
    schedule: &Value,
) -> Result<Value, StoreError> {
    let synced = |v: &Value| {
        v["synced_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    };
    if let Some(mut cached) = store.get(owner, Kind::Meta, "semester_schedule")? {
        if cached["semester"] == semester["id"] && cached["rows"].is_array() {
            // The rolling sync may have fresher dates than the last full term sync.
            // Replace whole days (including parallel classes), retaining other weeks.
            if schedule["semester"] == semester["id"] && synced(schedule) > synced(&cached) {
                let fresh = rows(&schedule["rows"]);
                let dates: std::collections::HashSet<_> =
                    fresh.iter().filter_map(|r| r["date"].as_str()).collect();
                let current = cached["rows"].as_array_mut().unwrap();
                current.retain(|row| {
                    !row["date"]
                        .as_str()
                        .is_some_and(|date| dates.contains(date))
                });
                current.extend_from_slice(fresh);
                current.sort_by(|a, b| a["date"].as_str().cmp(&b["date"].as_str()));
            }
            cached["complete"] = json!(true);
            return Ok(cached);
        }
    }
    let recent = store
        .get(owner, Kind::Meta, "automation_schedule")?
        .unwrap_or_default();
    // Electron saved only the current week in an unscoped schedule, just
    // after saving the rolling window. A newer native sync covers both.
    let newer_native = schedule["semester"].is_string() && synced(schedule) > synced(&recent);
    let candidates = if newer_native {
        [schedule, &recent]
    } else {
        [&recent, schedule]
    };
    let fallback = candidates
        .into_iter()
        .find(|v| {
            v["rows"].is_array()
                && (v["semester"].is_null() || v["semester"] == semester["id"])
                && (v["synced_at"].is_string() || !rows(&v["rows"]).is_empty())
        })
        .unwrap_or(&Value::Null);
    Ok(json!({"rows":rows(&fallback["rows"]),"complete":false,"synced_at":fallback["synced_at"]}))
}

async fn login(State(s): State<Shared>) -> Result<(StatusCode, Json<Value>), ApiError> {
    tokio::task::spawn_blocking(move || {
        s.auth.start_login();
        (StatusCode::ACCEPTED, Json(s.auth.status()))
    })
    .await
    .map_err(|_| INTERNAL)
}
async fn login_prepare(State(s): State<Shared>) -> ApiResult {
    tokio::task::spawn_blocking(move || {
        s.cas
            .prepare()
            .map(Json)
            .map_err(|msg| ApiError(StatusCode::BAD_GATEWAY, msg))
    })
    .await
    .map_err(|_| INTERNAL)?
}

async fn login_options(State(s): State<Shared>) -> ApiResult {
    let can_remember_password = s.auth.vault.supported();
    database(s, move |db, _, _| {
        let p = db.get_setting("profile")?;
        let username = p["saved_login"]["username"].as_str().filter(|_| can_remember_password);
        Ok(json!({"username": username, "auto_login":p["auto_login"] == true, "can_remember_password":can_remember_password}))
    })
    .await
}

async fn forget_password(State(s): State<Shared>) -> ApiResult {
    let auth = s.auth.clone();
    database(s, move |db, _, _| {
        let mut p = db.get_setting("profile")?;
        if let Some(slot) = p["saved_login"]["slot"]
            .as_str()
            .filter(|_| auth.vault.supported())
        {
            auth.vault.write(slot, None).map_err(|_| {
                ApiError(StatusCode::INTERNAL_SERVER_ERROR, "无法删除系统保存的密码")
            })?;
            p["saved_login"] = Value::Null;
            p["auto_login"] = json!(false);
            db.set_setting("profile", &p)?;
        }
        Ok(json!({}))
    })
    .await
}

#[derive(Deserialize)]
struct DirectLogin {
    #[serde(default)]
    use_saved: bool,
    #[serde(default)]
    remember_password: bool,
    #[serde(default)]
    auto_login: bool,
    username: Option<String>,
    password: Option<String>,
    challenge_id: Option<String>,
    captcha: Option<String>,
}
async fn login_direct(
    State(s): State<Shared>,
    body: Result<Json<DirectLogin>, JsonRejection>,
) -> ApiResult {
    let Json(input) = body?;
    let username = input.username.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        // Session restoration does not require a reusable password on macOS.
        // Enforce this here as older clients may still submit both vault flags.
        let can_remember = s.auth.vault.supported();
        let remember = can_remember && input.remember_password;
        let mut options = json!({"auto_login":input.auto_login && (!can_remember || remember)});
        let password = if input.use_saved {
            if !remember {
                return Err(ApiError(StatusCode::BAD_REQUEST, "请重新输入密码"));
            }
            let p = s.store.lock().unwrap().get_setting("profile")?;
            let saved = &p["saved_login"];
            let slot = saved["slot"]
                .as_str()
                .filter(|_| saved["username"] == username.trim())
                .ok_or(ApiError(StatusCode::BAD_REQUEST, "请重新输入密码"))?;
            options["saved_login"] = saved.clone();
            let Ok(password) = s.auth.vault.read(slot) else {
                s.auth
                    .disable_auto_login(Some(slot))
                    .map_err(|_| INTERNAL)?;
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "无法读取保存的密码，请重新输入",
                ));
            };
            password
        } else {
            input.password.unwrap_or_default()
        };
        if username.trim().is_empty() || password.is_empty() {
            return Err(ApiError(StatusCode::BAD_REQUEST, "请输入学号和密码"));
        }
        if remember && !input.use_saved {
            options["saved_login"] = json!({"username":username.trim(),"slot":token()});
        }
        let result = s
            .cas
            .submit_direct(
                &s.auth,
                &username,
                &password,
                input.challenge_id.as_deref().unwrap_or_default(),
                input.captcha.as_deref().unwrap_or_default(),
                &options,
            )
            .unwrap_or_else(|error| json!({"status":"error","error":error}));
        Ok(Json(result))
    })
    .await
    .map_err(|_| INTERNAL)?
}

async fn logout(State(s): State<Shared>) -> ApiResult {
    tokio::task::spawn_blocking(move || {
        s.auth.logout();
        Json(s.auth.status())
    })
    .await
    .map_err(|_| INTERNAL)
}
async fn queue(s: Shared, w: Work) -> Result<(StatusCode, Json<Value>), ApiError> {
    tokio::task::spawn_blocking(move || {
        s.auth
            .enqueue(w)
            .map(|v| (StatusCode::ACCEPTED, Json(v)))
            .map_err(|m| ApiError(StatusCode::UNAUTHORIZED, m))
    })
    .await
    .map_err(|_| INTERNAL)?
}
// Use the same account's catalogue as the lesson list. A missing catalogue
// is not evidence of zero recordings (e.g. before the first course sync).
fn apply_lesson_counts(courses: &mut [Value], lessons: &[Value]) {
    let mut counts = HashMap::new();
    for lesson in lessons {
        if let Some(id) = lesson["course_id"].as_str() {
            let (total, recordings) = counts.entry(id).or_insert((0usize, 0usize));
            *total += 1;
            *recordings += usize::from(lesson["has_recording"] == true);
        }
    }
    for course in courses {
        if let Some((total, recordings)) = course["id"].as_str().and_then(|id| counts.get(id)) {
            course["lesson_count"] = json!(total);
            course["recording_count"] = json!(recordings);
        }
    }
}

async fn app_state(State(state): State<Shared>) -> ApiResult {
    let auth = state.auth.status();
    let root = state.data_directory.clone();
    let manager = state.auth.clone();
    let Json(mut snapshot) = database(state, move |store, owner, name| {
        if auth["profile"]["owner"].as_str().unwrap_or_default()!=owner{return Err(ApiError(StatusCode::CONFLICT,"账户已切换，请重试"))}
        let model = assistant_service::settings(store,owner)?;
        let mut result = json!({
            "auth":auth,
            "semester":{}, "courses":[], "schedule":{"rows":[]}, "timetable":{"rows":[],"complete":false},
            "jobs":[], "automations":[], "tasks":[], "notices":[],
            "model":assistant_service::config(&root,&model,owner)
        });
        if owner.is_empty() {
            return Ok(result);
        }
        result["auth"]["profile"] = json!({"owner":owner,"name":name});
        let semester = store.get(owner, Kind::Meta, "semester")?.filter(Value::is_object).unwrap_or_else(|| json!({}));
        let mut courses = store.list(owner, Kind::Course)?;
        if let Some(id) = semester["id"].as_str() {
            courses.retain(|c| c["semester"] == id);
        }
        apply_lesson_counts(&mut courses, &store.list(owner, Kind::Lesson)?);
        courses.sort_by_key(|c| (std::cmp::Reverse(c["recording_count"].as_u64().unwrap_or(0)),
            c["code"].as_str().unwrap_or_default().to_owned()));
        let schedule = store.get(owner, Kind::Meta, "schedule")?.filter(|v| v["rows"].is_array()).unwrap_or_else(|| json!({"rows":[]}));
        result["timetable"] = with_teaching_calendar(timetable(store, owner, &semester, &schedule)?, &semester);
        result["schedule"] = schedule;
        result["semester"] = semester;
        result["courses"] = Value::Array(courses);
        let (mut active, recent): (Vec<_>, Vec<_>) = store.list(owner, Kind::Job)?.into_iter()
            .partition(|job| matches!(job["status"].as_str(), Some("queued" | "running")));
        active.extend(recent.into_iter().take(30));
        result["jobs"] = Value::Array(active);
        result["automations"] = Value::Array(store.list(owner, Kind::Automation)?);
        let mut tasks = store.list(owner, Kind::Task)?;
        tasks.retain(|task| task["superseded"] != true);
        result["tasks"] = Value::Array(tasks);
        let mut notices = Vec::new();
        for group in store.list_notice_groups(owner)? {
            for point in rows(&group["notices"]).iter().filter(|v| v.is_object()) {
                let mut notice = point.clone();
                for key in ["course_id","course_name","lesson_id","lesson_title"] {
                    notice[key] = group[key].clone();
                }
                notices.push(notice);
            }
        }
        result["notices"] = Value::Array(notices);
        Ok(result)
    }).await?;
    // A job may have finished while the blocking database read was queued.
    let latest = manager.status();
    if latest["profile"]["owner"] != snapshot["auth"]["profile"]["owner"] {
        return Err(ApiError(StatusCode::CONFLICT, "账户已切换，请重试"));
    }
    for k in ["state", "message", "logged_in", "recording_authorized"] {
        snapshot["auth"][k] = latest[k].clone()
    }
    Ok(Json(snapshot))
}

fn titles<'a>(items: impl Iterator<Item = &'a Value>) -> String {
    items
        .take(3)
        .filter_map(|v| v["title"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn enrich(lesson: &mut Value, analysis: &Value, material: &Value) {
    let mut sections = rows(&analysis["sections"])
        .iter()
        .filter(|s| s["kind"] != "gap")
        .peekable();
    let chapters = rows(&material["platform_chapters"]);
    let summary = &material["platform_summary"];
    let brief = if sections.peek().is_some() {
        titles(sections)
    } else if let Some(text) = summary["overview"].as_str().filter(|s| !s.is_empty()) {
        text.chars().take(80).collect()
    } else {
        titles(chapters.iter())
    };
    let keywords = rows(&summary["keywords"])
        .iter()
        .filter_map(Value::as_str)
        .take(4)
        .collect::<Vec<_>>();
    if !brief.is_empty() {
        lesson["brief"] = json!(brief);
    }
    if !keywords.is_empty() {
        lesson["keywords"] = json!(keywords);
    }
    lesson["has_platform_summary"] =
        json!(!chapters.is_empty() || summary.as_object().is_some_and(|o| !o.is_empty()));
    lesson["has_materials"] = json!(!material.is_null());
    lesson["has_analysis"] = json!(!analysis.is_null());
    if lesson["duration"].is_null() && lesson["duration_seconds"].is_number() {
        lesson["duration"] = lesson["duration_seconds"].clone();
    }
    if lesson["teacher"].is_null() && lesson["teachers"].is_string() {
        lesson["teacher"] = lesson["teachers"].clone();
    }
}

async fn course(State(state): State<Shared>, Path(id): Path<String>) -> ApiResult {
    account(state, move |store, owner| {
        let mut course = store.get(owner, Kind::Course, &id)?.ok_or(MISSING)?;
        let mut lessons = store.list(owner, Kind::Lesson)?;
        lessons.retain(|lesson| lesson["course_id"] == id);
        apply_lesson_counts(std::slice::from_mut(&mut course), &lessons);
        lessons.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
        for item in &mut lessons {
            let lesson_id = item["id"].as_str().ok_or(INTERNAL)?;
            let analysis = store
                .get(owner, Kind::Analysis, lesson_id)?
                .unwrap_or_default();
            let material = store
                .get(owner, Kind::Material, lesson_id)?
                .unwrap_or_default();
            enrich(item, &analysis, &material);
        }
        let rule = store.get(owner, Kind::Automation, &id)?;
        Ok(json!({"course":course,"lessons":lessons,"automation":rule}))
    })
    .await
}

fn timestamp(seconds: f64) -> String {
    let ms = (seconds * 1000.).round() as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
async fn subtitles(State(s): State<Shared>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let Json(material) = account(s, move |db, o| {
        db.get(o, Kind::Lesson, &id)?.ok_or(MISSING)?;
        Ok(db.get(o, Kind::Material, &id)?.unwrap_or_default())
    })
    .await?;
    let mut cues = vec![];
    for segment in rows(&material["segments"]) {
        let text = segment["text"]
            .as_str()
            .unwrap_or_default()
            .replace("-->", " ")
            .replace(['\r', '\n'], " ");
        if text.trim().is_empty() {
            continue;
        }
        let start = segment["start"].as_f64().unwrap_or_default().max(0.);
        let end = segment["end"]
            .as_f64()
            .filter(|end| *end > start)
            .unwrap_or(start + 3.);
        cues.push((start, end, text))
    }
    cues.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut body = String::from("WEBVTT\n\n");
    for (start, end, text) in cues {
        body.push_str(&format!(
            "{} --> {}\n{}\n\n",
            timestamp(start),
            timestamp(end),
            text.trim()
        ));
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/vtt; charset=utf-8"),
            (header::CACHE_CONTROL, "private, max-age=300"),
        ],
        body,
    )
        .into_response())
}

async fn lesson(State(state): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let root = state.data_directory.clone();
    read_account(state, move |store, owner| {
        let mut lesson = store
            .get(owner, Kind::Lesson, &id)?
            .filter(Value::is_object)
            .ok_or(MISSING)?;
        let materials = store.get(owner, Kind::Material, &id)?.unwrap_or_default();
        let analysis = store.get(owner, Kind::Analysis, &id)?.unwrap_or_default();
        let pdf = pack_service::slides::current(store, &root, owner, &id, &materials)?
            .map(|(meta, _)| json!({"slide_count":meta["slide_count"],"created_at":meta["created_at"]}));
        let clues = clues_service::for_lesson(store, owner, &id);
        enrich(&mut lesson, &analysis, &materials);
        Ok(json!({"lesson":lesson,"materials":materials,"analysis":analysis,"slides_pdf":pdf,"clues":clues.ok()}))
    })
    .await.map(Json)
}

#[derive(Deserialize)]
struct TaskInput {
    done: bool,
}

async fn task(
    State(state): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<TaskInput>, JsonRejection>,
) -> ApiResult {
    account(state, move |store, owner| {
        let Json(input) = input?;
        Ok(store.set_task_done(owner, &id, input.done)?)
    })
    .await
}

#[derive(Deserialize)]
struct AutomationInput {
    enabled: bool,
    #[serde(default)]
    auto_analyze: bool,
    interval_minutes: Option<u32>,
}

async fn automation_rule(
    State(state): State<Shared>,
    Path(id): Path<String>,
    input: Result<Json<AutomationInput>, JsonRejection>,
) -> ApiResult {
    account(state, move |store, owner| {
        let Json(input) = input?;
        if !input.enabled && input.auto_analyze {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "开启自动笔记前请先开启自动获取",
            ));
        }
        if input.interval_minutes.unwrap_or(120) != 120 {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "自动检查间隔必须为 120 分钟",
            ));
        }
        store.get(owner, Kind::Course, &id)?.ok_or(MISSING)?;
        let mut rule = store
            .get(owner, Kind::Automation, &id)?
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({"known":[]}));
        let now = Utc::now();
        rule["course_id"] = json!(id);
        rule["enabled"] = json!(input.enabled);
        rule["auto_analyze"] = json!(input.auto_analyze);
        rule["updated_at"] = json!(now);
        let timetable = daily_service::schedule(store, owner)?
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect::<Vec<_>>();
        let rule = serde_json::from_value(rule).map_err(|_| INTERNAL)?;
        let planned =
            automation::plan(&rule, &timetable, now.fixed_offset()).map_err(|_| INTERNAL)?;
        let result = json!(planned);
        store.put(owner, Kind::Automation, &id, &result)?;
        Ok(result)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use buaa_core::network::{self, NetworkError, SchoolSession, Transport};
    use reqwest::{Client, RequestBuilder};
    use tempfile::TempDir;

    use crate::secrets::{MemorySecretStore, SecretStore};
    use crate::sso::{derive_owner_id, PortalLoginPayload};
    #[derive(Default)]
    struct MockHost(Mutex<String>, AtomicBool);
    impl crate::auth::LoginHost for MockHost {
        fn start_login(&self, nonce: String) -> Result<(), String> {
            *self.0.lock().unwrap() = nonce;
            Ok(())
        }
        fn navigate_recording(&self, _: url::Url) -> Result<(), String> {
            Ok(())
        }
        fn read_recording_cookies(&self) -> Result<Vec<(String, String, String)>, String> {
            Ok(vec![(
                "_token".into(),
                "msa.buaa.edu.cn".into(),
                r#"s:6:"_token";i:0;s:3:"rec";"#.into(),
            )])
        }
        fn close_login(&self) {
            self.1.store(true, Ordering::SeqCst)
        }
    }
    impl crate::transport::SchoolTransport for Recording {
        fn recording_id(&self, _: url::Url) -> Result<String, NetworkError> {
            Ok("r".into())
        }
    }
    #[derive(Default, Clone)]
    struct Recording(
        Arc<Mutex<&'static str>>,
        Arc<Mutex<Vec<String>>>,
        Option<String>,
    );

    impl Transport for Recording {
        fn send(&self, request: &network::Request) -> Result<network::Response, NetworkError> {
            let path = url::Url::parse(&request.url).unwrap();
            if let Some(base) = &self.2 {
                if path.path().starts_with("/spocnewht/") {
                    let url = format!("{}{}", base, &path[url::Position::BeforePath..]);
                    return crate::transport::ReqwestTransport::new()?.send(&network::Request {
                        url,
                        method: request.method,
                        headers: request.headers.clone(),
                        body: request.body.clone(),
                    });
                }
            }
            let mode = *self.0.lock().unwrap();
            let lid = path
                .query_pairs()
                .find(|(k, _)| k == "sub_id")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            if path.path().ends_with("get-sub-info") {
                self.1.lock().unwrap().push(lid.clone());
                match (mode, lid.as_str()) {
                    ("mixed", "3") => return Err(NetworkError::Transport),
                    ("interrupt", "3") => return Err(NetworkError::LoginRequired),
                    ("mixed", "5") => {
                        return Ok(network::Response {
                            status: 200,
                            body: r#"{"code":1}"#.into(),
                        })
                    }
                    _ => {}
                }
            }
            if mode == "offline" {
                return Err(NetworkError::Transport);
            }
            if mode == "expired"
                || (mode == "recording" && path.path().contains("catalogue"))
                || (mode == "refresh"
                    && !path.path().ends_with("refreshToken")
                    && request
                        .headers
                        .iter()
                        .any(|(_, v)| v == "Inco-portal-secret"))
            {
                return Ok(network::Response {
                    status: 401,
                    body: String::new(),
                });
            }
            let body = match path.path() {
                "/spocnewht/sys/refreshToken" => {
                    json!({"code":200,"content":{"token":"new-secret","refreshToken":"new-refresh"}})
                }
                "/spocnewht/component/queryXnxq" => json!({"code":200,"content":[{"xnxq":"term"}]}),
                "/spocnewht/jxkj/queryKclb" => {
                    json!({"code":200,"content":[{"kcid":"c","kcmc":"课程","juese":"3"}]})
                }
                "/spocnewht/jxkj/queryRlData" => json!({"code":200,"content":[]}),
                "/spocnewht/kc/queryYhSflx" => json!({"code":200,"content":"2"}),
                "/spocnewht/yun/getHxyTimestampAndSignature2" => {
                    json!({"code":200,"content":{"ktsl_url":"https://msa.buaa.edu.cn","bind_id":2,"signature":"sig-secret"}})
                }
                "/courseapi/v2/course/catalogue" => {
                    json!({"code":0,"result":{"data":[{"sub_id":"1","title":"课堂","content":r#"{"save_playback":{"contents":[1],"contents_duration":2}}"#}]}})
                }
                "/courseapi/v3/portal-home-setting/get-sub-info" => {
                    json!({"code":0,"data":{"resource_guid":"g","duration":2}})
                }
                "/courseapi/v3/web-socket/search-trans-result" if mode == "clues" => {
                    json!({"code":0,"list":[{"all_content":[{"Text":"下周交作业","BeginSec":0,"EndSec":2}]}]})
                }
                "/courseapi/v3/web-socket/search-trans-result" => {
                    json!({"code":0,"list":[{"all_content":[{"Text":"课堂内容","BeginSec":0,"EndSec":2}]}]})
                }
                "/pptnote/v1/schedule/search-ppt"
                    if matches!(mode, "mixed" | "interrupt" | "retry") =>
                {
                    json!({"code":0,"list":[{"created_sec":0,"content":{"pptimgurl":"https://classroom.msa.buaa.edu.cn/a.png"}}]})
                }
                "/courseapi/v2/intelligent-summary/detail" if lid == "4" => {
                    json!({"success":false})
                }
                "/pptnote/v1/schedule/search-ppt" => json!({"code":0,"list":[]}),
                "/courseapi/v2/intelligent-summary/detail" => {
                    json!({"success":true,"result":{"code":200,"data":[
                        {"type":"AutoChapters","content":[{"start":10,"end":3000,"headline":"章节","summary":"摘要"}]},
                        {"type":"Summarization","content":{"summary":"概览"}},
                        {"type":"MeetingAssistance","content":{"Keywords":["甲","乙","丙","丁","戊"]}}
                    ]}})
                }
                _ => return Err(NetworkError::Transport),
            };
            Ok(network::Response {
                status: 200,
                body: body.to_string(),
            })
        }
    }

    struct Server {
        auth: Arc<AuthManager>,
        host: Arc<MockHost>,
        secrets: Arc<MemorySecretStore>,
        school: Recording,
        handle: BridgeHandle,
        client: Client,
        dir: TempDir,
        refinements: Arc<clues_service::Refinements>,
    }

    impl Server {
        async fn start(seed: bool) -> Self {
            Self::with_model(seed, None).await
        }
        async fn with_model(
            seed: bool,
            mock: Option<Arc<dyn buaa_core::assistant::ChatCompletionClient>>,
        ) -> Self {
            Self::configured(seed, mock, Default::default()).await
        }
        async fn configured(
            seed: bool,
            mock: Option<Arc<dyn buaa_core::assistant::ChatCompletionClient>>,
            school_base: Option<String>,
        ) -> Self {
            let cas = school_base
                .clone()
                .map(CasLoginManager::local)
                .unwrap_or_default();
            let dir = tempfile::tempdir().unwrap();
            let mut store = Store::open(&dir.path().join("test.sqlite3")).unwrap();
            if seed {
                store
                    .set_setting(
                        "profile",
                        &json!({"owner":"a","name":"同学","token":"hidden"}),
                    )
                    .unwrap();
                store
                    .set_setting("model", &json!({"model":"m","api_key":"hidden"}))
                    .unwrap();
                for (kind, id, data) in [
                    (Kind::Meta, "semester", json!({"id":"s"})),
                    (
                        Kind::Meta,
                        "semester_schedule",
                        json!({"semester":"s","rows":[{"course_id":"c"}]}),
                    ),
                    (
                        Kind::Course,
                        "c",
                        json!({"id":"c","name":"课程","semester":"s"}),
                    ),
                    (
                        Kind::Course,
                        "old",
                        json!({"id":"old","name":"上学期","semester":"x"}),
                    ),
                    (
                        Kind::Analysis,
                        "2",
                        json!({"lesson_id":"2","course_id":"c","course_name":"课程","lesson_title":"另一课",
                        "sections":[{"kind":"gap","title":"缺失"},{"kind":"chapter","title":"笔记"}],
                        "notices":[{"text":"下周测验"}]}),
                    ),
                    (
                        Kind::Task,
                        "t",
                        json!({"id":"t","text":"作业","done":false,"course_id":"c","course_name":"课程","lesson_id":"1","lesson_title":"课堂"}),
                    ),
                    (Kind::Task, "old", json!({"id":"old","superseded":true})),
                ] {
                    store.put("a", kind, id, &data).unwrap();
                }
                let mut session = SchoolSession::new(
                    Recording::default(),
                    "p".into(),
                    String::new(),
                    "01".into(),
                )
                .unwrap();
                session.set_recording_token("r".into()).unwrap();
                for (id, title, date) in
                    [("1", "课堂", "2026-05-01"), ("2", "另一课", "2026-05-02")]
                {
                    let lesson = json!({"id":id,"course_id":"c","title":title,"date":date,
                        "has_recording":true,"recording_course_id":"r"});
                    store.put("a", Kind::Lesson, id, &lesson).unwrap();
                    let mut material = json!(session.materials("r", id).unwrap());
                    material["course_id"] = json!("c");
                    material["recording_course_id"] = json!("r");
                    store.save_materials("a", "c", id, &material).unwrap();
                }
                store
                    .put(
                        "b",
                        Kind::Course,
                        "private",
                        &json!({"id":"private","semester":"s"}),
                    )
                    .unwrap();
            }
            let config = BridgeConfig::new(dir.path().to_owned());
            let secrets = Arc::new(MemorySecretStore::default());
            let host = Arc::new(MockHost::default());
            let school = Recording(Default::default(), Default::default(), school_base);
            let transport = school.clone();
            let auth = AuthManager::restore_from_store(
                store,
                secrets.clone(),
                host.clone(),
                Arc::new(move || Ok(Box::new(transport.clone()))),
            );
            let mut refinements = clues_service::Refinements::default();
            refinements.mock = mock;
            let refinements = Arc::new(refinements);
            let handle = start_with_refinements(config, auth.clone(), refinements.clone(), cas)
                .await
                .unwrap();
            let client = Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .build()
                .unwrap();
            Self {
                refinements,
                handle,
                auth,
                host,
                secrets,
                school,
                client,
                dir,
            }
        }

        async fn post(&self, path: &str, status: u16) -> Value {
            let r = self
                .request(Method::POST, path)
                .header("X-BUAA-Local", "1")
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), status);
            r.json().await.unwrap()
        }
        async fn settle(&self) -> Value {
            for _ in 0..200 {
                let state = self.get("/api/state").await;
                if state["jobs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|j| matches!(j["status"].as_str(), Some("completed" | "failed")))
                {
                    return state;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            panic!("jobs pending")
        }
        async fn connect(&self, id: &str) -> Value {
            assert_eq!(self.post("/api/auth/login", 202).await["state"], "waiting");
            let nonce = self.host.0.lock().unwrap().clone();
            self.auth.submit(&nonce, payload(id));
            self.settle().await
        }
        async fn job(&self, path: &str, status: &str) -> Value {
            let job = self.post(path, 202).await;
            let state = self.settle().await;
            assert_eq!(
                state["jobs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|j| j["id"] == job["id"])
                    .unwrap()["status"],
                status,
                "{state}"
            );
            state
        }
        fn url(&self, path: &str) -> String {
            format!("http://{}{path}", self.handle.addr)
        }

        fn request(&self, method: Method, path: &str) -> RequestBuilder {
            self.client.request(method, self.url(path)).header(
                header::COOKIE,
                format!("other=1; {SESSION}={}", self.handle.session_token),
            )
        }

        async fn get(&self, path: &str) -> Value {
            let response = self.request(Method::GET, path).send().await.unwrap();
            assert_eq!(response.status(), 200);
            response.json().await.unwrap()
        }
    }

    #[tokio::test]
    async fn local_model_works_without_key_and_does_not_receive_previous_provider_key() {
        use buaa_core::assistant::ChatCompletionClient;
        let s = Server::start(true).await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|headers: HeaderMap| async move {
                assert!(!headers.contains_key(header::AUTHORIZATION));
                Json(json!({"ok":true}))
            }),
        );
        let mock = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for (endpoint, key, ready) in [
            ("https://localhost.example.com/v1", None, false),
            ("https://example.org/v1", Some("test-provider-key"), true),
            (url.as_str(), None, true),
            (url.as_str(), None, true),
        ] {
            let response = s
                .write_json(
                    Method::PUT,
                    "/api/model",
                    json!({"base_url":endpoint,"model":"local","api_key":key}),
                    200,
                )
                .await;
            assert_eq!(response["ready"], ready);
            assert_eq!(response["has_key"], key.is_some());
        }
        let client =
            assistant_service::client_config(s.dir.path(), &s.auth.db.lock().unwrap(), "a")
                .map_err(|e| e.1)
                .unwrap()
                .unwrap()
                .client;
        let answer = tokio::task::spawn_blocking(move || client.complete(json!({})))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(answer["ok"], true);
        mock.abort();
    }

    #[tokio::test]
    async fn assistant_native_round_trip() {
        let s = Server::start(true).await;
        let ask = json!({"scope":"lesson:1","question":"请出题","conversation":"test"});
        let runs = "/api/assistant/runs";
        s.write_json(Method::POST, runs, ask.clone(), 400).await;
        assert_eq!(s.get("/api/state").await["model"]["ready"], false);
        assert_eq!(s.get("/api/courses/c").await["course"]["id"], "c");
        let ctx = s
            .get("/api/assistant/transcript-context?lesson_id=1&start=0&end=30")
            .await;
        assert!(!rows(&ctx["segments"]).is_empty());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let router=Router::new().route("/v1/chat/completions",post(|headers:HeaderMap,Json(body):Json<Value>|async move{
            assert_eq!(headers["authorization"],"Bearer unique-test-secret");
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            let msg=if rows(&body["messages"]).len()==2{
                json!({"role":"assistant","tool_calls":[{"id":"a","type":"function","function":{"name":"get_lesson_brief","arguments":"{\"lesson_id\":\"1\"}"}}]})
            }else{
                json!({"role":"assistant","content":json!({"sections":[{"text":"概览","evidence_ids":["E1","E99"]}],"practice_items":[{"question":"课堂问题","answer":"hidden-response","evidence_ids":["E1"]}]}).to_string()})
            };
            Json(json!({"choices":[{"message":msg}],"usage":{"prompt_tokens":10,"completion_tokens":4}}))
        }));
        let mock = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        s.write_json(
            Method::PUT,
            "/api/model",
            json!({"base_url":"file:///x","model":"test"}),
            400,
        )
        .await;
        for key in [json!("unique-test-secret"), Value::Null, json!("")] {
            let m = s
                .write_json(
                    Method::PUT,
                    "/api/model",
                    json!({"base_url":url,"model":"test","api_key":key,"assistant_models":["alt"]}),
                    200,
                )
                .await;
            assert_eq!(m["ready"], true);
            assert!(!m.to_string().contains("unique-test-secret"));
        }
        assert_eq!(s.get("/api/state").await["model"]["has_api_key"], true);
        let key = s.dir.path().join("sessions/model-api-key.json");
        assert!(std::fs::read_to_string(&key)
            .unwrap()
            .contains("unique-test-secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(key).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        for file in std::fs::read_dir(s.dir.path())
            .unwrap()
            .flatten()
            .filter(|f| f.file_name().to_string_lossy().contains("sqlite"))
        {
            assert!(
                !String::from_utf8_lossy(&std::fs::read(file.path()).unwrap())
                    .contains("unique-test-secret")
            );
        }
        let first = s.write_json(Method::POST, runs, ask, 200).await;
        let path = format!("{runs}/{}", first["id"].as_str().unwrap());
        assert_eq!(
            s.post(&format!("{path}/cancel"), 200).await["status"],
            "cancelled"
        );
        let resumed = s.post(&format!("{path}/resume"), 200).await;
        let id = resumed["id"].as_str().unwrap();
        let event_url = format!("{runs}/{id}/events");
        assert_eq!(
            s.client
                .get(s.url(&event_url))
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        let stream = s.request(Method::GET, &event_url).send().await.unwrap();
        assert!(stream.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream"));
        let data = stream.text().await.unwrap();
        assert!(!data.contains("hidden-response"));
        let frames: Vec<Value> = data
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|x| serde_json::from_str(x).unwrap())
            .collect();
        assert!(frames.len() >= 2);
        let last = frames.last().unwrap();
        assert_eq!(last["status"], "completed", "{data}");
        assert_eq!(last["record"], last["result"]);
        assert_eq!(last["progress"]["steps"][0]["tool"], "get_lesson_brief");
        let context = s.get("/api/assistant").await;
        assert_eq!(context["history"][0]["id"], id);
        assert!(!context.to_string().contains("hidden-response"));
        assert_eq!(context["models"][1]["id"], "alt");
        assert_eq!(
            s.get("/api/assistant/usage?scope=lesson:1&conversation=test")
                .await["input_tokens"],
            20
        );
        mock.abort();
        let revealed = s
            .post(&format!("/api/assistant/practice/{id}/reveal"), 200)
            .await;
        assert!(revealed.to_string().contains("hidden-response"));
        s.connect("another").await;
        assert_eq!(s.get("/api/state").await["model"]["has_api_key"], false);
        assert_eq!(s.get("/api/assistant").await["history"], json!([]));
        assert_eq!(s.get(runs).await["runs"], json!([]));
        assert_eq!(
            s.request(Method::GET, &event_url)
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        s.post(&format!("/api/assistant/practice/{id}/reveal"), 404)
            .await;
    }

    #[tokio::test]
    async fn assistant_materials_require_approval() {
        let s = Server::start(false).await;
        s.connect("abc").await;
        let o = derive_owner_id("abc");
        s.seed_lessons(&o, &["1", "3"]);
        for (id, approve) in [("1", false), ("3", true)] {
            let t = json!({"id":id,"material_request":{"status":"pending","course_id":"c","lessons":[{"id":id}]}});
            s.auth
                .db
                .lock()
                .unwrap()
                .put(&o, Kind::Chat, id, &t)
                .unwrap();
            let response = s
                .write_json(
                    Method::POST,
                    &format!("/api/assistant/materials/{id}"),
                    json!({"approve":approve}),
                    200,
                )
                .await;
            assert_eq!(
                response["status"],
                if approve { "fetching" } else { "declined" }
            );
        }
        s.settle().await;
        assert_eq!(*s.school.1.lock().unwrap(), ["3"]);
        let context = s.get("/api/assistant").await;
        assert!(rows(&context["history"])
            .iter()
            .any(|t| t["id"] == "3" && t["material_request"]["status"] == "completed"));
    }

    #[tokio::test]
    async fn local_search_history_and_bookmarks() {
        let s = Server::start(true).await;
        async fn change(s: &Server, path: &str, item: Option<&Value>, status: u16) -> Value {
            let req = if let Some(v) = item {
                s.request(Method::POST, path).json(v)
            } else {
                s.request(Method::DELETE, path)
            };
            let r = req.header("X-BUAA-Local", "1").send().await.unwrap();
            assert_eq!(r.status(), status);
            r.json().await.unwrap()
        }
        let blank = s.get("/api/search").await;
        assert_eq!(blank["coverage"]["total_lessons"], 2);
        assert_eq!(blank["hits"], json!([]));
        s.get("/api/search?q=no&record_history=false").await;
        s.get("/api/search?q=笔记").await;
        s.get("/api/search?q=missing").await;
        let r = s.get("/api/search?q=笔记").await;
        assert_eq!(r["history"], json!(["笔记", "missing"]));
        assert_eq!(r["frequent"][0], json!({"query":"笔记","count":2}));
        let hit = &r["hits"][0];
        assert_eq!(hit["bookmarked"], false);
        change(&s, "/api/bookmarks", Some(&json!({})), 400).await;
        for _ in 0..2 {
            assert_eq!(
                change(&s, "/api/bookmarks", Some(hit), 200).await["bookmarked"],
                true
            );
        }
        assert_eq!(
            s.get("/api/bookmarks").await["bookmarks"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            s.get("/api/search?q=笔记").await["hits"][0]["bookmarked"],
            true
        );
        let db = Store::open(&s.dir.path().join("test.sqlite3")).unwrap();
        db.set_setting("profile", &json!({"owner":"b"})).unwrap();
        assert_eq!(s.get("/api/bookmarks").await["bookmarks"], json!([]));
        assert_eq!(s.get("/api/search").await["history"], json!([]));
        db.set_setting("profile", &json!({"owner":"a"})).unwrap();
        change(
            &s,
            &format!("/api/bookmarks/{}", hit["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
        assert_eq!(s.get("/api/bookmarks").await["bookmarks"], json!([]));
        assert_eq!(
            change(&s, "/api/search/history?q=笔记", None, 200).await["history"],
            json!(["missing"])
        );
        assert_eq!(
            change(&s, "/api/search/history", None, 200).await,
            json!({"history":[],"frequent":[]})
        );
    }

    fn security(response: &reqwest::Response) {
        let h = response.headers();
        assert_eq!(h[header::CACHE_CONTROL], "no-store");
        assert_eq!(h[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(h[header::CONTENT_SECURITY_POLICY], CSP);
        // WebKit checks both same-origin subtitle tracks and remote video against media-src.
        assert!(CSP
            .split("; ")
            .any(|rule| rule == "media-src 'self' https://resource.msa.buaa.edu.cn"));
    }

    #[tokio::test]
    async fn host_session_and_one_time_bootstrap_are_enforced() {
        let s = Server::start(false).await;
        assert_eq!(s.handle.addr.ip().to_string(), "127.0.0.1");
        let bootstrap = s.url(&format!("/bootstrap?token={}", s.handle.bootstrap_token));
        for request in [
            s.client.get(s.url("/")),
            s.client
                .get(s.url("/api/state"))
                .header("X-BUAA-Desktop", "wrong"),
            s.client.get(s.url("/bootstrap?token=bad")),
            s.client.get(&bootstrap).header("host", "example.org"),
            s.request(Method::GET, "/api/state")
                .header("host", "localhost:1"),
        ] {
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), 403);
            security(&response);
            assert_eq!(
                response.json::<Value>().await.unwrap()["detail"],
                "请通过 BUAA Learn 应用访问"
            );
        }
        let (a, b) = tokio::join!(
            s.client.get(&bootstrap).send(),
            s.client.get(&bootstrap).send()
        );
        let mut responses = [a.unwrap(), b.unwrap()];
        responses.sort_by_key(|r| r.status());
        let [success, failure] = responses;
        assert_eq!(success.status(), 303);
        assert_eq!(failure.status(), 403);
        security(&success);
        assert_eq!(success.headers()[header::LOCATION], "/");
        let set_cookie = success.headers()[header::SET_COOKIE].to_str().unwrap();
        assert_eq!(
            set_cookie,
            format!(
                "{SESSION}={}; HttpOnly; SameSite=Strict; Path=/",
                s.handle.session_token
            )
        );
        let page = s
            .client
            .get(s.url("/"))
            .header(header::COOKIE, set_cookie.split(';').next().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(page.status(), 200);
        security(&page);
        assert!(page.text().await.unwrap().contains("/app.js"));
        assert_eq!(s.client.get(bootstrap).send().await.unwrap().status(), 403);
        let response = s
            .client
            .get(s.url("/api/state"))
            .header("host", format!("localhost:{}", s.handle.port))
            .header("X-BUAA-Desktop", &s.handle.session_token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let offline: Value = response.json().await.unwrap();
        assert_eq!(offline["auth"]["profile"], json!({}));
        assert_eq!(offline["auth"]["logged_in"], false);
        for key in ["jobs", "tasks", "courses", "notices", "automations"] {
            assert_eq!(offline[key], json!([]));
        }
        assert_eq!(offline["schedule"]["rows"], json!([]));
        assert_eq!(offline["timetable"]["rows"], json!([]));
        s.handle.shutdown.send(()).unwrap();
    }

    #[tokio::test]
    async fn static_assets_are_confined_to_the_root() {
        let s = Server::start(false).await;
        let js = s.request(Method::GET, "/app.js").send().await.unwrap();
        assert_eq!(js.status(), 200);
        assert!(js.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .contains("javascript"));
        for path in [
            "/..%2fapp.py",
            "/%2e%2e%5capp.py",
            "/%2fetc%2fpasswd",
            "/no-such-file",
        ] {
            let response = s.request(Method::GET, path).send().await.unwrap();
            assert_eq!(response.status(), 404);
            security(&response);
        }
    }

    #[tokio::test]
    async fn account_routes_require_an_owner_even_with_a_valid_local_session() {
        let s = Server::start(false).await;
        let store = Store::open(&s.dir.path().join("test.sqlite3")).unwrap();
        store
            .set_setting("profile", &json!({"owner":"  "}))
            .unwrap();
        assert_eq!(s.get("/api/state").await["auth"]["logged_in"], false);
        assert_eq!(s.get("/api/desktop/health").await["status"], "ready");
        for request in [
            s.request(Method::GET, "/api/search"),
            s.request(Method::DELETE, "/api/search/history"),
            s.request(Method::GET, "/api/bookmarks"),
            s.request(Method::POST, "/api/bookmarks"),
            s.request(Method::DELETE, "/api/bookmarks/x"),
            s.request(Method::GET, "/api/clues"),
            s.request(Method::GET, "/api/clues/refine"),
            s.request(Method::POST, "/api/clues/refine"),
            s.request(Method::PATCH, "/api/clues/x"),
            s.request(Method::POST, "/api/clues/x/to-task"),
            s.request(Method::GET, "/api/today"),
            s.request(Method::POST, "/api/today/read"),
            s.request(Method::PUT, "/api/today/progress"),
            s.request(Method::GET, "/api/notifications/settings"),
            s.request(Method::PUT, "/api/notifications/settings"),
            s.request(Method::GET, "/api/notifications"),
            s.request(Method::POST, "/api/notifications/read"),
            s.request(Method::POST, "/api/automations/run-due"),
            s.request(Method::POST, "/api/automations/backfill"),
            s.request(Method::GET, "/api/courses/c"),
            s.request(Method::GET, "/api/lessons/1"),
            s.request(Method::GET, "/api/lessons/1/subtitles.vtt"),
            s.request(Method::GET, "/api/lessons/1/slides/pdf"),
            s.request(Method::POST, "/api/lessons/1/slides/export"),
            s.request(Method::PUT, "/api/model"),
            s.request(Method::POST, "/api/assistant/runs"),
            s.request(Method::GET, "/api/assistant/runs/x/events"),
            s.request(Method::POST, "/api/assistant/runs/x/cancel"),
            s.request(Method::POST, "/api/assistant/runs/x/resume"),
            s.request(Method::GET, "/api/assistant/usage"),
            s.request(Method::GET, "/api/assistant/transcript-context"),
            s.request(Method::POST, "/api/assistant/practice/x/reveal"),
            s.request(Method::POST, "/api/assistant/materials/x"),
            s.request(Method::GET, "/api/assistant"),
            s.request(Method::GET, "/api/assistant/runs"),
            s.request(Method::PATCH, "/api/tasks/t"),
            s.request(Method::PUT, "/api/courses/c/automation"),
            s.request(Method::PATCH, "/api/tasks/t")
                .json(&json!({"done":true})),
            s.request(Method::PUT, "/api/courses/c/automation")
                .json(&json!({"enabled":true})),
        ] {
            let response = request.header("X-BUAA-Local", "1").send().await.unwrap();
            assert_eq!(response.status(), 401);
            security(&response);
            assert_eq!(
                response.json::<Value>().await.unwrap(),
                json!({"detail":"请先登录北航统一身份认证"})
            );
        }
    }

    #[tokio::test]
    async fn native_subtitles() {
        let s = Server::start(true).await;
        let mut db = Store::open(&s.dir.path().join("test.sqlite3")).unwrap();
        let path = "/api/lessons/1/subtitles.vtt";
        let fetch = || s.request(Method::GET, path).send();
        assert_eq!(
            s.request(Method::GET, "/api/lessons/missing/subtitles.vtt")
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        db.put("a", Kind::Material, "1", &json!({})).unwrap();
        let empty = fetch().await.unwrap();
        assert_eq!(empty.status(), 200);
        assert_eq!(empty.text().await.unwrap(), "WEBVTT\n\n");
        db.put(
            "a",
            Kind::Material,
            "1",
            &json!({"segments":[
                {"start":3601.125,"end":0,"text":"a-->b\nc"},
                {"start":0,"end":1,"text":"  "},
                {"start":1,"end":2,"text":"字幕"}
            ]}),
        )
        .unwrap();
        let response = fetch().await.unwrap();
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/vtt; charset=utf-8"
        );
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, max-age=300"
        );
        assert_eq!(response.text().await.unwrap(),"WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n字幕\n\n01:00:01.125 --> 01:00:04.125\na b c\n\n");
    }

    mod refinement {
        use super::*;
        use std::sync::atomic::AtomicUsize;
        use std::time::Duration;

        const PATH: &str = "/api/clues/refine";

        #[derive(Default)]
        struct Model {
            calls: AtomicUsize,
            blocked: AtomicBool,
        }
        impl buaa_core::assistant::ChatCompletionClient for Model {
            fn complete(&self, body: Value) -> Result<Value, &'static str> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                for _ in 0..1000 {
                    if !self.blocked.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(!self.blocked.load(Ordering::SeqCst), "model blocked");
                assert_eq!(body["stream"], false);
                let user = body["messages"][1]["content"].as_str().unwrap();
                let input: Value = serde_json::from_str(user.split_once('\n').unwrap().1).unwrap();
                let content = match input["lesson_title"].as_str().unwrap() {
                    "误报" => json!({"clues":[]}).to_string(),
                    "无效" => "bad JSON".into(),
                    "超时" => return Err("请求超时"),
                    _ => {
                        let items: Vec<_>=rows(&input["candidates"]).iter().map(|c|json!({
                            "kind":c["kind"],"title":"核对事项","date_ambiguous":false,"due_hint":"2026-05-08",
                            "source_candidate_ids":[c["id"]],"quote":"模型伪造","start":10000
                        })).collect();
                        json!({"clues":items}).to_string()
                    }
                };
                Ok(json!({"choices":[{"message":{"content":content}}]}))
            }
        }
        impl Model {
            async fn wait_calls(&self, n: usize) {
                for _ in 0..500 {
                    if self.calls.load(Ordering::SeqCst) >= n {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                panic!("model not called {n} times");
            }
        }
        impl Server {
            async fn configure(&self, model: &str) {
                self.write_json(
                    Method::PUT,
                    "/api/model",
                    json!({"base_url":"https://test.invalid/v1","model":model,"api_key":"test"}),
                    200,
                )
                .await;
            }
            fn candidate(&self, id: &str, cid: &str, title: &str) {
                let mut db = self.auth.db.lock().unwrap();
                db.put(
                    "a",
                    Kind::Lesson,
                    id,
                    &json!({"course_id":cid,"id":id,"title":title,"date":"2026-05-01"}),
                )
                .unwrap();
                db.put(
                    "a",
                    Kind::Material,
                    id,
                    &json!({"segments":[
                        {"id":"s0","text":"下周五前交作业","start":4,"end":6},
                        {"id":"s1","text":"期末闭卷","start":25,"end":27},
                        {"id":"s2","text":"明天停课","start":50,"end":51},
                        {"id":"s3","text":"重点掌握，签到算平时分","start":300,"end":301}
                    ]}),
                )
                .unwrap();
            }
            async fn refined(&self) -> Value {
                for _ in 0..300 {
                    let status = self.get(PATH).await;
                    if status["status"] != "running" {
                        return status;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                panic!("refinement still running")
            }
        }

        #[tokio::test]
        async fn today_uses_anchored_clues_and_preserves_decisions() {
            let model = Arc::new(Model::default());
            let s = Server::with_model(true, Some(model.clone())).await;
            assert_eq!(s.get(PATH).await["status"], "idle");
            assert_eq!(
                s.request(Method::POST, PATH)
                    .json(&json!({}))
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403
            );
            assert_eq!(
                s.write_json(Method::POST, PATH, json!({}), 400).await["detail"],
                "请先在「模型与设置」中配置模型与 API Key"
            );
            s.configure("m").await;
            s.candidate("valid", "c", "正常");
            s.candidate("empty", "c", "误报");
            s.candidate("outside", "other", "误报");
            let list = "/api/clues?course_id=c";
            let first = s.get(list).await;
            assert_eq!(
                first["refinement"],
                json!({"model_ready":true,"running":false,"unrefined_candidate_lessons":2,"refined_lessons":0})
            );
            assert_eq!(
                first["counts"]["by_kind"],
                json!({"homework":2,"exam":2,"schedule":2})
            );
            let hw = rows(&first["clues"])
                .iter()
                .find(|c| c["lesson_id"] == "valid" && c["kind"] == "homework")
                .unwrap();
            let path = format!("/api/clues/{}", hw["id"].as_str().unwrap());
            model.blocked.store(true, Ordering::SeqCst);
            let running = s
                .write_json(Method::POST, PATH, json!({"course_id":"c"}), 200)
                .await;
            model.wait_calls(2).await;
            assert_eq!(s.get(list).await["refinement"]["running"], true);
            assert_eq!(
                s.write_json(Method::POST, PATH, json!({"force":true}), 200)
                    .await,
                running
            );
            s.write_json(Method::PATCH, &path, json!({"bookmarked":true}), 200)
                .await;
            model.blocked.store(false, Ordering::SeqCst);
            assert_eq!(s.refined().await["refined_lessons"], 2);
            assert_eq!(s.get(list).await["refinement"]["refined_lessons"], 2);
            let today = s.get("/api/today").await;
            let visible: Vec<_> = rows(&today["pending_clues"])
                .iter()
                .filter(|v| v["course_id"] == "c")
                .collect();
            assert_eq!(visible.len(), 3);
            for c in visible {
                assert_eq!(c["refined"], true);
                assert_eq!(c["title"], "核对事项");
                assert_eq!(c["due_hint"], "2026-05-08");
                let anchor = rows(&first["clues"])
                    .iter()
                    .find(|v| v["id"] == c["id"])
                    .unwrap();
                for k in ["quote", "start", "kind"] {
                    assert_eq!(c[k], anchor[k]);
                }
            }
            let task = s
                .write_json(
                    Method::POST,
                    &format!("{path}/to-task"),
                    json!({"title":"  "}),
                    200,
                )
                .await;
            assert_eq!(task["task"]["text"], "核对事项");
            assert_eq!(task["clue"]["bookmarked"], true);
            assert_eq!(
                s.write_json(Method::POST, PATH, json!({}), 200).await["skipped_cached"],
                2
            );
            assert_eq!(s.refined().await["status"], "completed");
            assert_eq!(model.calls.load(Ordering::SeqCst), 3);
            assert_eq!(rows(&s.get("/api/today").await["pending_clues"]).len(), 2);
            s.write_json(
                Method::POST,
                PATH,
                json!({"force":true,"course_id":"c"}),
                200,
            )
            .await;
            assert_eq!(s.refined().await["processed"], 2);
            assert_eq!(
                s.get("/api/clues?status=confirmed").await["clues"][0]["task_id"],
                task["task"]["id"]
            );
            s.configure("changed").await;
            assert_eq!(s.get(list).await["refinement"]["refined_lessons"], 0);
            s.auth
                .db
                .lock()
                .unwrap()
                .put("a", Kind::Meta, "assistant_model", &json!({}))
                .unwrap();
            let offline = s.get(list).await;
            assert_eq!(offline["refinement"]["model_ready"], false);
            assert_eq!(offline["refinement"]["refined_lessons"], 2);
            {
                let mut db = s.auth.db.lock().unwrap();
                let mut cache = db
                    .get("a", Kind::Meta, "clue_refinements")
                    .unwrap()
                    .unwrap();
                cache["empty"]["prompt_version"] = json!("old");
                db.put("a", Kind::Meta, "clue_refinements", &cache).unwrap();
                db.put(
                    "a",
                    Kind::Material,
                    "valid",
                    &json!({"segments":[{"id":"s0","text":"明天调课","start":3,"end":4}]}),
                )
                .unwrap();
            }
            assert_eq!(
                s.get(list).await["refinement"]["unrefined_candidate_lessons"],
                2
            );
        }

        #[tokio::test]
        async fn bounded_requests_and_failures_do_not_hide_local_results() {
            let model = Arc::new(Model::default());
            let s = Server::with_model(true, Some(model.clone())).await;
            s.configure("m").await;
            for title in ["误报", "无效", "超时", "正常"] {
                s.candidate(title, "c", title);
            }
            model.blocked.store(true, Ordering::SeqCst);
            assert_eq!(
                s.write_json(Method::POST, PATH, json!({}), 200).await["total"],
                4
            );
            model.wait_calls(3).await;
            assert_eq!(model.calls.load(Ordering::SeqCst), 3);
            model.blocked.store(false, Ordering::SeqCst);
            let done = s.refined().await;
            assert_eq!(done["status"], "failed");
            assert_eq!(done["processed"], 4);
            assert_eq!(done["failed_lessons"], 2);
            assert_eq!(done["refined_lessons"], 2);
            let list = s.get("/api/clues").await;
            assert_eq!(list["refinement"]["unrefined_candidate_lessons"], 2);
            assert_eq!(
                rows(&list["clues"])
                    .iter()
                    .filter(|c| c["refined"] == false)
                    .count(),
                6
            );
            let db = s.auth.db.lock().unwrap();
            let cache = db
                .get("a", Kind::Meta, "clue_refinements")
                .unwrap()
                .unwrap();
            assert_eq!(cache["误报"]["clues"], json!([]));
            assert!(cache.get("无效").is_none() && cache.get("超时").is_none());
        }

        #[tokio::test]
        async fn single_and_batch_saves_trigger_refinement_without_blocking() {
            let model = Arc::new(Model::default());
            let s = Server::with_model(false, Some(model.clone())).await;
            s.connect("abc").await;
            s.configure("m").await;
            let owner = derive_owner_id("abc");
            s.seed_lessons(&owner, &["1", "3"]);
            *s.school.0.lock().unwrap() = "clues";
            model.blocked.store(true, Ordering::SeqCst);
            s.job("/api/lessons/1/materials", "completed").await;
            model.wait_calls(1).await;
            s.run_batch(json!({"scope":"selected","lesson_ids":["3"]}))
                .await;
            model.wait_calls(2).await;
            assert_eq!(s.get(PATH).await["status"], "running");
            model.blocked.store(false, Ordering::SeqCst);
            assert_eq!(s.refined().await["refined_lessons"], 2);
        }

        #[tokio::test]
        async fn switching_accounts_discards_in_flight_results() {
            let model = Arc::new(Model::default());
            let s = Server::with_model(true, Some(model.clone())).await;
            s.configure("m").await;
            s.candidate("private", "c", "正常");
            model.blocked.store(true, Ordering::SeqCst);
            s.write_json(Method::POST, PATH, json!({}), 200).await;
            model.wait_calls(1).await;
            s.auth
                .db
                .lock()
                .unwrap()
                .set_setting("profile", &json!({"owner":"b"}))
                .unwrap();
            assert_eq!(s.get(PATH).await["status"], "idle");
            model.blocked.store(false, Ordering::SeqCst);
            // Observe the first account's worker without changing the active profile back.
            for _ in 0..300 {
                if s.refinements.finished("a") {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert!(s.refinements.finished("a"));
            let db = s.auth.db.lock().unwrap();
            for owner in ["a", "b"] {
                assert!(db
                    .get(owner, Kind::Meta, "clue_refinements")
                    .unwrap()
                    .is_none());
            }
        }
    }

    #[tokio::test]
    async fn lesson_pdf_offline_dedup_download_and_invalidation() {
        use sha2::{Digest, Sha256};
        let s = Server::start(true).await;
        let mut db = Store::open(&s.dir.path().join("test.sqlite3")).unwrap();
        let url = "https://resource.msa.buaa.edu.cn/slide.png";
        let dir = s.dir.path().join("slide-cache/a");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{:x}", Sha256::digest(url)));
        std::fs::write(&file, include_bytes!("../icons/icon.png")).unwrap();
        let mut m =
            json!({"slides":[{"id":"s1","url":url,"start":1},{"id":"s2","url":url,"start":5}]});
        db.put("a", Kind::Material, "1", &m).unwrap();
        let export = "/api/lessons/1/slides/export";
        let pdf = "/api/lessons/1/slides/pdf";
        s.post("/api/lessons/unknown/slides/export", 404).await;
        assert_eq!(
            s.request(Method::GET, pdf).send().await.unwrap().status(),
            404
        );
        s.job(export, "completed").await;
        assert_eq!(
            s.get("/api/lessons/1").await["slides_pdf"]["slide_count"],
            1
        );
        let response = s.request(Method::GET, pdf).send().await.unwrap();
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/pdf");
        let bytes = response.bytes().await.unwrap();
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(String::from_utf8_lossy(&bytes).contains("00:00:01, 00:00:05"));
        std::fs::write(file, b"broken").unwrap();
        s.job(export, "failed").await;
        assert_eq!(
            s.request(Method::GET, pdf)
                .send()
                .await
                .unwrap()
                .bytes()
                .await
                .unwrap(),
            bytes
        );
        db.set_setting("profile", &json!({"owner":"b"})).unwrap();
        assert_eq!(
            s.request(Method::GET, pdf).send().await.unwrap().status(),
            404
        );
        db.set_setting("profile", &json!({"owner":"a"})).unwrap();
        m["slides"][0]["start"] = json!(9);
        db.put("a", Kind::Material, "1", &m).unwrap();
        assert!(s.get("/api/lessons/1").await["slides_pdf"].is_null());
        assert_eq!(
            s.request(Method::GET, pdf).send().await.unwrap().status(),
            404
        );
        db.put("a", Kind::Material, "1", &json!({"slides":[]}))
            .unwrap();
        s.post(export, 400).await;
    }

    #[tokio::test]
    async fn cached_clues_follow_material_changes() {
        let s = Server::start(true).await;
        let mut db = Store::open(&s.dir.path().join("test.sqlite3")).unwrap();
        let id = "cache-test";
        db.put("a", Kind::Lesson, id, &json!({"id":id,"course_id":"c"}))
            .unwrap();
        let material = |text: &str| json!({"segments":[{"id":"1","start":1,"end":3,"text":text}]});
        db.put("a", Kind::Material, id, &material("作业下周五交"))
            .unwrap();
        let first = s.get("/api/clues").await;
        let groups = clues_service::cached_groups(id);
        assert_eq!(groups[0].kind, "homework");
        s.get("/api/today").await;
        assert_eq!(s.get("/api/clues").await, first);
        assert!(Arc::ptr_eq(&groups, &clues_service::cached_groups(id)));
        db.put("a", Kind::Material, id, &material("期末闭卷"))
            .unwrap();
        assert_ne!(s.get("/api/clues").await, first);
        assert_eq!(clues_service::cached_groups(id)[0].kind, "exam");
    }

    #[tokio::test]
    async fn clues_survive_resync_and_export_only_visible_candidates() {
        use std::io::Read;
        let s = Server::start(true).await;
        let mut db = Store::open(&s.dir.path().join("test.sqlite3")).unwrap();
        let mut m = db.get("a", Kind::Material, "1").unwrap().unwrap();
        m["segments"] = json!([
            {"id":"1","start":1,"end":3,"text":"作业下周五交"},
            {"id":"2","start":5,"end":8,"text":"期末闭卷"},
            {"id":"3","start":9,"end":10,"text":"明天停课"}
        ]);
        db.put("a", Kind::Material, "1", &m).unwrap();
        let list = s.get("/api/clues?course_id=c").await;
        let detail = s.get("/api/lessons/1").await;
        assert!(detail["analysis"].is_null());
        assert_eq!(detail["clues"], list["clues"]);
        assert_eq!(rows(&detail["clues"]).len(), 3);
        assert_eq!(s.get("/api/lessons/2").await["clues"], json!([]));
        let path = |kind: &str| {
            format!(
                "/api/clues/{}",
                rows(&list["clues"])
                    .iter()
                    .find(|g| g["kind"] == kind)
                    .unwrap()["id"]
                    .as_str()
                    .unwrap()
            )
        };
        let hw = path("homework");
        s.write_json(Method::PATCH, &hw, json!({"bookmarked":true}), 200)
            .await;
        s.write_json(
            Method::PATCH,
            &path("schedule"),
            json!({"status":"ignored"}),
            200,
        )
        .await;
        assert_eq!(rows(&s.get("/api/state").await["tasks"]).len(), 1);
        let url = format!("{hw}/to-task");
        let a = s.write_json(Method::POST, &url, json!({}), 200).await;
        assert_eq!(a["task"]["due_date"], "");
        assert_eq!(s.write_json(Method::POST, &url, json!({}), 200).await, a);
        assert_eq!(rows(&s.get("/api/state").await["tasks"]).len(), 2);
        m["segments"][0]["text"] = json!("作业，下周五交。");
        db.put("a", Kind::Material, "1", &m).unwrap();
        let fresh = s.get("/api/clues?kind=homework&status=confirmed").await;
        assert_eq!(fresh["counts"]["ignored"], 1);
        let detail = s.get("/api/lessons/1").await;
        assert_eq!(rows(&detail["clues"]).len(), 2);
        assert!(rows(&detail["clues"]).contains(&fresh["clues"][0]));
        assert!(rows(&detail["clues"])
            .iter()
            .all(|g| g["kind"] != "schedule"));
        assert_eq!(fresh["clues"][0]["bookmarked"], true);
        assert_eq!(fresh["clues"][0]["task_id"], a["task"]["id"]);
        let full = s
            .write_json(
                Method::POST,
                "/api/courses/c/pack/export",
                json!({"preset":"exam_review","format":"zip","mode":"full"}),
                200,
            )
            .await;
        let bytes = s
            .request(Method::GET, full["download_url"].as_str().unwrap())
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let mut zip = zip::ZipArchive::new(io::Cursor::new(bytes)).unwrap();
        let mut md = String::new();
        zip.by_name("01-课堂.md")
            .unwrap()
            .read_to_string(&mut md)
            .unwrap();
        assert!(
            md.contains("已确认") && md.contains("作业：作业，下周五交。"),
            "{md}"
        );
        assert!(
            md.contains("待核对") && md.contains("考试：期末闭卷"),
            "{md}"
        );
        assert!(!md.contains("课程变动：明天停课"));
    }
    #[tokio::test]
    async fn app_routes_require_local_auth_and_writes_require_local_header() {
        let s = Server::start(false).await;
        for (method, path) in [
            (Method::GET, "/api/app/info"),
            (Method::POST, "/api/app/check-update"),
            (Method::POST, "/api/app/open-data-dir"),
        ] {
            let request = s
                .client
                .request(method.clone(), s.url(path))
                .header("x-buaa-local", "1");
            assert_eq!(request.send().await.unwrap().status(), 403);
            if method == Method::POST {
                assert_eq!(s.request(method, path).send().await.unwrap().status(), 403);
            }
        }
        let info = s.get("/api/app/info").await;
        assert_eq!(
            info,
            json!({"version":env!("CARGO_PKG_VERSION"),"runtime":"tauri",
            "platform":std::env::consts::OS,"arch":crate::updates::arch(),"can_open_data_dir":cfg!(desktop)})
        );
    }

    #[tokio::test]
    async fn account_state_and_lesson_materials_round_trip() {
        let s = Server::start(true).await;
        assert_eq!(
            s.get("/api/desktop/health").await,
            json!({"status":"ready","runtime":"tauri-rust",
            "version":env!("CARGO_PKG_VERSION"),"data_directory":s.dir.path()})
        );
        let state = s.get("/api/state").await;
        assert_eq!(state["auth"]["profile"], json!({"owner":"a","name":"同学"}));
        assert!(state["model"].get("api_key").is_none());
        assert_eq!(state["model"]["model"], "m");
        assert_eq!(rows(&state["courses"]).len(), 1);
        assert_eq!(state["timetable"]["complete"], true);
        assert_eq!(rows(&state["tasks"]).len(), 1);
        assert_eq!(state["notices"][0]["text"], "下周测验");
        assert_eq!(state["notices"][0]["lesson_id"], "2");
        assert_eq!(
            s.request(Method::GET, "/api/courses/private")
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        let course = s.get("/api/courses/c").await;
        assert_eq!(course["course"]["name"], "课程");
        assert_eq!(course["automation"], Value::Null);
        assert_eq!(course["lessons"][0]["brief"], "笔记");
        assert_eq!(course["lessons"][1]["brief"], "概览");
        assert_eq!(
            course["lessons"][1]["keywords"],
            json!(["甲", "乙", "丙", "丁"])
        );
        assert_eq!(course["lessons"][1]["has_platform_summary"], true);
        let lesson = s.get("/api/lessons/1").await;
        assert_eq!(lesson["lesson"]["id"], "1");
        assert_eq!(
            lesson["lesson"]["materials_digest"],
            lesson["materials"]["digest"]
        );
        assert_eq!(lesson["materials"]["segments"][0]["text"], "课堂内容");
        assert_eq!(
            lesson["materials"]["platform_chapters"][0],
            json!({"start":0.01,"end":2.0,"title":"章节","summary":"摘要"})
        );
        assert_eq!(lesson["materials"]["platform_summary"]["overview"], "概览");
        assert_eq!(s.get("/api/assistant/runs").await, json!({"runs":[]}));
        assert_eq!(lesson.get("slides_pdf"), Some(&Value::Null));
        assert_eq!(lesson.get("analysis"), Some(&Value::Null));
        let context = s.get("/api/assistant").await;
        assert_eq!(rows(&context["scopes"]).len(), 4);
        assert_eq!(context["models"], json!([{"id":"m"}]));
        assert_eq!(context["history"], json!([]));
        let login = s
            .request(Method::POST, "/api/auth/login")
            .header("X-BUAA-Local", "1")
            .send()
            .await
            .unwrap();
        assert_eq!(login.status(), 202);
        assert_eq!(login.json::<Value>().await.unwrap()["state"], "waiting");
    }

    #[tokio::test]
    async fn csrf_rejections_and_valid_writes_persist() {
        let s = Server::start(true).await;
        let patch = || {
            s.request(Method::PATCH, "/api/tasks/t")
                .json(&json!({"done":true}))
        };
        for request in [
            patch(),
            patch()
                .header("X-BUAA-Local", "1")
                .header("Origin", "https://foreign.example"),
            patch()
                .header("X-BUAA-Local", "1")
                .header("Origin", "http://127.0.0.1:1"),
        ] {
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), 403);
            assert_eq!(
                response.json::<Value>().await.unwrap()["detail"],
                "请通过本地学习页面发起操作"
            );
        }
        assert_eq!(s.get("/api/state").await["tasks"][0]["done"], false);
        let updated = patch()
            .header("X-BUAA-Local", "1")
            .header("Origin", s.url(""))
            .send()
            .await
            .unwrap();
        assert_eq!(updated.status(), 200);
        assert_eq!(updated.json::<Value>().await.unwrap()["done"], true);
        let missing = s
            .request(Method::PATCH, "/api/tasks/missing")
            .header("X-BUAA-Local", "1")
            .json(&json!({"done":true}))
            .send()
            .await
            .unwrap();
        assert_eq!(missing.status(), 404);
        let put = |enabled: bool| {
            s.request(Method::PUT, "/api/courses/c/automation")
                .header("X-BUAA-Local", "1")
                .json(&json!({"enabled":enabled,"auto_analyze":true,"interval_minutes":120}))
        };
        assert_eq!(put(false).send().await.unwrap().status(), 400);
        assert_eq!(s.get("/api/state").await["automations"], json!([]));
        assert_eq!(put(true).send().await.unwrap().status(), 200);
        assert_eq!(s.get("/api/courses/c").await["automation"]["enabled"], true);
        let persisted = Store::open(&s.dir.path().join("test.sqlite3")).unwrap();
        assert_eq!(
            persisted.get("a", Kind::Task, "t").unwrap().unwrap()["done"],
            true
        );
        assert_eq!(
            persisted.get("a", Kind::Automation, "c").unwrap().unwrap()["auto_analyze"],
            true
        );
    }

    const DIRECT: &str = "/api/auth/login/direct";
    const PREPARE: &str = "/api/auth/login/prepare";
    const CAPTCHA_ROUTE: &str = "/api/auth/login/captcha";
    const TEST_PASSWORD: &str = " test-only+secret&= ";

    async fn school_server(mode: &'static str) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().fallback(mock_school).with_state(mode);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Server::configured(false, None, Some(base)).await
    }

    async fn mock_school(
        State(mode): State<&'static str>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let cookies = headers
            .get(header::COOKIE)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default();
        let redirect = |location: &'static str, cookie: &'static str| {
            (
                StatusCode::FOUND,
                [(header::LOCATION, location), (header::SET_COOKIE, cookie)],
            )
                .into_response()
        };
        match (method, uri.path()) {
            (Method::GET, "/login") if uri.query() == Some("service=recording") => {
                assert!(cookies.contains("CASTGC=ok"));
                redirect(
                    "https://yjapi.msa.buaa.edu.cn/authorize",
                    "ticket=ok; Path=/",
                )
            }
            (Method::GET, "/login") => {
                assert!(headers.contains_key(header::USER_AGENT));
                assert!(headers[header::ACCEPT]
                    .to_str()
                    .unwrap()
                    .contains("text/html"));
                assert!(cookies.is_empty());
                let captcha = if mode == "captcha" {
                    r#"<script>config.captcha="one"</script>"#
                } else {
                    ""
                };
                (
                    [(header::SET_COOKIE, "sid=initial; Path=/; HttpOnly")],
                    format!(r#"<input value="e+1" name="execution">{captcha}"#),
                )
                    .into_response()
            }
            (Method::GET, "/captcha") => {
                assert!(cookies.contains("sid="));
                let index = match uri.query().unwrap() {
                    "captchaId=one" if !cookies.contains("seen=1") => 0,
                    "captchaId=one" => 1,
                    "captchaId=two" => 2,
                    _ => panic!("unexpected captcha id"),
                };
                (
                    [
                        (header::SET_COOKIE, "seen=1; Path=/"),
                        (header::CONTENT_TYPE, "image/jpeg"),
                    ],
                    vec![0xff, 0, index],
                )
                    .into_response()
            }
            (Method::POST, "/login") => {
                assert!(headers[header::CONTENT_TYPE] == "application/x-www-form-urlencoded");
                let form = url::form_urlencoded::parse(&body).collect::<HashMap<_, _>>();
                assert_eq!(form["username"], "student");
                assert_eq!(form["_eventId"], "submit");
                assert_eq!(form["submit"], "登录");
                assert_eq!(form["type"], "username_password");
                assert!(form["password"] == TEST_PASSWORD);
                if mode == "captcha" {
                    assert!(cookies.contains("seen=1"));
                    assert_eq!(form["captcha"], form["captchaResponse"]);
                    if form["captcha"] != "correct" {
                        assert!(cookies.contains("sid=initial"));
                        assert_eq!(form["execution"], "e+1");
                        return (StatusCode::UNAUTHORIZED,[(header::SET_COOKIE,"sid=retry; Path=/")],
                            r#"<input name="execution" value="e2"><div id="errorDiv">验证码错误</div><img src="/captcha?captchaId=two">"#).into_response();
                    }
                    assert_eq!(form["execution"], "e2");
                    assert!(cookies.contains("sid=retry"));
                } else {
                    assert!(cookies.contains("sid=initial"));
                    assert_eq!(form["execution"], "e+1");
                    assert!(!form.contains_key("captcha"));
                }
                match mode {
                    "wrong"=>r#"<div id="errorDiv"><strong>密码不正确</strong></div><input name='execution' value='e2'>"#.into_response(),
                    "mfa"=>"需要短信验证".into_response(),
                    "external"=>redirect("https://buaa.edu.cn.evil.example/","CASTGC=ok; Path=/"),
                    _=>redirect("/uc/","CASTGC=ok; Path=/")
                }
            }
            (Method::GET, "/spocnewht/cas") => {
                assert!(cookies.contains("CASTGC=ok"));
                redirect(
                    "/spocnew/cas?token=t%2B1&refreshToken=r%2B1",
                    "ticket=ok; Path=/",
                )
            }
            (Method::POST, "/spocnewht/sys/casLogin") => {
                assert!(cookies.contains("ticket=ok"));
                assert_eq!(headers["token"], "Inco-t+1");
                assert_eq!(headers["x-requested-with"], "XMLHttpRequest");
                assert_eq!(headers[header::CONTENT_TYPE], "application/json");
                assert_eq!(
                    serde_json::from_slice::<Value>(&body).unwrap(),
                    json!({"token":"t+1"})
                );
                let role = if mode == "teacher" { "02" } else { "01" };
                Json(json!({"code":200,"content":{"jsdm":role,"yhdm":"abc","xm":"同学"}}))
                    .into_response()
            }
            (_, path) if path.starts_with("/spocnewht/") => {
                assert_eq!(headers["token"], "Inco-t+1");
                assert_eq!(headers["rolecode"], "01");
                let content = match path {
                    "/spocnewht/component/queryXnxq" => json!([{"xnxq":"term"}]),
                    "/spocnewht/jxkj/queryKclb" => {
                        if mode == "later_course" {
                            json!([{"kcid":"a","kcmc":"甲","juese":"3"}])
                        } else {
                            json!([{"kcid":"a","kcmc":"甲","juese":"3"},{"kcid":"b","kcmc":"乙","juese":"3"}])
                        }
                    }
                    "/spocnewht/jxkj/queryRlData" => json!([]),
                    "/spocnewht/kc/queryYhSflx" => json!("2"),
                    "/spocnewht/yun/getHxyTimestampAndSignature2" => {
                        let id = if uri.query().unwrap().contains("kcid=a") {
                            1
                        } else {
                            2
                        };
                        json!({"ktsl_url":"https://msa.buaa.edu.cn/entry","bind_id":id,"signature":"sig"})
                    }
                    _ => panic!("unexpected SPOC request"),
                };
                Json(json!({"code":200,"content":content})).into_response()
            }
            (Method::GET, "/entry") => {
                let query = uri.query().unwrap();
                assert!(query.contains("signature=sig"));
                if query.contains("bind_id=1") || mode == "no_recording" {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                if matches!(mode, "classroom" | "later_course") {
                    return redirect("https://classroom.msa.buaa.edu.cn/coursedetail?course_id=r&tenant_code=21&sign=a%2Bb",
                        "flow=ok; Domain=.msa.buaa.edu.cn; Secure; Path=/");
                }
                redirect(
                    "http://yjapi.msa.buaa.edu.cn/authorize",
                    "flow=ok; Domain=.msa.buaa.edu.cn; Secure; Path=/",
                )
            }
            (Method::GET, "/coursedetail") => "<html>classroom</html>".into_response(),
            (Method::GET, "/casapi/index.php") => {
                assert!(!cookies.contains("CASTGC"));
                let params = url::form_urlencoded::parse(uri.query().unwrap().as_bytes())
                    .collect::<HashMap<_, _>>();
                assert_eq!(params["r"], "auth/login");
                assert_eq!(params["auType"], "cmc");
                assert_eq!(params["tenant_code"], "21");
                assert_eq!(params["forward"],"https://classroom.msa.buaa.edu.cn/coursedetail?course_id=r&tenant_code=21&sign=a%2Bb");
                redirect("/login?service=recording", "sid=rec; Path=/")
            }
            (Method::GET, "/authorize") => {
                assert!(cookies.contains("flow=ok"));
                ([(header::SET_COOKIE,"_token=s%3A6%3A%22_token%22%3Bi%3A0%3Bs%3A3%3A%22rec%22%3B; Path=/; Secure")],"ok").into_response()
            }
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    async fn direct(s: &Server, id: &Value, captcha: &str) -> Value {
        s.write_json(Method::POST,DIRECT,json!({"username":" student ","password":TEST_PASSWORD,"challenge_id":id,"captcha":captcha}),200).await
    }

    #[test]
    fn teaching_week_uses_calendar_not_first_cached_lesson() {
        let known = json!({"id":"2026-20271"});
        let term = with_teaching_calendar(json!({"rows":[]}), &known);
        assert_eq!(term["start"], "2026-09-07");
        assert_eq!(term["weeks"], 19);
        assert!(with_teaching_calendar(json!({}), &json!({"id":"unknown"}))["start"].is_null());
    }

    #[tokio::test]
    async fn password_login_follows_classroom_cas_and_recovers_on_course_entry() {
        for mode in ["classroom", "later_course"] {
            let s = school_server(mode).await;
            let result = direct(&s, &Value::Null, "").await;
            assert_eq!(result["auth"]["recording_authorized"], mode == "classroom");
            s.settle().await;
            let owner = derive_owner_id("abc");
            if mode == "later_course" {
                s.auth
                    .db
                    .lock()
                    .unwrap()
                    .put(
                        &owner,
                        Kind::Course,
                        "b",
                        &json!({"id":"b","name":"乙","semester":"term"}),
                    )
                    .unwrap();
            }
            let state = s.job("/api/courses/b/sync", "completed").await;
            assert_eq!(state["auth"]["recording_authorized"], true);
            assert_eq!(s.get("/api/courses/b").await["lessons"][0]["id"], "1");
            assert_eq!(
                s.secrets
                    .load(&owner)
                    .unwrap()
                    .unwrap()
                    .recording
                    .as_deref(),
                Some("rec")
            );
        }
    }

    #[tokio::test]
    async fn direct_login_sync_recording_and_no_password_persistence() {
        let s = school_server("ok").await;
        s.post("/api/auth/login", 202).await;
        let nonce = s.host.0.lock().unwrap().clone();
        let prep = s.post(PREPARE, 200).await;
        assert_eq!(prep["captcha_required"], false);
        let result = direct(&s, &prep["challenge_id"], "").await;
        assert_eq!(result["status"], "ok", "{result}");
        assert_eq!(result["auth"]["state"], "connected");
        assert_eq!(result["auth"]["recording_authorized"], true);
        assert_eq!(result["auth"]["profile"]["name"], "同学");
        assert!(s.host.1.load(Ordering::SeqCst));
        assert!(!s.auth.waiting(&nonce));
        let state = s.settle().await;
        assert_eq!(state["jobs"][0]["kind"], "sync");
        assert_eq!(state["jobs"][0]["status"], "completed");
        let credentials = s.secrets.load(&derive_owner_id("abc")).unwrap().unwrap();
        assert_eq!(credentials.token, "t+1");
        assert_eq!(credentials.refresh, "r+1");
        assert_eq!(credentials.recording.as_deref(), Some("rec"));
        assert!(!serde_json::to_string(&credentials)
            .unwrap()
            .contains(TEST_PASSWORD));
        assert!(!result.to_string().contains(TEST_PASSWORD));
        for file in std::fs::read_dir(s.dir.path()).unwrap().flatten() {
            let bytes = std::fs::read(file.path()).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(TEST_PASSWORD.trim()));
        }
        s.post("/api/auth/logout", 200).await;
        assert_eq!(s.auth.vault.calls(), 0);
    }
    #[tokio::test]
    async fn session_only_login_ignores_legacy_password_slots_and_restores_only_on_opt_in() {
        let s = school_server("ok").await;
        let restore = || {
            AuthManager::restore_from_store(
                Store::open(&s.dir.path().join("test.sqlite3")).unwrap(),
                s.secrets.clone(),
                s.host.clone(),
                Arc::new(|| Ok(Box::new(Recording::default()))),
            )
            .status()["logged_in"]
                .clone()
        };
        s.auth
            .db
            .lock()
            .unwrap()
            .set_setting(
                "profile",
                &json!({
                    "owner":"previous", "auto_login":true,
                    "saved_login":{"username":"student","slot":"old"},
                    "retired_login_slot":"older"
                }),
            )
            .unwrap();
        let options = s.post("/api/auth/login/options", 200).await;
        assert_eq!(options["can_remember_password"], false);
        assert!(options["username"].is_null());
        s.write_json(
            Method::POST,
            DIRECT,
            json!({
                "username":"student","use_saved":true,"remember_password":true
            }),
            400,
        )
        .await;
        s.post("/api/auth/login/forget", 200).await;
        for (remember, auto) in [(true, false), (false, true)] {
            let result = s
                .write_json(
                    Method::POST,
                    DIRECT,
                    json!({
                        "username":"student","password":TEST_PASSWORD,
                        "remember_password":remember, "auto_login":auto
                    }),
                    200,
                )
                .await;
            assert_eq!(result["status"], "ok");
            assert!(result["warning"].is_null());
            s.settle().await;
            let p = s.auth.db.lock().unwrap().get_setting("profile").unwrap();
            assert!(p["saved_login"].is_null() && p["retired_login_slot"].is_null());
            assert!(!p.to_string().contains(TEST_PASSWORD.trim()));
            assert_eq!(restore(), auto);
            s.post("/api/auth/logout", 200).await;
            assert_eq!(restore(), false);
        }
        assert_eq!(s.auth.vault.calls(), 0);
    }

    #[tokio::test]
    async fn manual_account_switch_and_logout_never_access_the_vault() {
        let s = school_server("ok").await;
        s.auth.vault.enabled.store(true, Ordering::SeqCst);
        let options = "/api/auth/login/options";
        assert!(s.post(options, 200).await["username"].is_null());
        s.auth
            .db
            .lock()
            .unwrap()
            .set_setting(
                "profile",
                &json!({
                    "owner":"previous", "auto_login":false,
                    "saved_login":{"username":"other","slot":"old"}
                }),
            )
            .unwrap();
        assert_eq!(s.post(options, 200).await["username"], "other");
        s.auth
            .vault
            .write("old", Some("previous password"))
            .unwrap();
        let before = s.auth.vault.calls();
        s.write_json(
            Method::POST,
            DIRECT,
            json!({
                "username":"other", "use_saved":true, "remember_password":false
            }),
            400,
        )
        .await;
        assert_eq!(s.auth.vault.calls(), before);
        assert_eq!(direct(&s, &Value::Null, "").await["status"], "ok");
        s.settle().await;
        s.post("/api/auth/logout", 200).await;
        assert_eq!(
            s.post(options, 200).await,
            json!({"username":null,"auto_login":false,"can_remember_password":true})
        );
        let restored = AuthManager::restore_from_store(
            Store::open(&s.dir.path().join("test.sqlite3")).unwrap(),
            s.secrets.clone(),
            s.host.clone(),
            Arc::new(|| Ok(Box::new(Recording::default()))),
        );
        assert_eq!(restored.status()["logged_in"], false);
        assert_eq!(restored.vault.calls(), 0);
        assert_eq!(s.auth.vault.calls(), before);
        let result = s
            .write_json(
                Method::POST,
                DIRECT,
                json!({
                    "username":"student", "password":TEST_PASSWORD, "remember_password":true
                }),
                200,
            )
            .await;
        assert_eq!(result["status"], "ok");
        s.settle().await;
        // Save the new password and remove the previous slot only after opt-in.
        assert_eq!(s.auth.vault.calls(), before + 2);
        assert!(s.auth.vault.read("old").is_err());
    }

    #[tokio::test]
    async fn vault_failures_disable_automatic_login_and_allow_manual_login() {
        let s = school_server("ok").await;
        s.auth.vault.enabled.store(true, Ordering::SeqCst);
        let options = "/api/auth/login/options";
        s.auth
            .db
            .lock()
            .unwrap()
            .set_setting(
                "profile",
                &json!({
                    "owner":"previous", "auto_login":true,
                    "saved_login":{"username":"student","slot":"missing"}
                }),
            )
            .unwrap();
        let error = s
            .write_json(
                Method::POST,
                DIRECT,
                json!({
                    "username":"student","remember_password":true,"use_saved":true,"auto_login":true
                }),
                400,
            )
            .await;
        assert_eq!(error["detail"], "无法读取保存的密码，请重新输入");
        assert_eq!(s.post(options, 200).await["auto_login"], false);
        s.auth.vault.deny_writes.store(true, Ordering::SeqCst);
        s.post("/api/auth/login/forget", 500).await;
        assert_eq!(s.post(options, 200).await["username"], "student");
        let result = s.write_json(Method::POST, DIRECT, json!({
            "username":"student","password":TEST_PASSWORD,"remember_password":true,"auto_login":true
        }), 200).await;
        assert_eq!(result["status"], "ok");
        assert!(result["warning"].is_string());
        s.settle().await;
        assert_eq!(
            s.post(options, 200).await,
            json!({"username":null,"auto_login":false,"can_remember_password":true})
        );
    }

    #[tokio::test]
    async fn remembered_login_is_account_bound_and_logout_disables_auto_login() {
        let s = school_server("ok").await;
        s.auth.vault.enabled.store(true, Ordering::SeqCst);
        let options = "/api/auth/login/options";
        let restore = || {
            AuthManager::restore_from_store(
                Store::open(&s.dir.path().join("test.sqlite3")).unwrap(),
                s.secrets.clone(),
                s.host.clone(),
                Arc::new(|| Ok(Box::new(Recording::default()))),
            )
            .status()["logged_in"]
                .clone()
        };
        let first = s
            .write_json(
                Method::POST,
                DIRECT,
                json!({
                    "username":"student","password":TEST_PASSWORD,"remember_password":true
                }),
                200,
            )
            .await;
        assert_eq!(first["status"], "ok");
        s.settle().await;
        assert_eq!(restore(), false);
        assert_eq!(
            s.post(options, 200).await,
            json!({"username":"student","auto_login":false,"can_remember_password":true})
        );
        let profile = s.auth.db.lock().unwrap().get_setting("profile").unwrap();
        assert!(!profile.to_string().contains(TEST_PASSWORD.trim()));
        let slot = profile["saved_login"]["slot"].as_str().unwrap();
        assert!(s.auth.vault.read(slot).unwrap() == TEST_PASSWORD);
        s.post("/api/auth/logout", 200).await;
        s.write_json(
            Method::POST,
            DIRECT,
            json!({"username":"other","use_saved":true,"remember_password":true}),
            400,
        )
        .await;
        let next = s
            .write_json(
                Method::POST,
                DIRECT,
                json!({
                    "username":"student","use_saved":true,"remember_password":true,"auto_login":true
                }),
                200,
            )
            .await;
        assert_eq!(next["status"], "ok");
        assert!(!next.to_string().contains(TEST_PASSWORD.trim()));
        s.settle().await;
        assert_eq!(restore(), true);
        s.post("/api/auth/logout", 200).await;
        assert_eq!(restore(), false);
        assert_eq!(
            s.post(options, 200).await,
            json!({"username":"student","auto_login":false,"can_remember_password":true})
        );
        s.post("/api/auth/login/forget", 200).await;
        assert!(s.auth.vault.read(slot).is_err());
        assert!(s.post(options, 200).await["username"].is_null());
    }

    #[tokio::test]
    async fn direct_login_manual_captcha_retry() {
        let s = school_server("captcha").await;
        let prep = s.post(PREPARE, 200).await;
        assert_eq!(prep["captcha_required"], true);
        assert_eq!(prep["captcha_image"], "data:image/jpeg;base64,/wAA");
        assert_ne!(
            s.post(CAPTCHA_ROUTE, 200).await["challenge_id"],
            prep["challenge_id"]
        );
        let missing = direct(&s, &prep["challenge_id"], "").await;
        assert_eq!(missing["status"], "captcha_required");
        assert_eq!(missing["captcha_image"], "data:image/jpeg;base64,/wAB");
        assert_ne!(missing["challenge_id"], prep["challenge_id"]);
        let wrong = direct(&s, &missing["challenge_id"], "wrong").await;
        assert_eq!(wrong["status"], "captcha_required");
        assert_eq!(wrong["captcha_image"], "data:image/jpeg;base64,/wAC");
        assert_eq!(wrong["error"], "验证码错误");
        assert_eq!(
            direct(&s, &wrong["challenge_id"], " correct ").await["status"],
            "ok"
        );
        s.settle().await;
    }
    #[tokio::test]
    async fn direct_login_rejections_and_recording_failure() {
        for (mode, msg) in [
            ("wrong", "密码不正确"),
            ("external", "跳转地址不安全"),
            ("teacher", "请在教学空间切换为学生角色后重试"),
            ("mfa", "额外安全验证"),
        ] {
            let s = school_server(mode).await;
            let response = direct(&s, &Value::Null, "").await;
            assert_eq!(
                response["status"],
                if mode == "mfa" {
                    "fallback_required"
                } else {
                    "error"
                }
            );
            assert!(
                response["error"].as_str().unwrap().contains(msg),
                "{response}"
            );
            if mode == "wrong" {
                assert!(response["challenge_id"].is_string())
            }
            assert_eq!(s.auth.status()["logged_in"], false);
        }
        let s = school_server("no_recording").await;
        let response = direct(&s, &Value::Null, "").await;
        assert_eq!(response["auth"]["logged_in"], true);
        assert_eq!(response["auth"]["recording_authorized"], false);
        s.settle().await;
    }
    #[tokio::test]
    async fn direct_login_requires_session_csrf_and_credentials() {
        let s = Server::start(false).await;
        for path in [
            DIRECT,
            PREPARE,
            CAPTCHA_ROUTE,
            "/api/auth/login/options",
            "/api/auth/login/forget",
        ] {
            assert_eq!(
                s.request(Method::POST, path).send().await.unwrap().status(),
                403
            );
            assert_eq!(
                s.client
                    .post(s.url(path))
                    .header("X-BUAA-Local", "1")
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403
            );
        }
        for body in [
            json!({"username":" ","password":"x"}),
            json!({"username":"student","password":""}),
        ] {
            assert_eq!(
                s.write_json(Method::POST, DIRECT, body, 400).await["detail"],
                "请输入学号和密码"
            );
        }
    }

    fn payload(id: &str) -> PortalLoginPayload {
        PortalLoginPayload {
            user_id: id.into(),
            name: String::new(),
            token: "portal-secret".into(),
            refresh_token: "refresh-secret".into(),
            role: "01".into(),
        }
    }
    #[tokio::test]
    async fn opening_a_lesson_fetches_once_without_model_refinement() {
        let s = Server::start(false).await;
        s.connect("abc").await;
        s.job("/api/courses/c/sync", "completed").await;
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        *s.auth.material_events.lock().unwrap() = Some(tx);
        for _ in 0..2 {
            s.job("/api/lessons/1/open", "completed").await;
            assert_eq!(
                s.get("/api/lessons/1").await["lesson"]["has_materials"],
                true
            );
        }
        assert_eq!(s.school.1.lock().unwrap().as_slice(), ["1"]);
        assert!(events.try_recv().is_err());
    }

    #[tokio::test]
    async fn login_restore_sync_and_materials() {
        let s = Server::start(false).await;
        s.post("/api/sync", 401).await;
        let state = s.connect("abc").await;
        assert_eq!(state["auth"]["logged_in"], true);
        assert_eq!(state["auth"]["recording_authorized"], true);
        assert_eq!(state["auth"]["profile"]["name"], "北航同学");
        let creds = s.secrets.load(&derive_owner_id("abc")).unwrap().unwrap();
        assert!(creds.recording.as_deref() == Some("rec"));
        assert_eq!(
            s.job("/api/sync", "completed").await["courses"][0]["id"],
            "c"
        );
        s.job("/api/courses/c/sync", "completed").await;
        s.job("/api/lessons/1/materials", "completed").await;
        let lesson = s.get("/api/lessons/1").await;
        assert_eq!(lesson["materials"]["platform_summary"]["overview"], "概览");
        assert_eq!(lesson["materials"]["platform_chapters"][0]["title"], "章节");
        let path = s.dir.path().join("test.sqlite3");
        for file in std::fs::read_dir(s.dir.path()).unwrap().flatten() {
            let bytes = std::fs::read(file.path()).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains("-secret"));
        }
        assert!(!state.to_string().contains("-secret"));
        let restored = AuthManager::restore_from_store(
            Store::open(&path).unwrap(),
            s.secrets.clone(),
            s.host.clone(),
            Arc::new(|| Ok(Box::new(Recording::default()))),
        );
        assert_eq!(restored.status(), state["auth"]);
    }
    #[tokio::test]
    async fn refresh_transport_and_expiry() {
        let s = Server::start(false).await;
        s.connect("abc").await;
        let owner = derive_owner_id("abc");
        *s.school.0.lock().unwrap() = "refresh";
        s.job("/api/sync", "completed").await;
        let c = s.secrets.load(&owner).unwrap().unwrap();
        assert!(c.token == "new-secret" && c.refresh == "new-refresh");
        *s.school.0.lock().unwrap() = "offline";
        assert!(s.job("/api/sync", "failed").await["auth"]["message"]
            .as_str()
            .unwrap()
            .contains("VPN"));
        assert!(s.secrets.load(&owner).unwrap() == Some(c));
        *s.school.0.lock().unwrap() = "recording";
        assert_eq!(
            s.job("/api/courses/c/sync", "failed").await["auth"]["recording_authorized"],
            false
        );
        s.post("/api/lessons/1/materials", 401).await;
        assert!(s.secrets.load(&owner).unwrap().unwrap().recording.is_none());
        *s.school.0.lock().unwrap() = "expired";
        s.job("/api/sync", "failed").await;
        for _ in 0..2 {
            assert_eq!(
                s.post("/api/automations/run-due", 200).await["queued"],
                json!([])
            );
            assert!(s.get("/api/today").await["auth_warning"]
                .as_str()
                .unwrap()
                .contains("过期"));
        }
        let feed = s.get("/api/notifications").await;
        assert_eq!(
            rows(&feed["notifications"])
                .iter()
                .filter(|n| n["category"] == "login_expired")
                .count(),
            1
        );
        assert_eq!(
            s.post("/api/sync", 401).await["detail"],
            "学校登录已过期，请重新登录"
        );
        assert!(s.secrets.load(&owner).unwrap().is_none());
    }
    #[tokio::test]
    async fn isolation_and_logout() {
        let s = Server::start(false).await;
        s.connect("A").await;
        s.job("/api/courses/c/sync", "completed").await;
        s.connect("B").await;
        assert_eq!(s.get("/api/courses/c").await["lessons"], json!([]));
        assert!(s.secrets.load(&derive_owner_id("B")).unwrap().is_some());
        assert_eq!(s.post("/api/auth/logout", 200).await["logged_in"], false);
        assert!(s.secrets.load(&derive_owner_id("A")).unwrap().is_some());
        assert!(s.secrets.load(&derive_owner_id("B")).unwrap().is_none());
        assert_eq!(s.get("/api/state").await["courses"][0]["id"], "c");
        s.connect("A").await;
        assert_eq!(s.get("/api/courses/c").await["lessons"][0]["id"], "1");
    }
    #[tokio::test]
    async fn closed_or_forged_login_cannot_commit() {
        let s = Server::start(false).await;
        s.post("/api/auth/login", 202).await;
        let n = s.host.0.lock().unwrap().clone();
        s.auth.submit("wrong", payload("A"));
        assert!(s.auth.waiting(&n));
        s.auth.closed(&n);
        s.auth.submit(&n, payload("A"));
        assert_eq!(s.auth.status()["state"], "offline");
        assert!(s.secrets.load(&derive_owner_id("A")).unwrap().is_none());
    }
    impl Server {
        async fn write_json(&self, method: Method, path: &str, data: Value, status: u16) -> Value {
            let r = self
                .request(method, path)
                .header("X-BUAA-Local", "1")
                .json(&data)
                .send()
                .await
                .unwrap();
            let code = r.status();
            let body: Value = r.json().await.unwrap();
            assert_eq!(code, status, "{body}");
            body
        }
        fn seed_lessons(&self, o: &str, ids: &[&str]) {
            let mut db = self.auth.db.lock().unwrap();
            for id in ids {
                db.put(o,Kind::Lesson,id,&json!({"course_id":"c","id":id,"date":format!("2026-09-0{id}"),"title":format!("第{id}讲"),"has_recording":*id!="2","recording_course_id":"r"})).unwrap()
            }
        }
        async fn run_batch(&self, data: Value) -> Value {
            let path = "/api/courses/c/batch-fetch";
            let job = self.write_json(Method::POST, path, data, 202).await;
            assert_eq!(job["kind"], "batch-fetch");
            self.settle().await;
            self.get(path).await
        }
    }
    #[tokio::test]
    async fn regression_course_counts_follow_local_catalogue() {
        let s = Server::start(false).await;
        s.connect("abc").await;
        let owner = derive_owner_id("abc");
        s.seed_lessons(&owner, &["1", "2", "3"]);
        s.seed_lessons("other", &["4"]);
        {
            let mut db = s.auth.db.lock().unwrap();
            db.merge_school_records(
                &owner,
                &[
                    json!({"kind":"course","id":"c","body":{"lesson_count":0,"recording_count":0}}),
                    json!({"kind":"course","id":"d","body":{"id":"d","semester":"term"}}),
                ],
            )
            .unwrap();
        }
        let state = s.get("/api/state").await;
        let courses = rows(&state["courses"]);
        let course = courses.iter().find(|c| c["id"] == "c").unwrap();
        assert_eq!(course["recording_count"], 2);
        assert_eq!(course["lesson_count"], 3);
        assert_eq!(s.get("/api/courses/c").await["course"], *course);
        assert!(courses.iter().find(|c| c["id"] == "d").unwrap()["recording_count"].is_null());
    }

    #[tokio::test]
    async fn regression_schedule_prefers_recent_changes_without_losing_other_weeks() {
        let s = Server::start(true).await;
        {
            let mut db = s.auth.db.lock().unwrap();
            db.put("a",Kind::Meta,"semester_schedule",&json!({"semester":"s","synced_at":"2026-12-01T00:00:00Z",
                "rows":[{"date":"2026-09-07","name":"历史课"},{"date":"2026-12-28","name":"已调课"}]})).unwrap();
            db.put(
                "a",
                Kind::Meta,
                "schedule",
                &json!({"semester":"s","synced_at":"2026-12-21T00:00:00Z",
                "rows":[{"date":"2026-12-28","name":"商法"},{"date":"2027-01-04","name":"商法"}]}),
            )
            .unwrap();
        }
        let state = s.get("/api/state").await;
        let names = rows(&state["timetable"]["rows"])
            .iter()
            .map(|r| r["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, ["历史课", "商法", "商法"]);
        s.auth.db.lock().unwrap().put("a",Kind::Meta,"schedule",&json!({"semester":"x","synced_at":"2026-12-22T00:00:00Z","rows":[{"date":"2026-12-28","name":"其他学期"}]})).unwrap();
        assert_eq!(
            s.get("/api/state").await["timetable"]["rows"][1]["name"],
            "已调课"
        );
    }

    #[test]
    fn imported_weekly_snapshot_does_not_hide_the_rolling_schedule() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let semester = json!({"id":"s"});
        db.put(
            "a",
            Kind::Meta,
            "automation_schedule",
            &json!({
                "synced_at":"2026-12-21T09:00:00Z",
                "rows":[{"date":"2026-12-21"},{"date":"2026-12-28"}]
            }),
        )
        .unwrap();
        // Electron wrote the weekly subset just after writing the rolling window.
        let mut schedule =
            json!({"synced_at":"2026-12-21T09:00:01Z","rows":[{"date":"2026-12-21"}]});
        let read = |data: &Value| timetable(&db, "a", &semester, data).unwrap()["rows"].clone();
        assert_eq!(rows(&read(&schedule)).len(), 2);
        schedule["semester"] = json!("s");
        schedule["synced_at"] = json!("2026-12-21T09:00:00Z");
        assert_eq!(rows(&read(&schedule)).len(), 2);
        schedule["synced_at"] = json!("2026-12-22T09:00:00Z");
        assert_eq!(read(&schedule), schedule["rows"]);
        schedule["semester"] = json!("other");
        assert_eq!(rows(&read(&schedule)).len(), 2);
    }

    async fn pending_course_login() -> Server {
        let s = school_server("later_course").await;
        assert_eq!(
            direct(&s, &Value::Null, "").await["auth"]["recording_authorized"],
            false
        );
        s.settle().await;
        let owner = derive_owner_id("abc");
        s.auth
            .db
            .lock()
            .unwrap()
            .put(
                &owner,
                Kind::Course,
                "b",
                &json!({"id":"b","name":"乙","semester":"term"}),
            )
            .unwrap();
        s
    }

    #[tokio::test]
    async fn regression_pack_authorizes_and_exports_before_course_entry() {
        let s = pending_course_login().await;
        let path = "/api/courses/b/pack/run";
        s.write_json(
            Method::POST,
            path,
            json!({"format":"zip","mode":"full"}),
            202,
        )
        .await;
        for _ in 0..200 {
            let run = s.get(path).await;
            if run["status"] != "running" {
                assert_eq!(run["status"], "completed", "{run}");
                assert_eq!(run["result"]["included_lessons"], 1);
                assert_eq!(
                    s.get("/api/state").await["courses"][0]["recording_count"],
                    1
                );
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("pack not complete");
    }

    #[tokio::test]
    async fn regression_batch_can_authorize_before_opening_course() {
        let s = pending_course_login().await;
        s.write_json(Method::POST, "/api/courses/b/batch-fetch", json!({}), 202)
            .await;
        let state = s.settle().await;
        assert_eq!(state["auth"]["recording_authorized"], true);
        assert_eq!(
            s.get("/api/courses/b/batch-fetch").await["lessons"][0]["has_transcript"],
            true
        );
    }

    #[tokio::test]
    async fn timetable_and_catalogue() {
        let s = Server::start(false).await;
        s.post("/api/timetable/sync", 401).await;
        s.connect("abc").await;
        let state = s.job("/api/timetable/sync", "completed").await;
        assert_eq!(state["timetable"]["complete"], true);
        assert_eq!(state["timetable"]["semester"], "term");
        let state = s.run_batch(json!({})).await;
        assert_eq!(state["partial"], 1);
        assert_eq!(state["lessons"][0]["has_transcript"], true);
    }
    #[tokio::test]
    async fn batch_retry_and_resume() {
        let s = Server::start(false).await;
        s.connect("abc").await;
        s.seed_lessons(&derive_owner_id("abc"), &["1", "2", "3", "4", "5"]);
        *s.school.0.lock().unwrap() = "mixed";
        let b = s.run_batch(json!({})).await;
        assert_eq!(b["completed"], 1, "{b}");
        assert_eq!(b["no_recording"], 1);
        assert_eq!(b["failed"], 1);
        assert_eq!(b["partial"], 2);
        assert_eq!(b["lessons"][3]["has_summary"], false);
        assert_eq!(b["lessons"][3]["has_slides"], true);
        assert_eq!(
            s.get("/api/courses/c/pack").await["lessons"][3]["missing"],
            json!(["no_platform_summary"])
        );
        s.school.1.lock().unwrap().clear();
        *s.school.0.lock().unwrap() = "retry";
        let b = s.run_batch(json!({"retry_failed_only":true})).await;
        assert_eq!(b["failed"], 0);
        assert_eq!(*s.school.1.lock().unwrap(), ["3"]);
        s.school.1.lock().unwrap().clear();
        s.run_batch(json!({})).await;
        assert_eq!(*s.school.1.lock().unwrap(), ["5"]);
    }
    #[tokio::test]
    async fn batch_stops_at_expiry() {
        let s = Server::start(false).await;
        s.connect("abc").await;
        s.seed_lessons(&derive_owner_id("abc"), &["1", "3", "4"]);
        *s.school.0.lock().unwrap() = "interrupt";
        let b = s.run_batch(json!({})).await;
        assert!(b["completed"].as_u64().unwrap_or(0) >= 1, "{b}");
        assert!(b["pending"].as_u64().unwrap_or(0) >= 1, "{b}");
        assert_eq!(b["status"], "partial");
        assert!(b["error"].as_str().unwrap().contains("重新登录"));
        assert_eq!(s.auth.status()["logged_in"], false);
        assert!(s.school.1.lock().unwrap().iter().any(|id| id == "3"));
    }
    #[tokio::test]
    async fn restart_recovers_orphaned_running_jobs_and_batches() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("recover.sqlite3");
        let owner = derive_owner_id("abc");
        {
            let mut store = Store::open(&db_path).unwrap();
            store
                .set_setting("profile", &json!({"owner": owner, "name": "同学"}))
                .unwrap();
            store
                .put(
                    &owner,
                    Kind::Course,
                    "c",
                    &json!({"id": "c", "name": "课", "semester": "s"}),
                )
                .unwrap();
            store
                .put(
                    &owner,
                    Kind::Job,
                    "j1",
                    &json!({"id": "j1", "status": "running", "kind": "batch-fetch"}),
                )
                .unwrap();
            store
                .put(
                    &owner,
                    Kind::Meta,
                    "batch_fetch:c",
                    &json!({"course_id": "c", "status": "running", "lessons": [{"lesson_id": "1", "status": "fetching"}]}),
                )
                .unwrap();
        }
        let store = Store::open(&db_path).unwrap();
        let auth = AuthManager::restore_from_store(
            store,
            Arc::new(MemorySecretStore::default()),
            Arc::new(MockHost::default()),
            Arc::new(|| Ok(Box::new(Recording::default()))),
        );
        let db = auth.db.lock().unwrap();
        assert_eq!(
            db.get(&owner, Kind::Job, "j1").unwrap().unwrap()["status"],
            "failed"
        );
        let recovered = db
            .get(&owner, Kind::Meta, "batch_fetch:c")
            .unwrap()
            .unwrap();
        assert_ne!(recovered["status"], "running");
    }
    #[tokio::test]
    async fn offline_pack_export_and_isolation() {
        let s = Server::start(true).await;
        s.auth
            .db
            .lock()
            .unwrap()
            .set_setting("model", &json!({}))
            .unwrap();
        let path = "/api/courses/c/pack";
        let export = "/api/courses/c/pack/export";
        let view = s.get(path).await;
        assert_eq!(view["config"]["format"], "zip");
        assert!(view["last_export"].is_null());
        assert_eq!(view["summary"]["new_lessons"], 2, "{view}");
        let cfg = s
            .write_json(
                Method::PUT,
                "/api/courses/c/pack/config",
                json!({"max_volume_bytes":300000}),
                200,
            )
            .await;
        assert_eq!(s.get(path).await["config"], cfg);
        let full = s
            .write_json(Method::POST, export, json!({"mode":"full"}), 200)
            .await;
        let url = full["download_url"].as_str().unwrap();
        let r = s.request(Method::GET, url).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(r.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("UTF-8''%"));
        let zip = zip::ZipArchive::new(io::Cursor::new(r.bytes().await.unwrap())).unwrap();
        assert!(zip.file_names().any(|name| name == "00-课程索引.md"));
        assert!(zip.file_names().any(|name| name == "01-课堂.md"));
        assert!(zip.file_names().any(|name| name == "02-另一课.md"));
        s.seed_lessons("a", &["3", "4"]);
        let inc = json!({"mode":"new_lessons_only"});
        let next = s.write_json(Method::POST, export, inc.clone(), 200).await;
        assert_eq!(next["included_lessons"], 2);
        assert_eq!(
            s.write_json(Method::POST, export, inc, 200).await["empty_diff"],
            true
        );
        let before = s.get(path).await;
        assert_eq!(before["summary"]["unchanged_lessons"], 4);
        s.write_json(Method::POST, export, json!({"format":"pdf"}), 400)
            .await;
        assert_eq!(s.get(path).await["last_export"], before["last_export"]);
        {
            let mut db = s.auth.db.lock().unwrap();
            db.put("b", Kind::Course, "c", &json!({"id":"c"})).unwrap();
            db.set_setting("profile", &json!({"owner":"b"})).unwrap();
        }
        assert_eq!(
            s.request(Method::GET, url).send().await.unwrap().status(),
            404
        );
    }
    #[tokio::test]
    async fn scoped_batches() {
        let s = Server::start(false).await;
        s.connect("abc").await;
        s.seed_lessons(&derive_owner_id("abc"), &["1", "3", "4"]);
        let b = s
            .run_batch(json!({"scope":"selected","lesson_ids":["4"]}))
            .await;
        assert_eq!(b["pending"], 2);
        s.run_batch(
            json!({"scope":"date_range","start_date":"2026-09-03","end_date":"2026-09-03"}),
        )
        .await;
        assert_eq!(*s.school.1.lock().unwrap(), ["4", "3"]);
    }
    #[tokio::test]
    async fn pack_text_volumes_and_updates() {
        let s = Server::start(true).await;
        let path = "/api/courses/c/pack/export";
        let single = s
            .write_json(
                Method::POST,
                path,
                json!({"format":"markdown","split_by_lesson":false}),
                200,
            )
            .await;
        assert!(single["filename"].as_str().unwrap().ends_with(".md"));
        let r = s
            .request(Method::GET, single["download_url"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert!(r.text().await.unwrap().contains("课堂内容"));
        {
            let mut db = s.auth.db.lock().unwrap();
            let mut l = db.get("a", Kind::Lesson, "1").unwrap().unwrap();
            l["title"] = "更名课次".into();
            db.put("a", Kind::Lesson, "1", &l).unwrap();
        }
        let changed = s
            .write_json(Method::POST, path, json!({"mode":"new_and_updated"}), 200)
            .await;
        assert_eq!(changed["included_lessons"], 1);
        let split = s
            .write_json(
                Method::POST,
                path,
                json!({"format":"txt","max_volume_bytes":240,"split_by_lesson":false}),
                200,
            )
            .await;
        assert!(split["volume_count"].as_u64().unwrap() > 1, "{split}");
        let r = s
            .request(Method::GET, split["download_url"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        let zip = zip::ZipArchive::new(io::Cursor::new(r.bytes().await.unwrap())).unwrap();
        assert_eq!(
            zip.file_names()
                .filter(|n| n.starts_with("vol-") && n.ends_with(".txt"))
                .count() as u64,
            split["volume_count"].as_u64().unwrap()
        );
    }

    #[tokio::test]
    async fn daily_offline_persistence_and_notifications() {
        let s = Server::start(true).await;
        let path = s.dir.path().join("test.sqlite3");
        let mut db = Store::open(&path).unwrap();
        db.set_setting("model", &json!({})).unwrap();
        db.put(
            "a",
            Kind::Lesson,
            "l",
            &json!({"id":"l","course_id":"c","date":"2026-01-01"}),
        )
        .unwrap();
        db.put("a", Kind::Material, "l", &json!({"slides":[{}]}))
            .unwrap();
        let due = (Utc::now() + chrono::Duration::hours(8)).date_naive();
        db.put(
            "a",
            Kind::Task,
            "x",
            &json!({"id":"x","confirmed":true,"text":"报告","due_date":due}),
        )
        .unwrap();
        drop(db);
        let write = |method, path, body: Value| {
            s.request(method, path)
                .header("X-BUAA-Local", "1")
                .json(&body)
                .send()
        };
        let home = s.get("/api/today").await;
        assert_eq!(home["is_free_day"], true);
        assert_eq!(home["recent_replays"][0]["unread"], true);
        assert_eq!(home["upcoming_tasks"].as_array().unwrap().len(), 1);
        assert_eq!(
            write(Method::POST, "/api/today/read", json!({"mark_all":true}))
                .await
                .unwrap()
                .status(),
            200
        );
        assert_eq!(
            write(
                Method::PUT,
                "/api/today/progress",
                json!({"lesson_id":"l","course_id":"c","position_seconds":12.5})
            )
            .await
            .unwrap()
            .status(),
            200
        );
        let home = s.get("/api/today").await;
        assert_eq!(home["continue_reading"][0]["position_seconds"], 12.5);
        assert_eq!(home["recent_replays"][0]["unread"], false);
        let url = "/api/notifications/settings";
        assert_eq!(
            write(Method::PUT, url, json!({"quiet_hours":{"start":"7:00"}}))
                .await
                .unwrap()
                .status(),
            400
        );
        assert_eq!(
            write(Method::PUT, url, json!({"enabled":false}))
                .await
                .unwrap()
                .status(),
            200
        );
        assert_eq!(s.get(url).await["enabled"], false);
        let feed = s.get("/api/notifications").await;
        assert_eq!(feed["unread_count"], 1);
        assert_eq!(
            write(
                Method::POST,
                "/api/notifications/read",
                json!({"ids":[feed["notifications"][0]["id"]]})
            )
            .await
            .unwrap()
            .status(),
            200
        );
        assert_eq!(s.get("/api/notifications").await["unread_count"], 0);
        let mut db = Store::open(&path).unwrap();
        assert_eq!(
            db.get("a", Kind::Meta, "reading_progress")
                .unwrap()
                .unwrap()[0]["position_seconds"],
            12.5
        );
        db.put(
            "a",
            Kind::Task,
            "x",
            &json!({"id":"x","confirmed":true,"due_date":due.succ_opt()}),
        )
        .unwrap();
        let feed = s.get("/api/notifications").await;
        assert_eq!(feed["unread_count"], 1);
        assert_eq!(feed["notifications"][0]["deliver_system"], false);
    }

    #[tokio::test]
    async fn due_and_backfill() {
        let s = Server::start(false).await;
        s.connect("abc").await;
        s.job("/api/sync", "completed").await;
        let put = s
            .request(Method::PUT, "/api/courses/c/automation")
            .header("X-BUAA-Local", "1")
            .json(&json!({"enabled":true}))
            .send()
            .await
            .unwrap();
        assert_eq!(put.status(), 200);
        let url = "/api/automations/run-due";
        assert_eq!(s.post(url, 200).await["queued"], json!(["c"]));
        assert_eq!(s.post(url, 200).await["queued"], json!([]));
        s.settle().await;
        let response = s
            .request(Method::POST, "/api/automations/backfill")
            .header("X-BUAA-Local", "1")
            .json(&json!({"course_ids":["c","other"]}))
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(response["queued"], json!(["c"]));
        assert_eq!(response["skipped"], json!(["other"]));
        s.settle().await;
        let feed = s.get("/api/notifications").await;
        assert_eq!(
            rows(&feed["notifications"])
                .iter()
                .filter(|n| n["category"] == "materials_ready")
                .count(),
            1,
            "{feed}"
        );
    }
}
