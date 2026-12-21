use serde_json::Value;
use sha2::{Digest, Sha256};
use url::Url;
pub const SPOC_CAS_URL: &str = "https://spoc.buaa.edu.cn/spocnewht/cas";
pub fn is_school_host(u: &Url) -> bool {
    u.scheme() == "https"
        && u.host_str()
            .is_some_and(|h| h == "buaa.edu.cn" || h.ends_with(".buaa.edu.cn"))
}
pub fn upgrade_recording_url(u: &Url) -> Option<Url> {
    if u.scheme() != "http"
        || !matches!(
            u.host_str(),
            Some(
                "yjapi.msa.buaa.edu.cn"
                    | "classroom.msa.buaa.edu.cn"
                    | "portal.msa.buaa.edu.cn"
                    | "msa.buaa.edu.cn"
            )
        )
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let mut u = u.clone();
    u.set_scheme("https").ok()?;
    Some(u)
}
pub fn extract_recording_bearer(name: &str, domain: &str, value: &str) -> Option<String> {
    if name != "_token"
        || !matches!(
            domain.trim_start_matches('.').to_ascii_lowercase().as_str(),
            "buaa.edu.cn"
                | "msa.buaa.edu.cn"
                | "classroom.msa.buaa.edu.cn"
                | "yjapi.msa.buaa.edu.cn"
                | "portal.msa.buaa.edu.cn"
                | "www.msa.buaa.edu.cn"
                | "resource.msa.buaa.edu.cn"
        )
    {
        return None;
    }
    let decoded = percent_encoding::percent_decode_str(value)
        .decode_utf8()
        .ok()?;
    static PATTERN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"s:\d+:"_token";i:\d+;s:\d+:"(.+?)";"#).unwrap()
    });
    let token = PATTERN.captures(&decoded)?.get(1)?.as_str();
    (!token.trim().is_empty()).then(|| token.into())
}
#[derive(Debug)]
pub struct SsoError;
pub fn valid_entry(u: &Url) -> bool {
    is_school_host(u) && u.port().is_none() && u.username().is_empty() && u.password().is_none()
}
pub fn build_recording_entry_url(v: &Value) -> Result<Url, SsoError> {
    let mut u = Url::parse(v["ktsl_url"].as_str().ok_or(SsoError)?).map_err(|_| SsoError)?;
    if !valid_entry(&u) {
        return Err(SsoError);
    }
    for k in [
        "bind_id",
        "username",
        "realname",
        "tenant_code",
        "timestamp",
        "signature",
        "allow_live",
    ] {
        let val = match &v[k] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => u8::from(*b).to_string(),
            _ => continue,
        };
        u.query_pairs_mut().append_pair(k, &val);
    }
    Ok(u)
}
pub fn derive_owner_id(id: &str) -> String {
    format!("{:x}", Sha256::digest(id.as_bytes()))[..24].into()
}
#[derive(serde::Deserialize)]
pub struct PortalLoginPayload {
    pub token: String,
    pub refresh_token: String,
    pub role: String,
    pub user_id: String,
    pub name: String,
}
impl PortalLoginPayload {
    pub fn parse_eval_result(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "null" || trimmed == "undefined" {
            return None;
        }
        if let Ok(payload) = serde_json::from_str::<Self>(trimmed) {
            return Some(payload);
        }
        // Some WebViews JSON-encode a returned JSON string once more.
        let inner: String = serde_json::from_str(trimmed).ok()?;
        serde_json::from_str::<Self>(inner.trim()).ok()
    }
    pub fn validate(mut self) -> Result<Self, &'static str> {
        if self.role != "01" {
            return Err("请在教学空间切换为学生角色后重试");
        }
        if self.token.trim().is_empty() || self.user_id.trim().is_empty() {
            return Err("学校登录信息不完整，请重试");
        }
        if self.name.trim().is_empty() {
            self.name = "北航同学".into()
        }
        Ok(self)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn school_urls() {
        for s in [SPOC_CAS_URL, "https://buaa.edu.cn"] {
            assert!(is_school_host(&Url::parse(s).unwrap()))
        }
        for s in [
            "http://buaa.edu.cn",
            "https://evilbuaa.edu.cn",
            "https://buaa.edu.cn.evil.com",
            "https://buaa.edu.cn@evil.com",
        ] {
            assert!(!is_school_host(&Url::parse(s).unwrap()))
        }
        assert_eq!(
            upgrade_recording_url(&Url::parse("http://yjapi.msa.buaa.edu.cn:80/x?a=b").unwrap())
                .unwrap()
                .as_str(),
            "https://yjapi.msa.buaa.edu.cn/x?a=b"
        );
        assert_eq!(
            upgrade_recording_url(
                &Url::parse("http://classroom.msa.buaa.edu.cn/coursedetail").unwrap()
            )
            .unwrap()
            .as_str(),
            "https://classroom.msa.buaa.edu.cn/coursedetail"
        );
        assert_eq!(
            upgrade_recording_url(&Url::parse("http://portal.msa.buaa.edu.cn/login").unwrap())
                .unwrap()
                .as_str(),
            "https://portal.msa.buaa.edu.cn/login"
        );
        assert!(
            upgrade_recording_url(&Url::parse("http://yjapi.msa.buaa.edu.cn:81").unwrap())
                .is_none()
        );
        assert!(upgrade_recording_url(&Url::parse("http://evil.example/x").unwrap()).is_none());
    }
    #[test]
    fn cookie() {
        let s = "s%3A6%3A%22_token%22%3Bi%3A0%3Bs%3A3%3A%22a%2Bb%22%3B";
        assert_eq!(
            extract_recording_bearer("_token", ".MSA.BUAA.EDU.CN", s).as_deref(),
            Some("a+b")
        );
        assert!(extract_recording_bearer("_token", "other.buaa.edu.cn", s).is_none());
        assert!(extract_recording_bearer("token", "buaa.edu.cn", s).is_none());
    }
    #[test]
    fn entry() {
        let mut v = serde_json::json!({"ktsl_url":"https://msa.buaa.edu.cn/?x=y","signature":"a+b","timestamp":42,"extra":3});
        assert_eq!(
            build_recording_entry_url(&v).unwrap().query(),
            Some("x=y&timestamp=42&signature=a%2Bb")
        );
        v["ktsl_url"] = "https://evil.com".into();
        assert!(build_recording_entry_url(&v).is_err());
    }
    #[test]
    fn student() {
        assert_eq!(derive_owner_id("abc"), "ba7816bf8f01cfea414140de");
        let raw_obj =
            r#"{"token":"t","refresh_token":"r","role":"01","user_id":"abc","name":"同学"}"#;
        assert_eq!(
            PortalLoginPayload::parse_eval_result(raw_obj)
                .unwrap()
                .user_id,
            "abc"
        );
        let double_encoded = serde_json::to_string(raw_obj).unwrap();
        assert_eq!(
            PortalLoginPayload::parse_eval_result(&double_encoded)
                .unwrap()
                .user_id,
            "abc"
        );
        assert!(PortalLoginPayload::parse_eval_result("null").is_none());
        assert_eq!(
            PortalLoginPayload {
                token: "x".into(),
                refresh_token: String::new(),
                role: "02".into(),
                user_id: "abc".into(),
                name: String::new()
            }
            .validate()
            .err(),
            Some("请在教学空间切换为学生角色后重试")
        );
    }
}
