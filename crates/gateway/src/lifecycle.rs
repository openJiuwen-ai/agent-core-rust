use crate::{Error, Result};
use futures::FutureExt;
use openjiuwen_core::agents::runtime::Cancellation;
use std::time::Duration;
use tokio::{sync::mpsc, task::JoinHandle, time::Instant};

pub(crate) struct Tasks {
    pub handles: Vec<JoinHandle<()>>,
    pub errors: mpsc::UnboundedReceiver<String>,
    pub tx: mpsc::UnboundedSender<String>,
}
impl Tasks {
    pub fn new() -> Self {
        let (tx, errors) = mpsc::unbounded_channel();
        Self {
            handles: vec![],
            errors,
            tx,
        }
    }
    pub fn spawn(
        &mut self,
        name: &'static str,
        future: impl std::future::Future<Output = Result<()>> + Send + 'static,
    ) {
        let tx = self.tx.clone();
        self.handles.push(tokio::spawn(async move {
            // Observe adapter panics without detaching another task. Aborting
            // this handle drops the actual worker, then join waits for cleanup.
            let error = match std::panic::AssertUnwindSafe(future).catch_unwind().await {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e.to_string()),
                Err(_) => Some("worker panicked".into()),
            };
            if let Some(e) = error {
                let _ = tx.send(format!("{name}: {e}"));
            }
        }));
    }
    pub async fn wait_terminated(&mut self) -> Result<()> {
        Err(Error::Service(
            self.errors
                .recv()
                .await
                .unwrap_or_else(|| "services stopped".into()),
        ))
    }
    pub async fn join(&mut self, deadline: Instant) -> Result<()> {
        let mut failure = None;
        for task in &mut self.handles {
            if tokio::time::timeout_at(deadline, &mut *task).await.is_err() {
                task.abort();
                let _ = task.await;
                failure = Some("shutdown deadline exceeded; work remains recoverable".into());
            }
        }
        self.handles.clear();
        while let Ok(e) = self.errors.try_recv() {
            failure = Some(e);
        }
        if let Some(e) = failure {
            Err(Error::Service(e))
        } else {
            Ok(())
        }
    }
}
impl Drop for Tasks {
    fn drop(&mut self) {
        for h in &self.handles {
            h.abort();
        }
    }
}
pub(crate) async fn pause(cancel: &Cancellation, period: Duration) -> bool {
    tokio::select! {_=cancel.cancelled()=>false,_=tokio::time::sleep(period)=>true}
}
