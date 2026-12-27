//! 未知的分片先查询，明确失败的分片才允许补写。关闭后不再发起修复。
use super::{super::session_api::*, values::Config};
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

pub(super) async fn persist(
    port: Arc<dyn Context>,
    mut write: Write,
    config: &Config,
    sealed: CancellationToken,
) -> bool {
    let mut unknown = HashSet::<String>::new();
    let mut retries = 0;
    let mut first = true;
    let limit = Duration::from_millis(config.lifecycle.ack_ms);
    loop {
        let verifying = !unknown.is_empty();
        if !first && !verifying && sealed.is_cancelled() {
            return false;
        }
        first = false;
        let results = tokio::time::timeout(limit, async {
            if verifying {
                port.lookup(&write.commit_id).await
            } else {
                port.persist(&write).await
            }
        })
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
        let keys = if verifying {
            std::mem::take(&mut unknown)
        } else {
            write.parts.keys().cloned().collect()
        };
        for key in keys {
            let status = results
                .get(&key)
                .filter(|r| r.id == key && (r.version == 0 || r.version == write.revision))
                .map(|r| r.status.as_str());
            match status {
                Some("APPLIED" | "DUPLICATE") => {
                    write.parts.remove(&key);
                }
                Some("FAILED") => {}
                _ => {
                    unknown.insert(key);
                }
            }
        }
        if write.parts.is_empty() {
            return true;
        }
        if !verifying && !unknown.is_empty() {
            continue;
        }
        if retries >= config.lifecycle.retries || (unknown.is_empty() && sealed.is_cancelled()) {
            return false;
        }
        retries += 1;
        tokio::time::sleep(Duration::from_millis(config.generation.retry_ms)).await;
    }
}
