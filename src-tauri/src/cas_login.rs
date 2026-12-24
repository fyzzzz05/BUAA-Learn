//! Interactive CAS login with optional native credential storage.
use crate::{
    auth::AuthManager,
    sso::{self, PortalLoginPayload},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use cookie::{time::OffsetDateTime, Cookie};
use regex::Regex;
use reqwest::{
    blocking::{Client, RequestBuilder, Response},
    header,
    redirect::Policy,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use url::Url;

const INVALID: &str = "学校登录接口返回异常，请重试";
const NETWORK: &str = "无法连接学校网络，请确认已接入校园网或北航 VPN 后重试";
const UNSAFE: &str = "学校登录跳转地址不安全，已停止登录";
const FALLBACK: &str = "当前账号需要额外安全验证，请点击下方「微信扫码 / 学校网页登录」完成认证";
const CAPTCHA: &str = "请输入图形验证码";
const TTL: Duration = Duration::from_secs(300);
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone)]
pub(crate) struct Endpoints {
    sso_base: String,
    spoc_base: String,
    #[cfg(test)]
    allow_insecure_test: bool,
}
impl Default for Endpoints {
    fn default() -> Self {
        Self {
            sso_base: "https://sso.buaa.edu.cn".into(),
            spoc_base: "https://spoc.buaa.edu.cn".into(),
            #[cfg(test)]
            allow_insecure_test: false,
        }
    }
}

impl Endpoints {
    #[cfg(test)]
    pub(crate) fn local(base: String) -> Self {
        Self {
            sso_base: base.clone(),
            spoc_base: base,
            allow_insecure_test: true,
        }
    }
    fn check(&self, url: &Url) -> Result<()> {
        #[cfg(test)]
        if self.allow_insecure_test
            && url.scheme() == "http"
            && url.host_str() == Some("127.0.0.1")
            && url.username().is_empty()
            && url.password().is_none()
            && url.origin().ascii_serialization() == self.sso_base
        {
            return Ok(());
        }
        sso::valid_entry(url).then_some(()).ok_or(UNSAFE)
    }
    fn location(&self, r: &Response, recording: bool) -> Result<Url> {
        let location = r
            .headers()
            .get(header::LOCATION)
            .and_then(|h| h.to_str().ok())
            .ok_or(INVALID)?;
        let mut next = r.url().join(location).map_err(|_| UNSAFE)?;
        if recording {
            next = sso::upgrade_recording_url(&next).unwrap_or(next);
        }
        self.check(&next)?;
        Ok(next)
    }
}

