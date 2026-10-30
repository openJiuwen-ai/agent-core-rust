//! Explicit one-time pairing over the same transport and parser as the Host.
#[path = "support/feishu.rs"]
mod feishu_support;
use openjiuwen_core::agents::runtime::Cancellation;
use openjiuwen_gateway::{
    feishu::{FeishuAdapter, FeishuPairing, FeishuReceiveMode},
    model::SystemClock,
    Error, Result,
};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::oneshot;

#[tokio::main]
async fn main() -> Result<()> {
    let mut config = feishu_support::config(false)?;
    if feishu_support::optional("JIUWEN_SETUP_DISCOVER_TENANT").as_deref() == Some("1") {
        config.tenant_id.clear();
    }
    let mode = config.receive_mode;
    let listen = config.listen;
    let code = feishu_support::optional("JIUWEN_SETUP_CODE").unwrap_or_else(|| {
        format!(
            "JIUWEN-{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        )
    });
    let path = match std::env::var_os("JIUWEN_SETUP_RESULT") {
        Some(path) => PathBuf::from(path),
        None => feishu_support::binding_path()?,
    };
    let pairing = Arc::new(FeishuPairing::new(code.clone(), path.clone())?);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let adapter = FeishuAdapter::new(config, Arc::new(SystemClock))?;
    let stop = Cancellation::default();
    let (tx, rx) = oneshot::channel();
    let run = adapter.run_pairing(pairing, stop.clone(), tx);
    tokio::pin!(run);
    tokio::select! {
        result = &mut run => return result,
        result = tokio::time::timeout(Duration::from_secs(15), rx) => {
            if !matches!(result, Ok(Ok(()))) {
                stop.cancel();
                let _ = run.await;
                return Err(Error::Service("pairing transport did not become ready".into()));
            }
        },
        _ = tokio::signal::ctrl_c() => { stop.cancel(); return run.await; },
    }
    match mode {
        FeishuReceiveMode::WebSocket => {
            println!("Setup WebSocket ready; no HTTP listener or public callback required.")
        }
        FeishuReceiveMode::Webhook => {
            println!("Setup listener ready on {listen}; configure /feishu/events.")
        }
    }
    println!("Send this exact ordinary text in the bot PRIVATE chat: {code}");
    println!("Result path: {}", path.display());
    println!("Pairing only: no Agent or bot reply. After pairing saved, Ctrl+C and start Host.");
    tokio::select! {
        result = &mut run => result,
        _ = tokio::signal::ctrl_c() => { stop.cancel(); run.await },
    }
}
