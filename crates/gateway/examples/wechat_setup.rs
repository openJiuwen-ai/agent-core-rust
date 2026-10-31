//! Interactive bootstrap only. A desktop Host can render the same QR in its own UI.
use openjiuwen_core::agents::runtime::Cancellation;
use openjiuwen_gateway::{
    channel::adapters::wechat::{WechatAdapter, WechatConfig, WechatPairing},
    model::SystemClock,
    Error, Result,
};
use std::{path::PathBuf, sync::Arc};
#[tokio::main]
async fn main() -> Result<()> {
    let dir = std::env::var_os("WECHAT_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .unwrap_or_default(),
            )
            .join(".jiuwen-core/wechat/default")
        });
    let dir = std::path::absolute(dir)?;
    let mut config = WechatConfig::new(&dir);
    config.instance_id = std::env::var("WECHAT_INSTANCE_ID").unwrap_or_else(|_| "wechat".into());
    let adapter = WechatAdapter::new(config, Arc::new(SystemClock))?;
    let stop = Cancellation::default();
    let setup = async {
        if adapter.account_info()?.is_none_or(|a| a.needs_login) {
            let qr = adapter.request_login(&stop).await?;
            let svg=qrcode::QrCode::new(qr.display.as_bytes()).map_err(|_|Error::Invalid("QR display is not encodable; use a Host supporting the returned QR representation".into()))?.render::<qrcode::render::svg::Color>().min_dimensions(320,320).build();
            let path = dir.join("login-qr.svg");
            std::fs::write(&path, svg)?;
            println!(
                "Open {} locally and scan/confirm in WeChat (expires in 5 minutes).",
                path.display()
            );
            let result = adapter.finish_login(&qr, &stop).await;
            let _ = std::fs::remove_file(&path);
            result?;
            println!("WeChat login saved. No model was executed.");
        }
        if adapter.bindings()?.is_empty() {
            let pairing = WechatPairing::new(
                std::env::var("JIUWEN_OWNER").unwrap_or_else(|_| "local".into()),
            )?;
            println!(
                "Send this exact plain text in the bot private chat: {}",
                pairing.code()
            );
            println!("Pairing does not run the Agent or send a reply.");
            adapter.pair(&pairing, stop.clone()).await?;
        }
        println!("WeChat account authorized. Start wechat_host with the same state directory.");
        Ok(())
    };
    tokio::pin!(setup);
    tokio::select! { result=&mut setup=>result, _=tokio::signal::ctrl_c()=>{stop.cancel();setup.await} }
}
