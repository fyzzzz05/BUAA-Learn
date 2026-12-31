#[path = "sync_service.rs"]
mod sync_service;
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
use sync_service::recover_interrupted_state;
pub(crate) use sync_service::{batch_state, Batch, SyncService, Work};
#[path = "material_service.rs"]
mod material_service;
use material_service::MaterialService;
pub(crate) use material_service::{FetchReason, MaterialEvent};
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
#[derive(Debug)]
pub(crate) enum SyncError {
    Network(Error),
    LocalStorage(&'static str),
}
impl From<Error> for SyncError {
    fn from(e: Error) -> Self {
        Self::Network(e)
    }
}
const EXPIRED: &str = "学校登录已过期，请重新登录";
const RECORDING: &str = "录播授权已过期，请重新登录";
const STORAGE: &str = "无法访问系统凭据存储，请重试";
fn net_message(e: Error) -> String {
    reason(&SyncError::Network(e))
}
fn message(e: SyncError) -> String {
    reason(&e)
}
fn reason(e: &SyncError) -> String {
    match e {
        SyncError::Network(Error::LoginRequired) => EXPIRED.to_owned(),
        SyncError::Network(Error::RecordingAuth) => RECORDING.to_owned(),
        SyncError::Network(Error::Transport) => {
            "无法连接学校网络，请确认已接入校园网或北航 VPN 后重试".to_owned()
        }
        SyncError::Network(Error::InvalidResponse) => "学校接口返回异常".to_owned(),
        SyncError::Network(Error::MissingMaterials) => "本节暂无课堂材料".to_owned(),
        SyncError::Network(Error::NoRecordingEntry) => "这门课程未开通课堂录播".to_owned(),
        SyncError::Network(
            err @ (Error::NonJsonResponse { .. }
            | Error::ApiBusinessError { .. }
            | Error::ParseError { .. }),
        ) => err.to_string(),
        SyncError::LocalStorage(stage) => {
            format!("本地存储失败（{stage}），请检查磁盘空间后重试")
        }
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
    message: String,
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
        }
        .to_owned();
    }
    fn fail(&mut self, msg: impl Into<String>) {
        self.phase = AuthState::Error;
        self.message = msg.into();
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
pub struct AuthManager {
    state: Mutex<State>,
    pub db: Db,
    pub(crate) vault: crate::password::Vault,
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
            message: "登录北航统一身份认证，获取本学期课程".to_owned(),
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
                        Err(e) => state.fail(net_message(e)),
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
            s.message = "请在登录窗口完成北航统一身份认证".to_owned();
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
    fn abort(&self, n: &str, msg: impl Into<String>) -> bool {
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
            s.message = "登录窗口已关闭，请重试".to_owned();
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
            s.message = "已断开学校连接，请重新登录".to_owned();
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
                let _ = sync_service::initial_sync(self);
            }
            Err(msg) => {
                if self.abort(n, msg) {
                    self.host.close_login()
                }
            }
        }
    }
    fn verify(&self, n: &str, p: PortalLoginPayload) -> Result<(), String> {
        let p = p.validate().map_err(str::to_owned)?;
        let owner = derive_owner_id(&p.user_id);
        let mut session = Session::new(
            Client((self.factory)().map_err(net_message)?),
            p.token,
            p.refresh_token,
            p.role,
        )
        .map_err(net_message)?;
        let terms = session.semesters().map_err(net_message)?;
        {
            let mut s = self.state.lock().unwrap();
            if s.pending.as_deref() != Some(n) {
                return Err(EXPIRED.to_owned());
            }
            s.message = "学校登录成功，正在连接课堂录播系统".to_owned();
        }
        // Android shares the cookie jar across windows. Only accept a bearer
        // issued during this login, even when a previous user never logged out.
        let previous = if cfg!(target_os = "android") {
            self.host
                .read_recording_cookies()
                .map_err(|_| "无法读取录播授权".to_owned())?
                .iter()
                .filter_map(|(k, d, v)| extract_recording_bearer(k, d, v))
                .collect()
        } else {
            Vec::new()
        };
        if let Some(term) = terms.first() {
            let courses = session.courses(term).map_err(net_message)?;
            let mut tried = 0usize;
            for c in &courses {
                if !self.pending(n) {
                    return Err(EXPIRED.to_owned());
                }
                let sig = match session.recording_signature(&c.id, &c.task_id) {
                    Ok(v) => v,
                    Err(Error::LoginRequired) => return Err(EXPIRED.to_owned()),
                    Err(_) => continue,
                };
                let Ok(entry) = build_recording_entry_url(&sig) else {
                    continue;
                };
                tried += 1;
                if !self.pending(n) || self.host.navigate_recording(entry).is_err() {
                    if tried >= 8 {
                        break;
                    }
                    continue;
                }
                if let Some(r) = self.poll_cookie(n, &previous) {
                    eprintln!("[buaa-login] captured recording authorization cookie");
                    session.set_recording_token(r).map_err(net_message)?;
                    break;
                }
                if tried >= 8 {
                    break;
                }
            }
        }
        let mut s = self.state.lock().unwrap();
        if s.pending.as_deref() != Some(n) {
            return Err(EXPIRED.to_owned());
        }
        self.commit_login(&mut s, owner, p.name, session, None)
            .map_err(str::to_owned)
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
    ) -> Result<(), String> {
        let p = payload.validate().map_err(str::to_owned)?;
        let owner = derive_owner_id(&p.user_id);
        let mut session = Session::new(
            Client(self.transport_client().map_err(net_message)?),
            p.token,
            p.refresh_token,
            p.role,
        )
        .map_err(net_message)?;
        if let Some(term) = session.semesters().map_err(net_message)?.first() {
            let courses = session.courses(term).map_err(net_message)?;
            let mut tried = 0usize;
            for c in &courses {
                let Ok(sig) = session.recording_signature(&c.id, &c.task_id) else {
                    continue;
                };
                let Ok(entry) = build_recording_entry_url(&sig) else {
                    continue;
                };
                tried += 1;
                if let Some(grant) = endpoints.recording_grant(jar, entry) {
                    session
                        .set_recording_token(grant.token)
                        .map_err(net_message)?;
                    break;
                }
                if tried >= 10 {
                    break;
                }
            }
        }
        let close = {
            let mut s = self.state.lock().unwrap();
            let pending = s.pending.is_some();
            self.commit_login(&mut s, owner, p.name, session, Some(options))
                .map_err(str::to_owned)?;
            if !s.recording {
                s.pending_recording = Some(PendingRecording::new(endpoints, jar));
            }
            pending
        };
        if close {
            self.host.close_login();
        }
        sync_service::initial_sync(self).map_err(str::to_owned)?;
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
    fn authorize_work(&self, work: &Work) -> Result<Arc<Active>, &'static str> {
        let s = self.state.lock().unwrap();
        let a = s.active.clone().ok_or(if s.message == EXPIRED {
            EXPIRED
        } else {
            "请先登录北航统一身份认证"
        })?;
        if matches!(work, Work::Batch(_,_,_,owner) if owner!=&a.owner) {
            return Err("账户已切换，请重试");
        }
        let authorized = match work {
            Work::Sync | Work::Timetable | Work::Course(_) => true,
            Work::Batch(..) | Work::Materials(..) => s.can_fetch_course(),
        };
        if !authorized {
            return Err(if s.message == RECORDING {
                RECORDING
            } else {
                "录播授权未完成，请重新登录"
            });
        }
        Ok(a)
    }
    fn is_current(&self, active: &Arc<Active>) -> bool {
        self.state.lock().unwrap().current(active)
    }

