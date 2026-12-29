use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::session::Session;
use openjiuwen_core::store::checkpoint::{CheckpointSession, Checkpointer, SessionSnapshot};
use serde_json::Value;

const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Hooks {
    preparations: AtomicUsize,
    commits: AtomicUsize,
    pause_first: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>)>,
    fail_first: bool,
}

#[async_trait::async_trait]
impl Checkpointer for Hooks {
    async fn save(&self, _: &str, _: &SessionSnapshot) -> Result<(), BaseError> {
        Ok(())
    }

    async fn recover(&self, _: &str) -> Result<Option<SessionSnapshot>, BaseError> {
        Ok(None)
    }

    async fn clear(&self, _: &str) -> Result<(), BaseError> {
        Ok(())
    }

    fn pre_agent_execute(
        &self,
        _: &dyn CheckpointSession,
        _: Option<&Value>,
    ) -> Result<(), BaseError> {
        if self.preparations.fetch_add(1, Ordering::SeqCst) == 0 {
            if let Some((entered, resume)) = &self.pause_first {
                entered.send(()).unwrap();
                resume.lock().unwrap().recv_timeout(TIMEOUT).unwrap();
            }
            if self.fail_first {
                return Err(build_error(StatusCode::SessionError, "recovery failed"));
            }
        }
        Ok(())
    }

    fn post_agent_execute(&self, _: &dyn CheckpointSession) -> Result<(), BaseError> {
        if self.commits.fetch_add(1, Ordering::SeqCst) == 0 && self.fail_first {
            return Err(build_error(StatusCode::SessionError, "commit failed"));
        }
        Ok(())
    }
}

#[tokio::test]
async fn concurrent_pre_run_waits_for_a_single_recovery() {
    let (entered, started) = mpsc::channel();
    let (resume, paused) = mpsc::channel();
    let hooks = Arc::new(Hooks {
        pause_first: Some((entered, Mutex::new(paused))),
        ..Default::default()
    });
    let mut session = Session::new(None);
    session.set_checkpointer(Some(hooks.clone()));
    // 恢复钩子是同步调用，在独立线程中暂停第一次恢复，以确定第二次调用与它重叠。
    let session = Arc::new(session);
    let other = session.clone();
    let first = std::thread::spawn(move || futures::executor::block_on(other.pre_run(None)));
    started.recv_timeout(TIMEOUT).unwrap();
    let mut second = std::pin::pin!(session.pre_run(None));
    let waiting = futures::poll!(&mut second).is_pending();
    // 先完成一次独立提交，准备结束后也应保留提交成功的状态。
    let commit = tokio::time::timeout(TIMEOUT, session.post_run()).await;
    resume.send(()).unwrap();
    first.join().unwrap().unwrap();
    commit.unwrap().unwrap();
    assert!(waiting);
    tokio::time::timeout(TIMEOUT, second)
        .await
        .unwrap()
        .unwrap();
    session.post_run().await.unwrap();
    assert_eq!(hooks.preparations.load(Ordering::SeqCst), 1);
    assert_eq!(hooks.commits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn concurrent_post_run_closes_and_commits_once() {
    let hooks = Arc::new(Hooks::default());
    let mut session = Session::new(None);
    session.set_checkpointer(Some(hooks.clone()));
    let mut receiver = session.take_stream_rx().unwrap();
    // 暂时占满发送配额，使首个 post_run 尚未提交时就能发起第二次调用。
    let sender = session.stream_sender();
    let permits = sender.reserve_many(sender.max_capacity()).await.unwrap();
    let mut first = std::pin::pin!(session.post_run());
    let mut second = std::pin::pin!(session.post_run());
    assert!(futures::poll!(&mut first).is_pending());
    assert!(futures::poll!(&mut second).is_pending());
    // 准备与提交独立，不应被等待中的结束帧互相阻塞。
    tokio::time::timeout(TIMEOUT, session.pre_run(None))
        .await
        .unwrap()
        .unwrap();
    drop(permits);
    tokio::time::timeout(TIMEOUT, futures::future::try_join(first, second))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(hooks.commits.load(Ordering::SeqCst), 1);
    assert_eq!(receiver.try_recv().unwrap().type_, "end_frame");
    assert!(receiver.try_recv().is_err());
}

#[tokio::test]
async fn failed_hooks_can_retry_and_successful_hooks_stay_done() {
    let hooks = Arc::new(Hooks {
        fail_first: true,
        ..Default::default()
    });
    let mut session = Session::new(None);
    session.set_checkpointer(Some(hooks.clone()));
    assert!(session.pre_run(None).await.is_err());
    session.pre_run(None).await.unwrap();
    assert!(session.post_run().await.is_err());
    session.post_run().await.unwrap();
    session.pre_run(None).await.unwrap();
    session.post_run().await.unwrap();
    assert_eq!(hooks.preparations.load(Ordering::SeqCst), 2);
    assert_eq!(hooks.commits.load(Ordering::SeqCst), 2);
}
