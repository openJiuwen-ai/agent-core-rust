//! Short-lived, one-time private-chat authorization. No model or outgoing message.
use super::*;
pub struct WechatPairing {
    pub(crate) code: String,
    pub(crate) owner: String,
    pub(crate) expires: tokio::time::Instant,
}
impl WechatPairing {
    pub fn new(owner: impl Into<String>) -> Result<Self> {
        let owner = owner.into();
        if owner.trim().is_empty() || owner.len() > 512 {
            return Err(Error::Invalid("invalid owner".into()));
        }
        Ok(Self {
            owner,
            code: format!(
                "JIUWEN-{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            ),
            expires: tokio::time::Instant::now() + Duration::from_secs(300),
        })
    }
    pub fn code(&self) -> &str {
        &self.code
    }
    pub(crate) fn matches(&self, text: &str) -> bool {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"jiuwen-wechat-pairing");
        let expected = ring::hmac::sign(&key, self.code.as_bytes());
        ring::hmac::verify(&key, text.as_bytes(), expected.as_ref()).is_ok()
    }
}
impl WechatAdapter {
    pub async fn pair(&self, pairing: &WechatPairing, stop: Cancellation) -> Result<()> {
        let _guard = self.receive_guard()?;
        self.account()?;
        tokio::select! {biased;
            _=tokio::time::sleep_until(pairing.expires)=>Err(Error::Service("WeChat authorization code expired".into())),
            result=self.receive(None,Some(pairing),stop.clone(),None)=>{
                result?;
                if stop.is_cancelled() { Err(Error::Service("WeChat authorization cancelled".into())) } else { Ok(()) }
            },
        }
    }
}
