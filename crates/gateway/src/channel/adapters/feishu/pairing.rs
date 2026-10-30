//! One-time bootstrap, separate from normal authorized message execution.
use super::{equal, InboundText};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FeishuPairingRecord {
    pub app_id: String,
    pub tenant_key: String,
    pub open_id: String,
    pub chat_id: String,
    pub event_id: String,
    pub paired_at: i64,
}
impl FeishuPairingRecord {
    pub fn load(path: impl AsRef<Path>, expected_app: &str) -> Result<Self> {
        let bytes = std::fs::read(path)?;
        if bytes.len() > 16384 {
            return Err(Error::Invalid("pairing record too large".into()));
        }
        let record: Self = serde_json::from_slice(&bytes)?;
        if record.app_id != expected_app
            || [
                &record.tenant_key,
                &record.open_id,
                &record.chat_id,
                &record.event_id,
            ]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 512)
        {
            return Err(Error::Denied("pairing record identity mismatch".into()));
        }
        Ok(record)
    }
}

pub struct FeishuPairing {
    code: String,
    path: PathBuf,
    paired: Mutex<bool>,
}
impl FeishuPairing {
    pub fn new(code: String, path: PathBuf) -> Result<Self> {
        if code.len() < 24 || code.len() > 512 || !path.is_absolute() || path.exists() {
            return Err(Error::Invalid(
                "pairing requires a fresh absolute result path and a code of 24..512 bytes".into(),
            ));
        }
        Ok(Self {
            code,
            path,
            paired: Mutex::new(false),
        })
    }
    pub fn is_paired(&self) -> bool {
        self.paired.lock().map(|v| *v).unwrap_or(false)
    }
    pub(super) fn accept(&self, app_id: String, event: InboundText, now: i64) -> Result<()> {
        if event.chat_type != "p2p" || !equal(event.text.as_bytes(), self.code.as_bytes()) {
            return Ok(());
        }
        let mut paired = self
            .paired
            .lock()
            .map_err(|_| Error::Service("pairing state poisoned".into()))?;
        if *paired {
            return Ok(());
        }
        let record = FeishuPairingRecord {
            app_id,
            tenant_key: event.tenant,
            open_id: event.sender,
            chat_id: event.chat_id,
            event_id: event.event_id,
            paired_at: now,
        };
        // Create-new is deliberate: never replace an earlier authorization.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.path)?;
        file.write_all(&serde_json::to_vec_pretty(&record)?)?;
        file.sync_all()?;
        *paired = true;
        println!("Authenticated pairing saved; no message sent and no Agent executed.");
        Ok(())
    }
}
