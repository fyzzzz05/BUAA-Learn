use super::*;
pub(super) async fn login(State(s): State<Shared>) -> Result<(StatusCode, Json<Value>), ApiError> {
    tokio::task::spawn_blocking(move || {
        s.auth.start_login();
        (StatusCode::ACCEPTED, Json(s.auth.status()))
    })
    .await
    .map_err(|_| INTERNAL)
}
pub(super) async fn login_prepare(State(s): State<Shared>) -> ApiResult {
    tokio::task::spawn_blocking(move || {
        s.cas
            .prepare()
            .map(Json)
            .map_err(|msg| ApiError(StatusCode::BAD_GATEWAY, msg))
    })
    .await
    .map_err(|_| INTERNAL)?
}

pub(super) async fn login_options(State(s): State<Shared>) -> ApiResult {
    let can_remember_password = s.auth.vault.supported();
    database(s, move |db, _, _| {
        let p = db.get_setting("profile")?;
        let username = p["saved_login"]["username"].as_str().filter(|_| can_remember_password);
        Ok(json!({"username": username, "auto_login":p["auto_login"] == true, "can_remember_password":can_remember_password}))
    })
    .await
}

pub(super) async fn forget_password(State(s): State<Shared>) -> ApiResult {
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
pub(super) struct DirectLogin {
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
pub(super) async fn login_direct(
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

pub(super) async fn logout(State(s): State<Shared>) -> ApiResult {
    tokio::task::spawn_blocking(move || {
        s.auth.logout();
        Json(s.auth.status())
    })
    .await
    .map_err(|_| INTERNAL)
}
