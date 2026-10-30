//! Bounded iLink HTTP transport. Never log credentials or response bodies.
use super::{state::Account, WechatConfig};
use crate::{Error, Result};
use base64::Engine;
use serde_json::{json, Value};
use std::time::Duration;
#[derive(Debug)]
pub(super) enum ApiError {
    LoginRequired,
    Busy,
    Rejected,
    Transport {
        uncertain: bool,
        phase: &'static str,
    },
}
impl ApiError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::LoginRequired => "WeChat login expired; scan again",
            Self::Busy => "WeChat rate/context limit; wait for a new user message",
            Self::Rejected => "WeChat request rejected",
            Self::Transport { .. } => "WeChat network/response unavailable",
        }
    }
}
pub(super) struct Client {
    http: reqwest::Client,
}
pub(super) fn validate_base(base: &str) -> Result<reqwest::Url> {
    let u =
        reqwest::Url::parse(base).map_err(|_| Error::Invalid("invalid WeChat API URL".into()))?;
    let local = matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(u.scheme() == "https" || (local && u.scheme() == "http"))
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || u.path() != "/"
    {
        return Err(Error::Invalid(
            "WeChat requires HTTPS origin (HTTP loopback for tests only)".into(),
        ));
    }
    Ok(u)
}
pub(super) fn validate_discovery(configured: &str, discovered: &str) -> Result<()> {
    let a = validate_base(configured)?;
    let b = validate_base(discovered)?;
    let official = b.scheme() == "https"
        && b.host_str()
            .is_some_and(|h| h == "ilinkai.weixin.qq.com" || h.ends_with(".weixin.qq.com"));
    if a.origin() != b.origin() && !official {
        return Err(Error::Denied(
            "WeChat login returned untrusted API origin".into(),
        ));
    }
    Ok(())
}
impl Client {
    pub fn new() -> Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .build()
                .map_err(|_| Error::Service("cannot build WeChat HTTP client".into()))?,
        })
    }
    async fn request(
        &self,
        request: reqwest::RequestBuilder,
        sending: bool,
    ) -> std::result::Result<Value, ApiError> {
        let fail = |phase| ApiError::Transport {
            uncertain: sending,
            phase,
        };
        let mut response = request.send().await.map_err(|e| ApiError::Transport {
            uncertain: sending && !e.is_connect(),
            phase: if e.is_timeout() {
                "request timeout"
            } else {
                "request connection"
            },
        })?;
        match response.status().as_u16() {
            401 | 403 => return Err(ApiError::LoginRequired),
            429 => return Err(ApiError::Busy),
            500..=599 => return Err(fail("server status")),
            200 => {}
            _ => return Err(ApiError::Rejected),
        }
        if response.content_length().is_some_and(|n| n > 1024 * 1024) {
            return Err(fail("response size"));
        }
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| fail("response read"))? {
            if data.len() + chunk.len() > 1024 * 1024 {
                return Err(fail("response size"));
            }
            data.extend_from_slice(&chunk);
        }
        let v: Value = serde_json::from_slice(&data).map_err(|_| fail("response JSON"))?;
        if !v.is_object() {
            return Err(fail("response object"));
        }
        for name in ["ret", "errcode"] {
            if let Some(value) = v.get(name) {
                match value.as_i64() {
                    Some(0) => {}
                    Some(-14) => return Err(ApiError::LoginRequired),
                    Some(-2) => return Err(ApiError::Busy),
                    Some(_) => return Err(ApiError::Rejected),
                    None => return Err(fail("response status type")),
                }
            }
        }
        // iLink can omit zero-valued status fields (including both fields).
        // An object with no explicit error is a successful envelope, as for poll.
        Ok(v)
    }
    fn authorized(&self, account: &Account, endpoint: &str) -> reqwest::RequestBuilder {
        let bytes = uuid::Uuid::new_v4();
        let uin = u32::from_le_bytes(bytes.as_bytes()[..4].try_into().expect("four bytes"));
        self.http
            .post(format!(
                "{}/ilink/bot/{endpoint}",
                account.base_url.trim_end_matches('/')
            ))
            .bearer_auth(&account.token)
            .header("AuthorizationType", "ilink_bot_token")
            .header(
                "X-WECHAT-UIN",
                base64::engine::general_purpose::STANDARD.encode(uin.to_string()),
            )
    }
    pub async fn qr(&self, base: &str) -> std::result::Result<Value, ApiError> {
        self.request(
            self.http
                .get(format!(
                    "{}/ilink/bot/get_bot_qrcode",
                    base.trim_end_matches('/')
                ))
                .query(&[("bot_type", "3")])
                .timeout(Duration::from_secs(15)),
            false,
        )
        .await
    }
    pub async fn qr_status(&self, base: &str, qr: &str) -> std::result::Result<Value, ApiError> {
        self.request(
            self.http
                .get(format!(
                    "{}/ilink/bot/get_qrcode_status",
                    base.trim_end_matches('/')
                ))
                .query(&[("qrcode", qr)])
                .header("iLink-App-ClientVersion", "1")
                .timeout(Duration::from_secs(40)),
            false,
        )
        .await
    }
    pub async fn poll(
        &self,
        account: &Account,
        cursor: &str,
        cfg: &WechatConfig,
    ) -> std::result::Result<Value, ApiError> {
        self.request(
            self.authorized(account, "getupdates")
                .json(&json!({"get_updates_buf":cursor,"base_info":{"channel_version":"2.0.0"}}))
                .timeout(Duration::from_secs(cfg.poll_timeout_secs)),
            false,
        )
        .await
    }
    pub async fn send(
        &self,
        account: &Account,
        user: &str,
        token: &str,
        client_id: &str,
        text: &str,
    ) -> std::result::Result<(), ApiError> {
        self.request(self.authorized(account,"sendmessage").timeout(Duration::from_secs(15)).json(&json!({"msg":{"to_user_id":user,"context_token":token,"client_id":client_id,"message_type":2,"message_state":2,"item_list":[{"type":1,"text_item":{"text":text}}]},"base_info":{"channel_version":"2.0.0"}})), true).await.map(|_| ())
    }
}