    fn recording_id(
        &self,
        a: &Arc<Active>,
        s: &mut Session,
        id: &str,
        task_id: &str,
    ) -> Result<String, SyncError> {
        let sig = s.recording_signature(id, task_id)?;
        self.checkpoint(a, s)?;
        let entry = build_recording_entry_url(&sig).map_err(|_| Error::ParseError {
            endpoint: "getHxyTimestampAndSignature2",
            stage: "录播入口链接构造失败",
        })?;
        // The first courses seen at sign-in may have no recording entry.
        // Retry with the selected course without holding the state lock over I/O.
        let resolved = if !s.credentials()["recording"].is_string() {
            let mut pending = {
                let mut state = self.state.lock().unwrap();
                if !state.current(a) {
                    return Err(Error::LoginRequired.into());
                }
                state.pending_recording.take().ok_or(Error::RecordingAuth)?
            };
            let grant = pending.authorize(entry.clone());
            let mut state = self.state.lock().unwrap();
            if !state.current(a) {
                return Err(Error::LoginRequired.into());
            }
            let Some(grant) = grant else {
                state.pending_recording = Some(pending);
                return Err(Error::RecordingAuth.into());
            };
            s.set_recording_token(grant.token)?;
            drop(state);
            self.checkpoint(a, s)?;
            grant
                .course_id
                .filter(|id| crate::transport::valid_course_id(id))
        } else {
            None
        };
        Ok(match resolved {
            Some(id) => id,
            None => (self.factory)()?.recording_id(entry)?,
        })
    }

