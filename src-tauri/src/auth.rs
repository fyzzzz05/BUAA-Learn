use crate::{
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
    pending: Option<String>,
    claimed: bool,
    saved: Option<Value>,
}
impl State {
    fn connect(&mut self, s: Session) {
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
            "已连接教学空间；录播授权未完成，请重新登录重试"
        };
    }
    fn fail(&mut self, msg: &'static str) {
        self.phase = AuthState::Error;
        self.message = msg;
    }
    fn current(&self, a: &Arc<Active>) -> bool {
        self.active.as_ref().is_some_and(|x| Arc::ptr_eq(x, a))
    }
}
pub enum Work {
    Sync,
    Course(String),
    Materials(String),
}
pub struct AuthManager {
    state: Mutex<State>,
    pub db: Db,
    host: Arc<dyn LoginHost>,
    secrets: Arc<dyn SecretStore>,
    factory: Factory,
}
impl AuthManager {
    pub fn restore_from_store(
        store: Store,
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
            pending: None,
            claimed: false,
            saved: None,
        };
        if !state.owner.is_empty() {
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
    pub fn logout(&self) {
        {
            let mut s = self.state.lock().unwrap();
            s.pending = None;
            s.active = None;
            s.saved = None;
            s.recording = false;
            s.phase = AuthState::Offline;
            s.message = "已断开学校连接；本地课程记录仍可查看";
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
        self.save(&owner, &session)?;
        if self
            .db
            .lock()
            .unwrap()
            .set_setting("profile", &json!({"owner":owner,"name":p.name}))
            .is_err()
        {
            let _ = self.secrets.clear(&owner);
            return Err("无法保存账户信息");
        }
        s.pending = None;
        s.owner = owner;
        s.name = p.name;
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
            if !matches!(work, Work::Sync) && !s.recording {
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
            Work::Course(c) => ("course-sync", c.as_str()),
            Work::Materials(l) => ("materials", l.as_str()),
        };
        let now = chrono::Utc::now();
        let job = json!({"id":id,"created_at":now,"updated_at":now,"kind":kind,"target":target,"status":"queued","message":"等待同步"});
        self.db
            .lock()
            .unwrap()
            .put(&active.owner, Kind::Job, &id, &job)
            .map_err(|_| "无法保存同步任务")?;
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
            let result = this.run(&active, &mut session, work);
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
            self.persist_rotation(&mut s, a, session)?;
        }
        if failed {
            return Err(s.message);
        }
        if s.message != RECORDING {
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
        let records = match w {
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
                let rid = (self.factory)()?.recording_id(
                    build_recording_entry_url(&sig).map_err(|_| Error::InvalidResponse)?,
                )?;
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
                    if let Some(t) = chrono::DateTime::from_timestamp(l.start_at, 0) {
                        body["date"] = json!(t
                            .with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap())
                            .to_rfc3339())
                    }
                    records.push(json!({"kind":"lesson","id":l.id,"body":body}));
                }
                records
            }
            Work::Materials(id) => {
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
                return self
                    .db
                    .lock()
                    .unwrap()
                    .save_materials(o, course, &id, &m)
                    .map_err(invalid);
            }
        };
        self.db
            .lock()
            .unwrap()
            .merge_school_records(o, &records)
            .map_err(invalid)
    }
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