struct Entry {
    name: String,
    value: String,
    domain: String,
    host_only: bool,
    path: String,
    secure: bool,
    expires: Option<OffsetDateTime>,
}
fn domain_matches(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|s| s.ends_with('.'))
}
#[derive(Default)]
pub(crate) struct CookieJar(Vec<Entry>);
impl CookieJar {
    fn store(&mut self, url: &Url, raw: &str) {
        let Ok(c) = Cookie::parse(raw) else { return };
        let host = url.host_str().unwrap_or_default();
        let domain = c.domain().unwrap_or(host).to_ascii_lowercase();
        if !domain_matches(host, &domain)
            || (domain != host && !domain_matches(&domain, "buaa.edu.cn"))
        {
            return;
        }
        let path = c.path().filter(|p| p.starts_with('/')).unwrap_or_else(|| {
            url.path()
                .rsplit_once('/')
                .map(|(p, _)| p)
                .filter(|p| !p.is_empty())
                .unwrap_or("/")
        });
        self.0
            .retain(|x| x.name != c.name() || x.domain != domain || x.path != path);
        let now = OffsetDateTime::now_utc();
        let expires = match c.max_age() {
            Some(age) => Some(now.saturating_add(age)),
            None => c.expires_datetime(),
        };
        if c.value().is_empty() || expires.is_some_and(|t| t <= now) {
            return;
        }
        self.0.push(Entry {
            name: c.name().into(),
            value: c.value().into(),
            domain,
            host_only: c.domain().is_none(),
            path: path.into(),
            secure: c.secure() == Some(true),
            expires,
        });
    }
    fn header(&self, url: &Url) -> String {
        let host = url.host_str().unwrap_or_default();
        let now = OffsetDateTime::now_utc();
        let mut matches = self
            .0
            .iter()
            .filter(|x| {
                (!x.secure || url.scheme() == "https")
                    && x.expires.is_none_or(|t| t > now)
                    && (host == x.domain || (!x.host_only && domain_matches(host, &x.domain)))
                    && url.path().strip_prefix(&x.path).is_some_and(|s| {
                        s.is_empty() || x.path.ends_with('/') || s.starts_with('/')
                    })
            })
            .collect::<Vec<_>>();
        matches.sort_by_key(|x| std::cmp::Reverse(x.path.len()));
        matches
            .iter()
            .map(|x| format!("{}={}", x.name, x.value))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

fn client() -> Result<Client> {
    Client::builder().redirect(Policy::none()).timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build().map_err(|_|NETWORK)
}

// Never forward POST bodies on redirects, or propagate reqwest errors containing URLs.
impl Endpoints {
    fn send(&self, jar: &mut CookieJar, req: RequestBuilder) -> Result<Response> {
        let (client, request) = req.build_split();
        let mut request = request.map_err(|_| INVALID)?;
        let url = request.url().clone();
        self.check(&url)?;
        let cookies = jar.header(&url);
        if !cookies.is_empty() {
            request
                .headers_mut()
                .insert(header::COOKIE, cookies.parse().map_err(|_| INVALID)?);
        }
        #[cfg(test)]
        if self.allow_insecure_test && url.scheme() == "https" {
            // Keep the logical school origin for cookie scoping, connect only to the test server.
            let mut wire = Url::parse(&self.sso_base).unwrap();
            wire.set_path(url.path());
            wire.set_query(url.query());
            *request.url_mut() = wire;
        }
        let r = client.execute(request).map_err(|_| NETWORK)?;
        for value in r.headers().get_all(header::SET_COOKIE) {
            if let Ok(raw) = value.to_str() {
                jar.store(&url, raw);
            }
        }
        Ok(r)
    }

    pub(crate) fn recording_grant(
        &self,
        jar: &mut CookieJar,
        mut url: Url,
    ) -> Option<RecordingGrant> {
        let client = client().ok()?;
        let mut requested_cas = false;
        let mut course_id = None;
        for _ in 0..=12 {
            let r = match self.send(jar, client.get(url.clone())) {
                Ok(r) => r,
                Err(_) => {
                    eprintln!(
                        "[buaa-login] recording grant request failed host={} path={}",
                        url.host_str().unwrap_or_default(),
                        url.path()
                    );
                    return None;
                }
            };
            if !r.status().is_redirection() && !r.status().is_success() {
                eprintln!(
                    "[buaa-login] recording grant unexpected status={} host={} path={}",
                    r.status().as_u16(),
                    url.host_str().unwrap_or_default(),
                    url.path()
                );
                return None;
            }
            if r.status().is_redirection() {
                url = match self.location(&r, true) {
                    Ok(next) => next,
                    Err(_) => {
                        eprintln!(
                            "[buaa-login] recording grant rejected redirect from host={}",
                            url.host_str().unwrap_or_default()
                        );
                        return None;
                    }
                };
                if course_id.is_none() {
                    course_id = url
                        .query_pairs()
                        .find(|(k, v)| k == "course_id" && !v.is_empty())
                        .map(|(_, v)| v.into_owned());
                }
            }
            if let Some(token) = jar.bearer() {
                return Some(RecordingGrant { token, course_id });
            }
            if r.status().is_success() {
                // Classroom returns HTML. Its SPA then starts a separate CAS
                // exchange, reusing the same single sign-on session.
                if requested_cas {
                    return None;
                }
                url = recording_cas_url(&url)?;
                requested_cas = true;
            }
        }
        None
    }
}

pub(crate) struct RecordingGrant {
    pub token: String,
    pub course_id: Option<String>,
}

fn recording_cas_url(course: &Url) -> Option<Url> {
    if !sso::valid_entry(course)
        || course.host_str() != Some("classroom.msa.buaa.edu.cn")
        || course.path().trim_end_matches('/') != "/coursedetail"
        || !course
            .query_pairs()
            .any(|(k, v)| k == "course_id" && !v.is_empty())
    {
        return None;
    }
    let (_, tenant) = course
        .query_pairs()
        .find(|(k, v)| k == "tenant_code" && !v.is_empty())?;
    let mut login = Url::parse("https://yjapi.msa.buaa.edu.cn/casapi/index.php").ok()?;
    login
        .query_pairs_mut()
        .append_pair("r", "auth/login")
        .append_pair("auType", "cmc")
        .append_pair("tenant_code", &tenant)
        .append_pair("forward", course.as_str());
    Some(login)
}

// Only a partial direct login needs the short-lived cookie jar to retry on
// the selected course. Never persist the CAS grant or pass it to the UI.
pub(crate) struct PendingRecording {
    endpoints: Endpoints,
    jar: CookieJar,
    created: Instant,
}
impl PendingRecording {
    pub(crate) fn new(endpoints: &Endpoints, jar: &mut CookieJar) -> Self {
        Self {
            endpoints: endpoints.clone(),
            jar: std::mem::take(jar),
            created: Instant::now(),
        }
    }
    pub(crate) fn available(&self) -> bool {
        self.created.elapsed() < TTL
    }
    pub(crate) fn authorize(&mut self, entry: Url) -> Option<RecordingGrant> {
        if !self.available() {
            self.jar = CookieJar::default();
            return None;
        }
        self.endpoints.recording_grant(&mut self.jar, entry)
    }
}
impl CookieJar {
    fn bearer(&self) -> Option<String> {
        let now = OffsetDateTime::now_utc();
        self.0
            .iter()
            .rev()
            .filter(|c| c.expires.is_none_or(|t| t > now))
            .find_map(|c| sso::extract_recording_bearer(&c.name, &c.domain, &c.value))
    }
}

struct Challenge {
    jar: CookieJar,
    execution: String,
    captcha_id: Option<String>,
    created_at: Instant,
}

fn field(html: &str, name: &str) -> Option<String> {
    static INPUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<input\b[^>]*>").unwrap());
    static ATTR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\s(name|value)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#).unwrap()
    });
    INPUT.find_iter(html).find_map(|tag| {
        let mut found = false;
        let mut value = None;
        for cap in ATTR.captures_iter(tag.as_str()) {
            let text = (2..=4).find_map(|i| cap.get(i))?.as_str();
            if cap[1].eq_ignore_ascii_case("name") {
                found = text.eq_ignore_ascii_case(name);
            } else if !text.is_empty() {
                value = Some(text.replace("&amp;", "&"));
            }
        }
        value.filter(|_| found)
    })
}