    fn with_session(
        &self,
        a: &Arc<Active>,
        session: &mut Session,
        execute: impl FnOnce(&mut Session) -> Result<(), SyncError>,
    ) -> Result<(), String> {
        if !self.state.lock().unwrap().current(a) {
            return Err(EXPIRED.to_owned());
        }
        let result = execute(session);
        let mut s = self.state.lock().unwrap();
        if !s.current(a) {
            return Err(EXPIRED.to_owned());
        }
        let preserve_auth = matches!(
            result,
            Err(SyncError::Network(
                Error::MissingMaterials
                    | Error::NoRecordingEntry
                    | Error::ApiBusinessError { .. }
                    | Error::ParseError { .. }
                    | Error::NonJsonResponse { .. }
            ) | SyncError::LocalStorage(_))
        );
        let err_msg = match result {
            Ok(()) => None,
            Err(e) if preserve_auth => Some(message(e)),
            Err(e) => {
                match &e {
                    SyncError::Network(Error::LoginRequired) => {
                        s.active = None;
                        s.pending_recording = None;
                        s.saved = None;
                        s.recording = false;
                        if self.secrets.clear(&a.owner).is_err() {
                            s.fail(STORAGE);
                            return Err(STORAGE.to_owned());
                        }
                    }
                    SyncError::Network(Error::RecordingAuth) => {
                        s.recording = false;
                        session.clear_recording_token();
                    }
                    _ => {}
                }
                let msg = message(e);
                s.fail(msg.clone());
                Some(msg)
            }
        };
        if s.active.is_some() {
            s.recording = session.credentials()["recording"].is_string();
            self.persist_rotation(&mut s, a, session)
                .map_err(str::to_owned)?;
            if preserve_auth && (s.recording || s.message != RECORDING) {
                s.connected();
            }
        }
        if let Some(msg) = err_msg {
            return Err(msg);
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
    fn checkpoint(&self, a: &Arc<Active>, session: &Session) -> Result<(), SyncError> {
        let mut state = self.state.lock().unwrap();
        if !state.current(a) {
            return Err(Error::LoginRequired.into());
        }
        self.persist_rotation(&mut state, a, session)
            .map_err(|_| SyncError::LocalStorage("保存登录凭据"))
    }
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

impl AuthManager {
    pub fn can_fetch_course(&self, owner: &str) -> bool {
        let state = self.state.lock().unwrap();
        state.active.as_ref().is_some_and(|a| a.owner == owner) && state.can_fetch_course()
    }
}
