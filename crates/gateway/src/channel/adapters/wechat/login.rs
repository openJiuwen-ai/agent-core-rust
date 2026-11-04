//! Explicit QR login; presentation belongs to the Host, never to the Adapter.
use super::*;
#[derive(Clone)]
pub struct WechatLoginQr {
    pub(crate) code: String,
    pub display: String,
    pub(crate) created: tokio::time::Instant,
}
impl WechatLoginQr {
    /// Render the login payload as a standalone SVG for an embedded Host UI.
    ///
    /// # Errors
    /// Returns invalid input when the platform payload exceeds QR capacity.
    pub fn render_svg(&self) -> Result<String> {
        Ok(qrcode::QrCode::new(self.display.as_bytes())
            .map_err(|_| Error::Invalid("WeChat QR payload is not encodable".into()))?
            .render::<qrcode::render::svg::Color>()
            .min_dimensions(320, 320)
            .build())
    }
}
#[derive(Clone, Debug)]
pub struct WechatAccountInfo {
    pub bot_id: String,
    pub needs_login: bool,
}
impl WechatAdapter {
    pub fn account_info(&self) -> Result<Option<WechatAccountInfo>> {
        self.state.read(|s| {
            s.account.as_ref().map(|a| WechatAccountInfo {
                bot_id: a.bot_id.clone(),
                needs_login: s.login_required,
            })
        })
    }
    pub async fn request_login(&self, stop: &Cancellation) -> Result<WechatLoginQr> {
        let v = tokio::select! { biased; _=stop.cancelled()=>return Err(Error::Service("WeChat login cancelled".into())), r=self.client.qr(&self.config.api_base)=>r.map_err(|e|Error::Service(e.message().into()))? };
        let code = field(&v, "qrcode")
            .ok_or_else(|| Error::Invalid("WeChat QR response missing code".into()))?
            .to_owned();
        let display = field(&v, "qrcode_img_content").unwrap_or(&code).to_owned();
        Ok(WechatLoginQr {
            code,
            display,
            created: tokio::time::Instant::now(),
        })
    }
    /// Scan/confirm in the official client. Never rebind another account's old jobs.
    pub async fn finish_login(
        &self,
        qr: &WechatLoginQr,
        stop: &Cancellation,
    ) -> Result<WechatAccountInfo> {
        let _guard = self.receive_guard()?;
        let deadline = qr.created + Duration::from_secs(300);
        loop {
            let v = tokio::select! { biased;
                _=stop.cancelled()=>return Err(Error::Service("WeChat login cancelled".into())),
                _=tokio::time::sleep_until(deadline)=>return Err(Error::Service("WeChat QR expired; request a new code".into())),
                r=self.client.qr_status(&self.config.api_base,&qr.code)=>r.map_err(|e|Error::Service(e.message().into()))?,
            };
            match field(&v, "status") {
                Some("confirmed") => {
                    let token = field(&v, "bot_token")
                        .ok_or_else(|| Error::Invalid("WeChat login missing token".into()))?
                        .to_owned();
                    let bot_id = field(&v, "ilink_bot_id")
                        .filter(|s| s.len() <= 512)
                        .ok_or_else(|| Error::Invalid("WeChat login missing bot ID".into()))?
                        .to_owned();
                    let base_url = field(&v, "baseurl")
                        .unwrap_or(&self.config.api_base)
                        .to_owned();
                    client::validate_discovery(&self.config.api_base, &base_url)?;
                    let _send = tokio::select! { biased;
                        _=stop.cancelled()=>return Err(Error::Service("WeChat login cancelled".into())),
                        guard=self.send_lock.lock()=>guard,
                    };
                    self.state.update(|s| {
                        if s.account.as_ref().is_some_and(|a| a.bot_id != bot_id) {
                            return Err(Error::Denied(
                                "different WeChat account; use a new instance/state directory"
                                    .into(),
                            ));
                        }
                        s.account = Some(state::Account {
                            token,
                            bot_id: bot_id.clone(),
                            base_url,
                        });
                        s.login_required = false;
                        // Old context credentials belong to the previous login session.
                        s.contexts.clear();
                        s.cursor.clear();
                        Ok(())
                    })?;
                    self.status
                        .send_replace(WechatStatus::AwaitingAuthorization);
                    return Ok(WechatAccountInfo {
                        bot_id,
                        needs_login: false,
                    });
                }
                Some("expired") => {
                    return Err(Error::Service(
                        "WeChat QR expired; request a new code".into(),
                    ))
                }
                Some("wait" | "scaned" | "scanned") => {}
                _ => return Err(Error::Invalid("unrecognized WeChat QR status".into())),
            }
            tokio::select! {biased; _=stop.cancelled()=>return Err(Error::Service("WeChat login cancelled".into())), _=tokio::time::sleep(Duration::from_secs(2))=>{}}
        }
    }
}