fn captcha_id(html: &str) -> Option<String> {
    static ID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r#"(?i)\b(captchaId|captcha-id|config\.captcha)\b["']?\s*[:=]\s*"#,
            r#"["']?([a-z0-9._%+/-]+={0,2})"#,
        ))
        .unwrap()
    });
    field(html, "captchaId").or_else(|| {
        ID.captures_iter(html).find_map(|c| {
            let id = &c[2];
            let flag = c[1].eq_ignore_ascii_case("config.captcha") && matches!(id, "0" | "1");
            (!flag
                && !matches!(
                    id.to_ascii_lowercase().as_str(),
                    "true"
                        | "false"
                        | "null"
                        | "undefined"
                        | "config.captcha"
                        | "config.captchaid"
                        | "captchaid"
                ))
            .then(|| {
                percent_encoding::percent_decode_str(id)
                    .decode_utf8_lossy()
                    .into_owned()
            })
        })
    })
}
fn extra_verification(html: &str) -> bool {
    // An optional password-change link or an inactive feature flag is not a challenge.
    static OPTIONAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r#"(?is)<a\b[^>]*>\s*修改密码\s*</a>|"#,
            r#"\b(?:risk|mfa)\b["']?\s*[:=]\s*["']?(?:false|null|0)\b"#,
        ))
        .unwrap()
    });
    static MFA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)短信验证|手机验证|动态码|二次(?:安全|身份)?验证|修改密码|\b(?:risk|mfa)\b")
            .unwrap()
    });
    MFA.is_match(&OPTIONAL.replace_all(html, ""))
}
fn page_error(html: &str, password: &str) -> Option<String> {
    static ERROR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r#"(?is)<(?:div|span|p)\b[^>]*\sid\s*=\s*["']?errorDiv\b[^>]*>"#,
            r#"(.*?)</(?:div|p|span)\s*>"#,
        ))
        .unwrap()
    });
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    let cap = ERROR.captures(html)?;
    let msg = TAG.replace_all(&cap[1], "");
    let msg = msg.trim();
    (!msg.is_empty() && msg.len() <= 512 && !msg.contains(password)).then(|| msg.to_owned())
}

