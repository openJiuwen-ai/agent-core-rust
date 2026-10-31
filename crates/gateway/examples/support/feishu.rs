//! Example Host configuration only; the adapter itself never reads environment variables.
use openjiuwen_gateway::{
    feishu::{FeishuConfig, FeishuPairingRecord, FeishuReceiveMode},
    Error, Result,
};
use std::path::PathBuf;

pub fn optional(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.trim().is_empty())
}
pub fn owner() -> String {
    optional("JIUWEN_OWNER").unwrap_or_else(|| "local".into())
}
pub fn binding_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("FEISHU_BINDING_FILE") {
        return Ok(std::path::absolute(PathBuf::from(path))?);
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok_or_else(|| Error::Invalid("set FEISHU_BINDING_FILE".into()))?;
    Ok(PathBuf::from(home)
        .join(".jiuwen-core")
        .join("feishu_pairing.json"))
}
pub fn config(require_binding: bool) -> Result<FeishuConfig> {
    let required = |name| optional(name).ok_or_else(|| Error::Invalid(format!("set {name}")));
    let mut cfg = FeishuConfig::new(required("FEISHU_APP_ID")?, required("FEISHU_APP_SECRET")?);
    if let Some(base) = optional("FEISHU_API_BASE") {
        cfg.api_base = base;
    }
    // Preserve existing instance IDs so persisted jobs keep their destination.
    cfg.instance_id = "bot-A".into();
    cfg.receive_mode = match optional("FEISHU_RECEIVE_MODE")
        .as_deref()
        .unwrap_or("websocket")
    {
        "websocket" => FeishuReceiveMode::WebSocket,
        "webhook" => FeishuReceiveMode::Webhook,
        _ => {
            return Err(Error::Invalid(
                "FEISHU_RECEIVE_MODE must be websocket or webhook".into(),
            ))
        }
    };
    if cfg.receive_mode == FeishuReceiveMode::Webhook {
        cfg.verification_token = required("FEISHU_VERIFICATION_TOKEN")?;
        cfg.encrypt_key = optional("FEISHU_ENCRYPT_KEY");
        cfg.listen = optional("FEISHU_LISTEN")
            .unwrap_or_else(|| "127.0.0.1:8088".into())
            .parse()
            .map_err(|_| Error::Invalid("invalid FEISHU_LISTEN".into()))?;
    }
    let path = binding_path()?;
    if path.exists() {
        let record = FeishuPairingRecord::load(&path, &cfg.app_id)?;
        cfg.tenant_id = record.tenant_key;
        cfg.owners.insert(record.open_id, owner());
    } else {
        // Legacy Host-supplied identity remains supported; new setups use Pair.
        cfg.tenant_id = optional("FEISHU_TENANT_ID").unwrap_or_default();
        if let Some(sender) = optional("FEISHU_USER_OPEN_ID") {
            cfg.owners.insert(sender, owner());
        }
    }
    if require_binding && (cfg.tenant_id.is_empty() || cfg.owners.is_empty()) {
        return Err(Error::Denied(
            "complete -Mode Pair first; normal Host never auto-authorizes a sender".into(),
        ));
    }
    Ok(cfg)
}
#[allow(dead_code)] // Used by the probe, not the Host or pairing example.
pub fn test_chat_id(app_id: &str) -> Result<String> {
    if let Some(id) = optional("FEISHU_TEST_CHAT_ID") {
        return Ok(id);
    }
    Ok(FeishuPairingRecord::load(binding_path()?, app_id)?.chat_id)
}
