use crate::{
    cas_login::{CookieJar, Endpoints, PendingRecording},
    secrets::{SecretStore, StoredCredentials},
    sso::*,
    transport::SchoolTransport,
};
use buaa_core::{
    network::{NetworkError as Error, Request, Response, SchoolSession, Transport},
    store::{RecordKind as Kind, Store},
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use url::Url;

pub trait LoginHost: Send + Sync {
    fn start_login(&self, nonce: String) -> Result<(), String>;
    fn navigate_recording(&self, entry_url: Url) -> Result<(), String>;
    fn read_recording_cookies(&self) -> Result<Vec<(String, String, String)>, String>;
    fn close_login(&self);
}
pub type Factory = Arc<dyn Fn() -> Result<Box<dyn SchoolTransport>, Error> + Send + Sync>;
struct Client(Box<dyn SchoolTransport>);
impl Transport for Client {
    fn send(&self, r: &Request) -> Result<Response, Error> {
        self.0.send(r)
    }
}
type Session = SchoolSession<Client>;
type Db = Arc<Mutex<Store>>;
const EXPIRED: &str = "学校登录已过期，请重新登录";
const RECORDING: &str = "录播授权已过期，请重新登录";
const STORAGE: &str = "无法访问系统凭据存储，请重试";
fn message(e: Error) -> &'static str {
    reason(&e)
}
fn reason(e: &Error) -> &'static str {
    match e {
        Error::LoginRequired => EXPIRED,
        Error::RecordingAuth => RECORDING,
        Error::Transport => "无法连接学校网络，请确认已接入校园网或北航 VPN 后重试",
        Error::InvalidResponse => "学校接口返回异常",
        Error::MissingMaterials => "课堂材料尚不可用",
    }
}
#[derive(serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum AuthState {
    Offline,
    Waiting,
    Connected,
    Error,
}
struct Active {
    session: Mutex<Session>,
    owner: String,
}
struct State {
    phase: AuthState,
    message: &'static str,
    owner: String,
    name: String,
    active: Option<Arc<Active>>,
    recording: bool,
    pending_recording: Option<PendingRecording>,
    pending: Option<String>,
    claimed: bool,
    saved: Option<Value>,
}
impl State {
    fn connect(&mut self, s: Session) {
        self.pending_recording = None;
        self.recording = s.credentials()["recording"].is_string();
        self.saved = Some(s.credentials());
        self.active = Some(Arc::new(Active {
            owner: self.owner.clone(),
            session: Mutex::new(s),
        }));
        self.connected();
    }
    fn connected(&mut self) {
        self.phase = AuthState::Connected;
        self.message = if self.recording {
            "已连接教学空间与录播系统"
        } else {
            "已连接教学空间，打开课程时将尝试连接录播系统"
        };
    }
    fn fail(&mut self, msg: &'static str) {
        self.phase = AuthState::Error;
        self.message = msg;
    }
    fn can_fetch_course(&self) -> bool {
        self.recording
            || self
                .pending_recording
                .as_ref()
                .is_some_and(PendingRecording::available)
    }
    fn current(&self, a: &Arc<Active>) -> bool {
        self.active.as_ref().is_some_and(|x| Arc::ptr_eq(x, a))
    }
}
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Batch {
    pub scope: Option<String>,
    pub lesson_ids: Vec<String>,
    pub start_date: Option<chrono::NaiveDate>,
    pub end_date: Option<chrono::NaiveDate>,
    pub retry_failed_only: bool,
}
impl Batch {
    pub fn valid(&self) -> bool {
        match self.scope.as_deref().unwrap_or("all") {
            "all" => true,
            "selected" => !self.lesson_ids.is_empty(),
            "date_range" => matches!((self.start_date,self.end_date),(Some(a),Some(b)) if a<=b),
            _ => false,
        }
    }
    fn matches(&self, l: &Value) -> bool {
        match self.scope.as_deref() {
            Some("daily") => field(l, "date")
                .get(..10)
                .and_then(|v| v.parse::<chrono::NaiveDate>().ok())
                .is_none_or(|d| Some(d) >= self.start_date),
            Some("selected") => self.lesson_ids.iter().any(|id| id == field(l, "lesson_id")),
            Some("date_range") => field(l, "date")
                .get(..10)
                .and_then(|s| s.parse().ok())
                .is_some_and(|d: chrono::NaiveDate| {
                    self.start_date <= Some(d) && Some(d) <= self.end_date
                }),
            _ => true,
        }
    }
}
pub enum Work {
    Timetable,
    Batch(String, Batch, std::path::PathBuf, String),
    Sync,
    Course(String),
    Materials(String),
    OpenLesson(String),
}
pub struct AuthManager {
    state: Mutex<State>,
    pub db: Db,
    pub(crate) vault: crate::password::Vault,
    pub(crate) material_events: Mutex<Option<tokio::sync::mpsc::UnboundedSender<(String, String)>>>,
    host: Arc<dyn LoginHost>,
    secrets: Arc<dyn SecretStore>,
    factory: Factory,
}
impl AuthManager {
    pub fn restore_from_store(
        mut store: Store,
        secrets: Arc<dyn SecretStore>,
        host: Arc<dyn LoginHost>,
        factory: Factory,
    ) -> Arc<Self> {
        let p = store.get_setting("profile").unwrap_or_default();
        let mut state = State {
            phase: AuthState::Offline,
            message: "登录北航统一身份认证，获取本学期课程",
            owner: field(&p, "owner").trim().into(),
            name: field(&p, "name").into(),
            active: None,
            recording: false,
            pending_recording: None,
            pending: None,
            claimed: false,
            saved: None,
        };
        if !state.owner.is_empty() {
            recover_interrupted_state(&mut store, &state.owner);
        }
        if !state.owner.is_empty() && p["auto_login"] != false {
            match secrets.load(&state.owner) {
                Ok(Some(c)) => {
                    let restored = factory().and_then(|t| {
                        let mut s = Session::new(Client(t), c.token, c.refresh, c.role)?;
                        if let Some(r) = c.recording {
                            s.set_recording_token(r)?
                        }
                        Ok(s)
                    });
                    match restored {
                        Ok(s) => state.connect(s),
                        Err(e) => state.fail(message(e)),
                    }
                }
                Err(_) => state.fail(STORAGE),
                Ok(None) => {}
            }
        }
        Arc::new(Self {
            state: Mutex::new(state),
            db: Arc::new(Mutex::new(store)),
            vault: Default::default(),
            material_events: Mutex::new(None),
            host,
            secrets,
            factory,
        })
    }
    pub fn status(&self) -> Value {
        let s = self.state.lock().unwrap();
        let profile = if s.owner.is_empty() {
            json!({})
        } else {
            json!({"owner":s.owner,"name":s.name})
        };
        json!({"profile":profile,"state":s.phase,"message":s.message,"logged_in":s.active.is_some(),"recording_authorized":s.recording})
    }
    pub fn start_login(&self) {
        let nonce = crate::bridge::token();
        {
            let mut s = self.state.lock().unwrap();
            if s.pending.is_some() {
                return;
            }
            s.pending = Some(nonce.clone());
            s.claimed = false;
            s.phase = AuthState::Waiting;
            s.message = "请在登录窗口完成北航统一身份认证";
            s.active = None;
            s.pending_recording = None;
            s.saved = None;
            s.recording = false;
        }
        if self.host.start_login(nonce.clone()).is_err() {
            self.abort(&nonce, "无法打开登录窗口，请重试");
        }
    }
    pub fn waiting(&self, n: &str) -> bool {
        let s = self.state.lock().unwrap();
        s.pending.as_deref() == Some(n) && !s.claimed
    }
    fn pending(&self, n: &str) -> bool {
        self.state.lock().unwrap().pending.as_deref() == Some(n)
    }
    fn abort(&self, n: &str, msg: &'static str) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.pending.as_deref() != Some(n) {
            return false;
        }
        s.pending = None;
        s.fail(msg);
        true
    }
    pub fn closed(&self, n: &str) {
        let mut s = self.state.lock().unwrap();
        if s.pending.as_deref() == Some(n) && !s.claimed {
            s.pending = None;
            s.phase = AuthState::Offline;
            s.message = "登录窗口已关闭，请重试";
        }
    }
    pub(crate) fn disable_auto_login(
        &self,
        expected_slot: Option<&str>,
    ) -> Result<(), &'static str> {
        let db = self.db.lock().unwrap();
        let mut p = db.get_setting("profile").map_err(|_| STORAGE)?;
        if expected_slot.is_some_and(|slot| p["saved_login"]["slot"] != slot) {
            return Ok(());
        }
        if p["auto_login"] == true {
            p["auto_login"] = json!(false);
            db.set_setting("profile", &p).map_err(|_| STORAGE)?;
        }
        Ok(())
    }
    pub fn logout(&self) {
        {
            let mut s = self.state.lock().unwrap();
            s.pending = None;
            s.active = None;
            s.pending_recording = None;
            s.saved = None;
            s.recording = false;
            s.phase = AuthState::Offline;
            s.message = "已断开学校连接，请重新登录";
            if self.disable_auto_login(None).is_err() {
                s.fail(STORAGE);
            }
            if !s.owner.is_empty() && self.secrets.clear(&s.owner).is_err() {
                s.fail(STORAGE)
            }
        }
        self.host.close_login();
    }
    pub fn submit(self: &Arc<Self>, n: &str, p: PortalLoginPayload) {
        {
            let mut s = self.state.lock().unwrap();
            if s.pending.as_deref() != Some(n) || s.claimed {
                return;
            }
            s.claimed = true;
        }
        match self.verify(n, p) {
            Ok(()) => {
                self.host.close_login();
                let _ = self.enqueue(Work::Sync);
            }
            Err(msg) => {
                if self.abort(n, msg) {
                    self.host.close_login()
                }
            }
        }
    }
    fn verify(&self, n: &str, p: PortalLoginPayload) -> Result<(), &'static str> {
        let p = p.validate()?;
        let owner = derive_owner_id(&p.user_id);
        let mut session = Session::new(
            Client((self.factory)().map_err(message)?),
            p.token,
            p.refresh_token,
            p.role,
        )
        .map_err(message)?;
        let terms = session.semesters().map_err(message)?;
        {
            let mut s = self.state.lock().unwrap();
            if s.pending.as_deref() != Some(n) {
                return Err(EXPIRED);
            }
            s.message = "学校登录成功，正在连接课堂录播系统";
        }
        // Android shares the cookie jar across windows. Only accept a bearer
        // issued during this login, even when a previous user never logged out.
        let previous = if cfg!(target_os = "android") {
            self.host
                .read_recording_cookies()
                .map_err(|_| "无法读取录播授权")?
                .iter()
                .filter_map(|(k, d, v)| extract_recording_bearer(k, d, v))
                .collect()
        } else {
            Vec::new()
        };
        if let Some(term) = terms.first() {
            let courses = session.courses(term).map_err(message)?;
            for c in courses.iter().take(2) {
                if !self.pending(n) {
                    return Err(EXPIRED);
                }
                let sig = match session.recording_signature(&c.id, &c.task_id) {
                    Ok(v) => v,
                    Err(Error::LoginRequired) => return Err(EXPIRED),
                    Err(_) => continue,
                };
                let Ok(entry) = build_recording_entry_url(&sig) else {
                    continue;
                };
                if !self.pending(n) || self.host.navigate_recording(entry).is_err() {
                    continue;
                }
                if let Some(r) = self.poll_cookie(n, &previous) {
                    eprintln!("[buaa-login] captured recording authorization cookie");
                    session.set_recording_token(r).map_err(message)?;
                    break;
                }
            }
        }
        let mut s = self.state.lock().unwrap();
        if s.pending.as_deref() != Some(n) {
            return Err(EXPIRED);
        }
        self.commit_login(&mut s, owner, p.name, session, None)
    }
    pub(crate) fn transport_client(&self) -> Result<Box<dyn SchoolTransport>, Error> {
        (self.factory)()
    }
    pub(crate) fn complete_direct_login(
        self: &Arc<Self>,
        payload: PortalLoginPayload,
        jar: &mut CookieJar,
        endpoints: &Endpoints,
        options: &Value,
    ) -> Result<(), &'static str> {
        let p = payload.validate()?;
        let owner = derive_owner_id(&p.user_id);
        let mut session = Session::new(
            Client(self.transport_client().map_err(message)?),
            p.token,
            p.refresh_token,
            p.role,
        )
        .map_err(message)?;
        if let Some(term) = session.semesters().map_err(message)?.first() {
            let courses = session.courses(term).map_err(message)?;
            for c in courses.iter().take(3) {
                let Ok(sig) = session.recording_signature(&c.id, &c.task_id) else {
                    continue;
                };
                let Ok(entry) = build_recording_entry_url(&sig) else {
                    continue;
                };
                if let Some(grant) = endpoints.recording_grant(jar, entry) {
                    session.set_recording_token(grant.token).map_err(message)?;
                    break;
                }
            }
        }
        let close = {
            let mut s = self.state.lock().unwrap();
            let pending = s.pending.is_some();
            self.commit_login(&mut s, owner, p.name, session, Some(options))?;
            if !s.recording {
                s.pending_recording = Some(PendingRecording::new(endpoints, jar));
            }
            pending
        };
        if close {
            self.host.close_login();
        }
        self.enqueue(Work::Sync)?;
        Ok(())
    }
    fn commit_login(
        &self,
        s: &mut State,
        owner: String,
        name: String,
        session: Session,
        options: Option<&Value>,
    ) -> Result<(), &'static str> {
        let mut profile = json!({"owner":owner,"name":name});
        if let Some(opts) = options {
            profile["auto_login"] = opts["auto_login"].clone();
            profile["saved_login"] = opts["saved_login"].clone();
        }
        let old_profile = self
            .db
            .lock()
            .unwrap()
            .get_setting("profile")
            .map_err(|_| STORAGE)?;
        // Never carry old Keychain references over to a session-only login.
        // On vault-enabled platforms defer cleanup until the next opt-in.
        let old_slot = old_profile["saved_login"]["slot"]
            .as_str()
            .or_else(|| old_profile["retired_login_slot"].as_str())
            .filter(|_| self.vault.supported());
        let new_slot = profile["saved_login"]["slot"].as_str();
        let cleanup = match (old_slot, new_slot) {
            (Some(old), None) => {
                profile["retired_login_slot"] = json!(old);
                None
            }
            (Some(old), Some(new)) if old != new => Some(old),
            _ => None,
        };
        // Keep the previous credentials recoverable until the SQLite write succeeds.
        let previous = self.secrets.load(&owner).map_err(|_| STORAGE)?;
        self.save(&owner, &session)?;
        if self
            .db
            .lock()
            .unwrap()
            .set_setting("profile", &profile)
            .is_err()
        {
            match previous {
                Some(old) => self.secrets.save(&owner, &old),
                None => self.secrets.clear(&owner),
            }
            .map_err(|_| STORAGE)?;
            return Err("无法保存账户信息");
        }
        s.pending = None;
        s.claimed = false;
        if let Some(slot) = cleanup {
            let _ = self.vault.write(slot, None);
        }
        s.owner = owner;
        s.name = name;
        s.connect(session);
        Ok(())
    }
    fn poll_cookie(&self, n: &str, previous: &[String]) -> Option<String> {
        for _ in 0..16 {
            if !self.pending(n) {
                break;
            }
            let Ok(cookies) = self.host.read_recording_cookies() else {
                break;
            };
            if let Some(token) = cookies
                .iter()
                .filter_map(|(k, d, v)| extract_recording_bearer(k, d, v))
                .find(|token| !previous.contains(token))
            {
                return Some(token);
            }
            thread::sleep(Duration::from_millis(500));
        }
        None
    }
    fn save(&self, owner: &str, s: &Session) -> Result<(), &'static str> {
        let c: StoredCredentials = serde_json::from_value(s.credentials()).map_err(|_| STORAGE)?;
        self.secrets.save(owner, &c).map_err(|_| STORAGE)
    }
    pub fn enqueue(self: &Arc<Self>, work: Work) -> Result<Value, &'static str> {
        let active = {
            let s = self.state.lock().unwrap();
            let a = s.active.clone().ok_or(if s.message == EXPIRED {
                EXPIRED
            } else {
                "请先登录北航统一身份认证"
            })?;
            if matches!(&work, Work::Batch(_,_,_,owner) if owner!=&a.owner) {
                return Err("账户已切换，请重试");
            }
            let authorized = match &work {
                Work::Sync | Work::Timetable | Work::Course(_) => true,
                Work::Batch(..) => s.can_fetch_course(),
                Work::Materials(_) | Work::OpenLesson(_) => s.recording,
            };
            if !authorized {
                return Err(if s.message == RECORDING {
                    RECORDING
                } else {
                    "录播授权未完成，请重新登录"
                });
            }
            a
        };
        let id = crate::bridge::token();
        let (kind, target) = match &work {
            Work::Sync => ("sync", ""),
            Work::Timetable => ("timetable-sync", ""),
            Work::Batch(c, ..) => ("batch-fetch", c.as_str()),
            Work::Course(c) => ("course-sync", c.as_str()),
            Work::Materials(l) | Work::OpenLesson(l) => ("materials", l.as_str()),
        };
        let now = chrono::Utc::now();
        let job = json!({"id":id,"created_at":now,"updated_at":now,"kind":kind,"target":target,"status":"queued","message":"等待同步"});
        let mut db = self.db.lock().unwrap();
        if matches!(kind, "course-sync" | "materials" | "batch-fetch") {
            if let Some(job) = db
                .list(&active.owner, Kind::Job)
                .map_err(|_| "无法读取任务")?
                .into_iter()
                .find(|j| {
                    j["target"] == target
                        && j["kind"] == kind
                        && matches!(field(j, "status"), "queued" | "running")
                })
            {
                return if kind == "batch-fetch" {
                    Err("课程正在获取中")
                } else {
                    Ok(job)
                };
            }
        }
        db.put(&active.owner, Kind::Job, &id, &job)
            .map_err(|_| "无法保存同步任务")?;
        drop(db);
        let this = self.clone();
        let mut record = job.clone();
        thread::spawn(move || {
            let mut session = active.session.lock().unwrap();
            record["status"] = "running".into();
            record["message"] = "正在同步".into();
            let _ = this
                .db
                .lock()
                .unwrap()
                .put(&active.owner, Kind::Job, &id, &record);
            use crate::bridge::daily_service;
            let daily = match &work {
                Work::Batch(c, b, ..)
                    if matches!(b.scope.as_deref(), Some("daily" | "backfill")) =>
                {
                    Some((
                        c.clone(),
                        daily_service::before(&this.db.lock().unwrap(), &active.owner, c),
                    ))
                }
                _ => None,
            };
            let result = this.run(&active, &mut session, work);
            if let Some((c, old)) = daily {
                let _ = daily_service::completed(
                    &mut this.db.lock().unwrap(),
                    &active.owner,
                    &c,
                    old,
                    matches!(result, Err(EXPIRED | RECORDING)),
                );
            }
            let (status, msg) = match result {
                Ok(()) => ("completed", "同步完成"),
                Err(m) => ("failed", m),
            };
            record["updated_at"] = json!(chrono::Utc::now());
            record["status"] = status.into();
            record["message"] = msg.into();
            let _ = this
                .db
                .lock()
                .unwrap()
                .put(&active.owner, Kind::Job, &id, &record);
        });
        Ok(job)
    }
    fn run(&self, a: &Arc<Active>, session: &mut Session, work: Work) -> Result<(), &'static str> {
        if !self.state.lock().unwrap().current(a) {
            return Err(EXPIRED);
        }
        let result = self.sync(a, session, work);
        let mut s = self.state.lock().unwrap();
        if !s.current(a) {
            return Err(EXPIRED);
        }
        let failed = result.is_err();
        if let Err(e) = result {
            match e {
                Error::LoginRequired => {
                    s.active = None;
                    s.pending_recording = None;
                    s.saved = None;
                    s.recording = false;
                    if self.secrets.clear(&a.owner).is_err() {
                        s.fail(STORAGE);
                        return Err(STORAGE);
                    }
                }
                Error::RecordingAuth => {
                    s.recording = false;
                    session.clear_recording_token();
                }
                _ => {}
            }
            s.fail(message(e));
        }
        if s.active.is_some() {
            s.recording = session.credentials()["recording"].is_string();
            self.persist_rotation(&mut s, a, session)?;
        }
        if failed {
            return Err(s.message);
        }
        if s.recording || s.message != RECORDING {
            s.connected();
        }
        Ok(())
    }
    fn persist_rotation(
        &self,
        state: &mut State,
        a: &Active,
        session: &Session,
    ) -> Result<(), &'static str> {
        let current = session.credentials();
        if state.saved.as_ref() != Some(&current) {
            if self.save(&a.owner, session).is_err() {
                state.fail(STORAGE);
                return Err(STORAGE);
            }
            state.saved = Some(current);
        }
        Ok(())
    }
    // A refresh can rotate both tokens. Commit before issuing the next request,
    // and never revive an account after a concurrent logout or account switch.
    fn checkpoint(&self, a: &Arc<Active>, session: &Session) -> Result<(), Error> {
        let mut state = self.state.lock().unwrap();
        if !state.current(a) {
            return Err(Error::LoginRequired);
        }
        self.persist_rotation(&mut state, a, session)
            .map_err(|_| Error::InvalidResponse)
    }
    fn sync(&self, a: &Arc<Active>, s: &mut Session, w: Work) -> Result<(), Error> {
        let o = &a.owner;
        let invalid = |_| Error::InvalidResponse;
        let now = chrono::Utc::now();
        let opening_lesson = matches!(w, Work::OpenLesson(_));
        let records = match w {
            Work::Batch(id, b, root, _) => return self.batch(a, s, &id, b, root),
            Work::Timetable => {
                let term = s
                    .semesters()?
                    .into_iter()
                    .next()
                    .ok_or(Error::InvalidResponse)?;
                self.checkpoint(a, s)?;
                let today = (now + chrono::Duration::hours(8)).date_naive();
                let rows = s.schedule(
                    &(today - chrono::Duration::weeks(22)).to_string(),
                    &(today + chrono::Duration::weeks(22)).to_string(),
                )?;
                vec![
                    json!({"kind":"meta","id":"semester","body":{"id":term,"synced_at":now}}),
                    json!({"kind":"meta","id":"semester_schedule","body":{"semester":term,"rows":rows,"synced_at":now}}),
                ]
            }
            Work::Sync => {
                let term = s
                    .semesters()?
                    .into_iter()
                    .next()
                    .ok_or(Error::InvalidResponse)?;
                self.checkpoint(a, s)?;
                let courses = s.courses(&term)?;
                self.checkpoint(a, s)?;
                let today = (now + chrono::Duration::hours(8)).date_naive();
                let schedule = s.schedule(
                    &(today - chrono::Duration::days(7)).to_string(),
                    &(today + chrono::Duration::days(21)).to_string(),
                )?;
                let mut records = vec![
                    json!({"kind":"meta","id":"semester","body":{"id":term,"synced_at":now}}),
                    json!({"kind":"meta","id":"schedule","body":{"semester":term,"rows":schedule,"synced_at":now}}),
                ];
                records.extend(
                    courses
                        .into_iter()
                        .map(|c| json!({"kind":"course","id":c.id,"body":c})),
                );
                records
            }
            Work::Course(id) => {
                let c = self
                    .db
                    .lock()
                    .unwrap()
                    .get(o, Kind::Course, &id)
                    .map_err(invalid)?
                    .ok_or(Error::InvalidResponse)?;
                let sig = s.recording_signature(&id, field(&c, "task_id"))?;
                self.checkpoint(a, s)?;
                let entry = build_recording_entry_url(&sig).map_err(|_| Error::InvalidResponse)?;
                // The first courses seen at sign-in may have no recording entry.
                // Retry with the selected course without holding the state lock over I/O.
                let resolved = if !s.credentials()["recording"].is_string() {
                    let mut pending = {
                        let mut state = self.state.lock().unwrap();
                        if !state.current(a) {
                            return Err(Error::LoginRequired);
                        }
                        state.pending_recording.take().ok_or(Error::RecordingAuth)?
                    };
                    let grant = pending.authorize(entry.clone());
                    let mut state = self.state.lock().unwrap();
                    if !state.current(a) {
                        return Err(Error::LoginRequired);
                    }
                    let Some(grant) = grant else {
                        state.pending_recording = Some(pending);
                        return Err(Error::RecordingAuth);
                    };
                    s.set_recording_token(grant.token)?;
                    grant.course_id
                } else {
                    None
                };
                let rid = match resolved {
                    Some(id) => id,
                    None => (self.factory)()?.recording_id(entry)?,
                };
                let lessons = s.catalogue(&rid)?;
                let mut records = vec![
                    json!({"kind":"course","id":id,"body":{"recording_id":rid,"recording_count":lessons.iter().filter(|l|l.has_recording).count(),"lesson_count":lessons.len(),"synced_at":now}}),
                ];
                for l in lessons {
                    let mut body = json!(l);
                    body["course_id"] = json!(id);
                    body["course_name"] = c["name"].clone();
                    if l.recording_course_id.is_empty() {
                        body["recording_course_id"] = json!(rid);
                    }
                    if let Some(t) =
                        chrono::DateTime::from_timestamp(l.start_at, 0).filter(|_| l.start_at > 0)
                    {
                        body["date"] = json!(t
                            .with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap())
                            .to_rfc3339())
                    }
                    records.push(json!({"kind":"lesson","id":l.id,"body":body}));
                }
                records
            }
            Work::Materials(id) | Work::OpenLesson(id) => {
                if opening_lesson
                    && self
                        .db
                        .lock()
                        .unwrap()
                        .get(o, Kind::Material, &id)
                        .map_err(invalid)?
                        .is_some()
                {
                    return Ok(());
                }
                let l = self
                    .db
                    .lock()
                    .unwrap()
                    .get(o, Kind::Lesson, &id)
                    .map_err(invalid)?
                    .ok_or(Error::InvalidResponse)?;
                let rid = field(&l, "recording_course_id");
                let course = field(&l, "course_id");
                if l["has_recording"] != true || rid.is_empty() {
                    return Err(Error::MissingMaterials);
                }
                let mut m = json!(s.materials_with_duration(
                    rid,
                    &id,
                    l["duration_seconds"].as_f64().unwrap_or_default()
                )?);
                m["course_id"] = json!(course);
                m["recording_course_id"] = json!(rid);
                self.db
                    .lock()
                    .unwrap()
                    .save_materials(o, course, &id, &m)
                    .map_err(invalid)?;
                // Selecting a lesson must never opt the student into model calls.
                if opening_lesson {
                    return Ok(());
                }
                // Batch workers use this same path. Never wait for a model or runtime here.
                if let Ok(events) = self.material_events.lock() {
                    if let Some(sender) = events.as_ref() {
                        let _ = sender.send((o.to_owned(), id));
                    }
                }
                return Ok(());
            }
        };
        self.db
            .lock()
            .unwrap()
            .merge_school_records(o, &records)
            .map_err(invalid)
    }
}
fn recover_interrupted_state(store: &mut Store, owner: &str) {
    let now = json!(chrono::Utc::now());
    if let Ok(jobs) = store.list(owner, Kind::Job) {
        for mut job in jobs {
            if matches!(field(&job, "status"), "running" | "queued") {
                let id = field(&job, "id").to_owned();
                if !id.is_empty() {
                    job["status"] = "failed".into();
                    job["message"] = "应用重启，上次任务已中断，可重新触发".into();
                    job["updated_at"] = now.clone();
                    let _ = store.put(owner, Kind::Job, &id, &job);
                }
            }
        }
    }
    if let Ok(courses) = store.list(owner, Kind::Course) {
        for course in courses {
            let cid = field(&course, "id");
            if cid.is_empty() {
                continue;
            }
            let key = format!("batch_fetch:{cid}");
            if let Ok(Some(prev)) = store.get(owner, Kind::Meta, &key) {
                let has_fetching = prev["lessons"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["status"] == "fetching"));
                if prev["status"] == "running" || has_fetching {
                    if let Ok(mut current) = batch_state(store, owner, cid) {
                        if let Some(items) = current["lessons"].as_array_mut() {
                            for item in items.iter_mut() {
                                if item["status"] == "fetching" {
                                    item["status"] = "pending".into();
                                }
                            }
                            let settled = snapshot(cid, items, false, &prev["error"], now.clone());
                            let _ = store.put(owner, Kind::Meta, &key, &settled);
                        }
                    }
                }
            }
        }
    }
}

fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

fn inventory(l: &Value, m: &Value) -> Value {
    let any = |key: &str| m[key].as_array().is_some_and(|v| !v.is_empty());
    let transcript = any("segments");
    let slides = any("slides");
    let chapters = any("platform_chapters");
    let summary = m["platform_summary"]
        .as_object()
        .is_some_and(|x| !x.is_empty());
    let mut missing = vec![];
    if !transcript {
        missing.push("原文")
    }
    if !summary && !chapters {
        missing.push("智学摘要或章节")
    }
    if !slides {
        missing.push("课件")
    }
    let (status, msg) = if l["has_recording"] != true || field(l, "recording_course_id").is_empty()
    {
        ("no_recording", "暂无录播".into())
    } else if missing.is_empty() {
        ("ready", String::new())
    } else if transcript || slides || summary || chapters {
        ("partial", format!("暂无{}", missing.join("、")))
    } else {
        ("pending", String::new())
    };
    json!({"lesson_id":l["id"],"date":l["date"],"title":l["title"],"status":status,"message":msg,"has_transcript":transcript,"has_summary":summary,"has_chapters":chapters,"has_slides":slides})
}
fn snapshot(id: &str, items: &[Value], running: bool, error: &Value, updated: Value) -> Value {
    let count = |status: &str| items.iter().filter(|l| l["status"] == status).count();
    let pending = count("pending") + count("fetching");
    let status = if running {
        "running"
    } else if !error.is_null() || count("partial") + count("failed") + pending > 0 {
        "partial"
    } else {
        "completed"
    };
    json!({"course_id":id,"lessons":items,"total":items.len(),"status":status,"completed":count("ready"),"partial":count("partial"),"failed":count("failed"),"no_recording":count("no_recording"),"pending":pending,"error":error,"updated_at":updated})
}
pub fn batch_state(db: &Store, o: &str, id: &str) -> Result<Value, buaa_core::store::StoreError> {
    let prev = db
        .get(o, Kind::Meta, &format!("batch_fetch:{id}"))?
        .unwrap_or_default();
    let mut items = Vec::new();
    for l in db
        .list(o, Kind::Lesson)?
        .into_iter()
        .filter(|v| v["course_id"] == id)
    {
        let lid = field(&l, "id");
        let m = db.get(o, Kind::Material, lid)?.unwrap_or_default();
        let mut item = inventory(&l, &m);
        if let Some(old) = prev["lessons"]
            .as_array()
            .and_then(|v| v.iter().find(|x| x["lesson_id"] == lid))
        {
            if item["status"] != "no_recording"
                && (old["status"] == "fetching"
                    || (old["status"] == "failed" && item["status"] != "ready")
                    || (item["status"] == "pending"
                        && matches!(field(old, "status"), "partial" | "no_recording")))
            {
                item["status"] = old["status"].clone();
                item["message"] = old["message"].clone();
            }
        }
        items.push(item);
    }
    items.sort_by(|a, b| {
        (field(a, "date"), field(a, "lesson_id")).cmp(&(field(b, "date"), field(b, "lesson_id")))
    });
    Ok(snapshot(
        id,
        &items,
        prev["status"] == "running",
        &prev["error"],
        prev["updated_at"].clone(),
    ))
}
impl AuthManager {
    pub fn can_fetch_course(&self, owner: &str) -> bool {
        let state = self.state.lock().unwrap();
        state.active.as_ref().is_some_and(|a| a.owner == owner) && state.can_fetch_course()
    }
    pub fn run_batch_sync(
        &self,
        owner: &str,
        id: &str,
        b: Batch,
        root: std::path::PathBuf,
    ) -> Result<(), &'static str> {
        let active = {
            let s = self.state.lock().unwrap();
            let a = s.active.clone().ok_or(if s.message == EXPIRED {
                EXPIRED
            } else {
                "请先登录北航统一身份认证"
            })?;
            if owner != a.owner {
                return Err("账户已切换，请重试");
            }
            if !s.can_fetch_course() {
                return Err(if s.message == RECORDING {
                    RECORDING
                } else {
                    "录播授权未完成，请重新登录"
                });
            }
            a
        };
        let mut session = active.session.lock().unwrap();
        self.run(
            &active,
            &mut session,
            Work::Batch(id.into(), b, root, active.owner.clone()),
        )
    }
    fn batch(
        &self,
        a: &Arc<Active>,
        s: &mut Session,
        id: &str,
        b: Batch,
        root: std::path::PathBuf,
    ) -> Result<(), Error> {
        let o = &a.owner;
        let invalid = |_| Error::InvalidResponse;
        let load = || -> Result<Vec<Value>, Error> {
            Ok(
                batch_state(&self.db.lock().unwrap(), o, id).map_err(invalid)?["lessons"]
                    .as_array()
                    .unwrap()
                    .clone(),
            )
        };
        let save = |items: &[Value], running, error| {
            self.db
                .lock()
                .unwrap()
                .put(
                    o,
                    Kind::Meta,
                    &format!("batch_fetch:{id}"),
                    &snapshot(id, items, running, &error, json!(chrono::Utc::now())),
                )
                .map_err(invalid)
        };
        let mut items = load()?;
        save(&items, true, Value::Null)?;
        if items.is_empty()
            || !s.credentials()["recording"].is_string()
            || matches!(b.scope.as_deref(), Some("daily" | "backfill"))
        {
            if let Err(e) = self.sync(a, s, Work::Course(id.into())) {
                save(&items, false, json!(reason(&e)))?;
                return Err(e);
            }
            items = load()?;
        }
        let mut targets = vec![];
        let mut cached = vec![];
        for (i, item) in items.iter_mut().enumerate() {
            if item["status"] == "fetching" {
                item["status"] = "pending".into()
            }
            if matches!(b.scope.as_deref(), Some("daily" | "backfill"))
                && (item["has_transcript"] == true
                    || item["has_slides"] == true
                    || item["has_summary"] == true
                    || item["has_chapters"] == true)
            {
                continue;
            }
            if b.matches(item)
                && !b.retry_failed_only
                && item["has_slides"] == true
                && matches!(field(item, "status"), "ready" | "partial")
            {
                cached.push(field(item, "lesson_id").to_owned());
            }
            if !b.matches(item)
                || item["status"] == "no_recording"
                || (item["status"] != "failed"
                    && (b.retry_failed_only
                        || item["has_transcript"] == true
                        || item["has_slides"] == true))
            {
                continue;
            }
            item["status"] = "pending".into();
            item["message"] = "".into();
            targets.push(i);
        }
        save(&items, true, Value::Null)?;
        if !targets.is_empty() {
            self.checkpoint(a, s)?;
            let creds = s.credentials();
            let portal_token = field(&creds, "token").to_owned();
            let role = field(&creds, "role").to_owned();
            let recording = creds["recording"].as_str().map(str::to_owned);
            let shared_items = Mutex::new(items);
            let shared_cached = Mutex::new(cached);
            let fatal_error: Mutex<Option<Error>> = Mutex::new(None);
            let aborted = std::sync::atomic::AtomicBool::new(false);
            let cursor = std::sync::atomic::AtomicUsize::new(0);
            let worker_count = targets.len().min(4);
            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    scope.spawn(|| {
                        let Ok(transport) = (self.factory)() else {
                            return;
                        };
                        let Ok(mut worker_session) = Session::new(
                            Client(transport),
                            portal_token.clone(),
                            String::new(),
                            role.clone(),
                        ) else {
                            return;
                        };
                        if let Some(rec) = &recording {
                            if worker_session.set_recording_token(rec.clone()).is_err() {
                                return;
                            }
                        }
                        loop {
                            if aborted.load(std::sync::atomic::Ordering::Acquire) {
                                break;
                            }
                            let pos = cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(&i) = targets.get(pos) else {
                                break;
                            };
                            let lid = {
                                let mut guard = shared_items.lock().unwrap();
                                let lid = field(&guard[i], "lesson_id").to_owned();
                                guard[i]["status"] = "fetching".into();
                                guard[i]["message"] = "".into();
                                let _ = save(&guard, true, Value::Null);
                                lid
                            };
                            if !self.state.lock().unwrap().current(a) {
                                aborted.store(true, std::sync::atomic::Ordering::Release);
                                let mut guard = shared_items.lock().unwrap();
                                guard[i]["status"] = "pending".into();
                                let mut err_slot = fatal_error.lock().unwrap();
                                if err_slot.is_none() {
                                    *err_slot = Some(Error::LoginRequired);
                                }
                                break;
                            }
                            let result =
                                self.sync(a, &mut worker_session, Work::Materials(lid.clone()));
                            match result {
                                Ok(()) => {
                                    let loaded = {
                                        let db = self.db.lock().unwrap();
                                        match (
                                            db.get(o, Kind::Lesson, &lid),
                                            db.get(o, Kind::Material, &lid),
                                        ) {
                                            (Ok(Some(lesson)), Ok(Some(material))) => {
                                                Some((lesson, material))
                                            }
                                            _ => None,
                                        }
                                    };
                                    let mut guard = shared_items.lock().unwrap();
                                    if let Some((lesson, material)) = loaded {
                                        guard[i] = inventory(&lesson, &material);
                                        if guard[i]["status"] == "pending" {
                                            guard[i]["status"] = "partial".into();
                                            guard[i]["message"] = "暂无课堂材料".into();
                                        }
                                        if guard[i]["has_slides"] == true {
                                            shared_cached.lock().unwrap().push(lid);
                                        }
                                    }
                                    let _ = save(&guard, true, Value::Null);
                                }
                                Err(e @ (Error::LoginRequired | Error::RecordingAuth)) => {
                                    aborted.store(true, std::sync::atomic::Ordering::Release);
                                    let mut guard = shared_items.lock().unwrap();
                                    guard[i]["status"] = "pending".into();
                                    let mut err_slot = fatal_error.lock().unwrap();
                                    if err_slot.is_none() {
                                        *err_slot = Some(e);
                                    }
                                    break;
                                }
                                Err(e) => {
                                    let mut guard = shared_items.lock().unwrap();
                                    guard[i]["status"] = if matches!(e, Error::MissingMaterials) {
                                        "partial"
                                    } else {
                                        "failed"
                                    }
                                    .into();
                                    guard[i]["message"] = message(e).into();
                                    let _ = save(&guard, true, Value::Null);
                                }
                            }
                        }
                    });
                }
            });
            items = shared_items.into_inner().unwrap();
            cached = shared_cached.into_inner().unwrap();
            if let Some(e) = fatal_error.into_inner().unwrap() {
                for item in &mut items {
                    if item["status"] == "fetching" {
                        item["status"] = "pending".into();
                    }
                }
                save(&items, false, json!(reason(&e)))?;
                return Err(e);
            }
        }
        // Mark material fetch complete immediately so Light/ExamReview packs are ready;
        // cache PPT images concurrently in the background without blocking batch completion.
        save(&items, false, Value::Null)?;
        if !cached.is_empty() {
            let db = self.db.clone();
            let owner = o.to_owned();
            let state_ref = self.state.lock().unwrap().current(a);
            if state_ref {
                thread::spawn(move || {
                    for lid in cached {
                        let material = db.lock().unwrap().get(&owner, Kind::Material, &lid);
                        if let Ok(Some(m)) = material {
                            crate::bridge::pack_service::cache_slides(&root, &owner, &m);
                        }
                    }
                });
            }
        }
        Ok(())
    }
}