#[derive(Default)]
pub(crate) struct CasLoginManager {
    endpoints: Endpoints,
    pending: Mutex<VecDeque<(String, Challenge)>>,
}
impl CasLoginManager {
    #[cfg(test)]
    pub(crate) fn local(base: String) -> Self {
        Self {
            endpoints: Endpoints::local(base),
            ..Default::default()
        }
    }
    fn save(&self, c: Challenge) -> String {
        let id = crate::bridge::token();
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|(_, c)| c.created_at.elapsed() < TTL);
        if pending.len() >= 8 {
            pending.pop_front();
        }
        pending.push_back((id.clone(), c));
        id
    }
    fn take(&self, id: &str) -> Option<Challenge> {
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|(_, c)| c.created_at.elapsed() < TTL);
        let index = pending.iter().position(|(key, _)| key == id)?;
        pending.remove(index).map(|(_, c)| c)
    }
    fn fresh(&self, client: &Client) -> Result<Challenge> {
        let mut jar = CookieJar::default();
        let req = client
            .get(format!("{}/login", self.endpoints.sso_base))
            .header(
                header::ACCEPT,
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            );
        let r = self.endpoints.send(&mut jar, req)?;
        if !r.status().is_success() {
            return Err(INVALID);
        }
        let html = r.text().map_err(|_| NETWORK)?;
        Ok(Challenge {
            jar,
            execution: field(&html, "execution").ok_or(INVALID)?,
            captcha_id: captcha_id(&html),
            created_at: Instant::now(),
        })
    }

    fn issue(&self, client: &Client, mut c: Challenge, error: Option<&str>) -> Result<Value> {
        let image = if let Some(id) = &c.captcha_id {
            let req = client
                .get(format!("{}/captcha", self.endpoints.sso_base))
                .query(&[("captchaId", id)]);
            let r = self.endpoints.send(&mut c.jar, req)?;
            if !r.status().is_success() {
                return Err("无法获取图形验证码，请刷新重试");
            }
            let mime = r
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.split(';').next())
                .unwrap_or("image/png")
                .trim()
                .to_ascii_lowercase();
            if !mime.starts_with("image/") {
                return Err(INVALID);
            }
            let bytes = r.bytes().map_err(|_| NETWORK)?;
            if bytes.is_empty() {
                return Err(INVALID);
            }
            Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
        } else {
            None
        };
        let id = self.save(c);
        Ok(match error {
            None => {
                json!({"challenge_id":id,"captcha_required":image.is_some(),"captcha_image":image,"message":""})
            }
            Some(msg) if image.is_some() => {
                json!({"status":"captcha_required","challenge_id":id,"captcha_image":image,"error":msg})
            }
            Some(msg) => json!({"status":"error","challenge_id":id,"error":msg}),
        })
    }

    pub(crate) fn prepare(&self) -> Result<Value> {
        let client = client()?;
        self.issue(&client, self.fresh(&client)?, None)
    }

    pub(crate) fn submit_direct(
        &self,
        auth: &Arc<AuthManager>,
        username: &str,
        password: &str,
        challenge_id: &str,
        captcha: &str,
        options: &Value,
    ) -> Result<Value> {
        let username = username.trim();
        let captcha = captcha.trim();
        let client = client()?;
        let mut c = match self.take(challenge_id) {
            Some(c) => c,
            None => self.fresh(&client)?,
        };
        if c.captcha_id.is_some() && captcha.is_empty() {
            return self.issue(&client, c, Some(CAPTCHA));
        }
        let mut fields = vec![
            ("username", username),
            ("password", password),
            ("execution", &c.execution),
            ("_eventId", "submit"),
            ("submit", "登录"),
            ("type", "username_password"),
        ];
        if !captcha.is_empty() {
            fields.extend([("captcha", captcha), ("captchaResponse", captcha)])
        }
        let req = client
            .post(format!("{}/login", self.endpoints.sso_base))
            .form(&fields);
        let r = self.endpoints.send(&mut c.jar, req)?;
        match r.status().as_u16() {
            200 | 401 => {
                let html = r.text().map_err(|_| NETWORK)?;
                if extra_verification(&html) {
                    return Ok(json!({"status":"fallback_required","error":FALLBACK}));
                }
                let error = page_error(&html, password);
                let Some(execution) = field(&html, "execution") else {
                    return Ok(
                        json!({"status":"error","error":error.as_deref().unwrap_or(INVALID)}),
                    );
                };
                let captcha_id = captcha_id(&html);
                let msg = error.as_deref().unwrap_or(if captcha_id.is_some() {
                    CAPTCHA
                } else {
                    "学号或密码错误，请重试"
                });
                self.issue(
                    &client,
                    Challenge {
                        jar: c.jar,
                        execution,
                        captcha_id,
                        created_at: Instant::now(),
                    },
                    Some(msg),
                )
            }
            302 => {
                let location = self.endpoints.location(&r, false)?;
                if extra_verification(location.path()) {
                    return Ok(json!({"status":"fallback_required","error":FALLBACK}));
                }
                if !c.jar.0.iter().any(|x| x.name == "CASTGC") {
                    return Err(INVALID);
                }
                let payload = self.exchange(&client, &mut c.jar, username)?;
                let mut options = options.clone();
                let mut warning = None;
                let slot = options["saved_login"]["slot"].as_str();
                let old = auth
                    .db
                    .lock()
                    .unwrap()
                    .get_setting("profile")
                    .map_err(|_| "无法读取登录设置")?;
                let new_slot = slot
                    .filter(|id| old["saved_login"]["slot"] != **id)
                    .map(str::to_owned);
                if let Some(id) = &new_slot {
                    if auth.vault.write(id, Some(password)).is_err() {
                        warning = Some("系统无法保存密码，已关闭记住密码和自动登录");
                        options = json!({"auto_login":false});
                    }
                }
                if let Err(e) =
                    auth.complete_direct_login(payload, &mut c.jar, &self.endpoints, &options)
                {
                    if let Some(id) = new_slot {
                        let _ = auth.vault.write(&id, None);
                    }
                    return Ok(json!({"status":"error","error":e}));
                }
                Ok(json!({"status":"ok","auth":auth.status(),"warning":warning}))
            }
            _ => Err(INVALID),
        }
    }
    fn exchange(
        &self,
        client: &Client,
        jar: &mut CookieJar,
        username: &str,
    ) -> Result<PortalLoginPayload> {
        let base = &self.endpoints.spoc_base;
        let mut url = Url::parse(&format!("{base}/spocnewht/cas")).map_err(|_| INVALID)?;
        for hop in 0..=8 {
            let param = |name: &str| {
                url.query_pairs()
                    .find(|(k, v)| k == name && !v.trim().is_empty())
                    .map(|(_, v)| v.into_owned())
            };
            if let Some(token) = param("token") {
                let refresh = param("refreshToken").unwrap_or_default();
                let req = client
                    .post(format!("{base}/spocnewht/sys/casLogin"))
                    .header("Token", format!("Inco-{token}"))
                    .header("X-Requested-With", "XMLHttpRequest")
                    .json(&json!({"token":token}));
                let r = self.endpoints.send(jar, req)?;
                if !r.status().is_success() {
                    return Err(INVALID);
                }
                let body: Value = r.json().map_err(|_| INVALID)?;
                return student(&body, token, refresh, username);
            }
            if hop == 8 {
                break;
            }
            let r = self.endpoints.send(jar, client.get(url))?;
            url = self.endpoints.location(&r, false)?;
        }
        Err("教学空间登录失败，请重试")
    }
}

fn student(
    body: &Value,
    token: String,
    refresh_token: String,
    username: &str,
) -> Result<PortalLoginPayload> {
    let content = &body["content"];
    if !content.is_object()
        || body
            .get("code")
            .is_some_and(|code| code != 200 && code != "200")
    {
        return Err(INVALID);
    }
    let value = |key: &str| {
        content[key]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let list = &content["jsdmList"];
    let student_role = value("jsdm").or_else(|| value("rolecode")).map_or_else(
        || {
            list.as_array()
                .is_some_and(|items| items.iter().any(|v| v == "01" || v["jsdm"] == "01"))
                || list
                    .as_str()
                    .is_some_and(|s| s.split(',').any(|r| r.trim() == "01"))
        },
        |r| r == "01",
    );
    if !student_role {
        return Err("请在教学空间切换为学生角色后重试");
    }
    // Like the SPOC web client, prefer credentials issued by casLogin.
    // The redirect may contain an older pair, and either field can rotate.
    let issued = |key: &str, fallback: String| {
        [content, &content["user"]]
            .into_iter()
            .filter_map(|source| source[key].as_str())
            .map(str::trim)
            .find(|v| !v.is_empty())
            .map(str::to_owned)
            .unwrap_or(fallback)
    };
    Ok(PortalLoginPayload {
        token: issued("token", token),
        refresh_token: issued("refreshToken", refresh_token),
        role: "01".into(),
        user_id: value("yhdm").unwrap_or(username).into(),
        name: ["xm", "yhmc", "realname"]
            .into_iter()
            .find_map(value)
            .unwrap_or("北航同学")
            .into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_is_bounded_single_use_and_expires() {
        let manager = CasLoginManager::default();
        let challenge = || Challenge {
            jar: CookieJar::default(),
            captcha_id: None,
            execution: "e".into(),
            created_at: Instant::now(),
        };
        let ids: Vec<_> = (0..9).map(|_| manager.save(challenge())).collect();
        assert!(manager.take(&ids[0]).is_none());
        assert!(manager.take(&ids[1]).is_some());
        assert!(manager.take(&ids[1]).is_none());
        let expired = manager.save(Challenge {
            created_at: Instant::now() - TTL,
            ..challenge()
        });
        assert!(manager.take(&expired).is_none());
    }
    #[test]
    fn cookie_scope_expiry_and_replacement() {
        let url = Url::parse("https://sso.buaa.edu.cn/flow/login").unwrap();
        let mut jar = CookieJar::default();
        for cookie in [
            "sid=old",
            "sid=local",
            "shared=1; Domain=.buaa.edu.cn; Secure; Path=/",
            "bad=1; Domain=edu.cn",
            "bad=2; Domain=spoc.buaa.edu.cn",
            "stale=3; Expires=Wed, 09 Jun 2021 10:18:14 GMT",
            "gone=a",
            "gone=b; Max-Age=0",
            "tmp=123",
            "tmp=",
        ] {
            jar.store(&url, cookie)
        }
        assert_eq!(jar.header(&url), "sid=local; shared=1");
        for (target, expected) in [
            ("https://sso.buaa.edu.cn/flows", "shared=1"),
            ("http://sso.buaa.edu.cn/flow", "sid=local"),
            ("https://sub.sso.buaa.edu.cn/flow", "shared=1"),
            ("https://evilbuaa.edu.cn", ""),
        ] {
            assert_eq!(jar.header(&Url::parse(target).unwrap()), expected)
        }
    }
    #[test]
    fn cas_fields_and_student_variants() {
        assert_eq!(
            field(
                "<input VALUE='a+b' type='hidden' NAME='execution'>",
                "execution"
            )
            .as_deref(),
            Some("a+b")
        );
        for html in [
            r#"config.captcha = "id-2""#,
            r#"var captchaId='id-2';"#,
            r#"<img src="/captcha?captchaId=id-2&x=1">"#,
            r#"<input name="captchaId" value="id-2">"#,
            r#"<img data-captcha-id="id-2">"#,
        ] {
            assert_eq!(captcha_id(html).as_deref(), Some("id-2"));
            assert!(!extra_verification(html));
        }
        assert!(captcha_id("config.captcha=false").is_none());
        assert_eq!(
            captcha_id("config.captcha=true; var captchaId='1'").as_deref(),
            Some("1")
        );
        assert!(!extra_verification(
            r#"<a href="/reset">修改密码</a><script>config={"mfa":false,"risk":0}</script>请输入图形验证码"#
        ));
        assert!(extra_verification("必须修改密码"));
        assert!(extra_verification(r#"<form action="/mfa">"#));
        assert!(page_error("<div id='errorDiv'>sensitive</div>", "sensitive").is_none());
        for content in [
            json!({"rolecode":"01"}),
            json!({"jsdmList":["02","01"]}),
            json!({"jsdm":"01"}),
        ] {
            let p = student(
                &json!({"content":content}),
                "token".into(),
                String::new(),
                "user",
            )
            .unwrap();
            assert_eq!(p.user_id, "user");
            assert_eq!(p.name, "北航同学");
        }
    }
    #[test]
    fn cas_login_prefers_issued_credentials_per_field_over_redirect() {
        for (fields, expected) in [
            (
                json!({"token":"issued","refreshToken":"issued-r","user":{"token":"other","refreshToken":"other-r"}}),
                ("issued", "issued-r"),
            ),
            (
                json!({"user":{"token":"nested","refreshToken":"nested-r"}}),
                ("nested", "nested-r"),
            ),
            (
                json!({"token":" ", "refreshToken":"issued-r"}),
                ("redirect", "issued-r"),
            ),
            (
                json!({"token":"issued","refreshToken":null}),
                ("issued", "redirect-r"),
            ),
        ] {
            let mut content = fields;
            content["jsdm"] = json!("01");
            let p = student(
                &json!({"code":200, "content":content}),
                "redirect".into(),
                "redirect-r".into(),
                "user",
            )
            .unwrap();
            assert_eq!((p.token.as_str(), p.refresh_token.as_str()), expected);
        }
    }
    #[test]
    fn school_targets_only() {
        let e = Endpoints::default();
        for target in [
            "https://user@sso.buaa.edu.cn",
            "https://sso.buaa.edu.cn:1443",
            "http://sso.buaa.edu.cn",
            "http://127.0.0.1",
            "https://evilbuaa.edu.cn",
        ] {
            assert!(e.check(&Url::parse(target).unwrap()).is_err())
        }
    }
    #[test]
    fn reject_offsite_token_before_exchange() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let manager = CasLoginManager::local(format!("http://{}", server.local_addr().unwrap()));
        let mock = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut buf = [0u8; 4096];
            assert!(stream.read(&mut buf).unwrap() > 0);
            stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/?token=untrusted\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        let result = manager.exchange(&client().unwrap(), &mut CookieJar::default(), "student");
        assert_eq!(result.err(), Some(UNSAFE));
        mock.join().unwrap();
    }
}
