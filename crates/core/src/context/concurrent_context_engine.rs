//! 共享上下文池。在调用方已独占池时直接创建，避免对同一把异步锁重复加锁。
use super::{context_engine::ContextEngine, ModelContext};
use crate::{
    common::exception::BaseError,
    store::checkpoint::{Checkpointer, SessionSnapshot},
};
use tokio::sync::Mutex;

/// 创建或复用上下文。调用者在持有池锁时传入独占引用。
pub(crate) fn create_context(
    engine: &mut ContextEngine,
    session_id: &str,
    context_id: Option<&str>,
) -> ModelContext {
    let id = context_id.filter(|s| !s.is_empty());
    let mut context = engine.create_context(id.unwrap_or(session_id));
    if let Some(id) = id {
        context.set_context_id(id);
    }
    context
}
/// 取得当前快照，缺失时返回空值。
pub(crate) async fn get_context(engine: &Mutex<ContextEngine>, key: &str) -> Option<ModelContext> {
    engine.lock().await.get_context(key).cloned()
}
/// 清理指定上下文，阻止在途检查点写回已删除的快照。
pub(crate) async fn clear_context(engine: &Mutex<ContextEngine>, key: &str) {
    engine.lock().await.clear_context(key);
}

/// 写检查点成功后再发布内存快照。调用方串行提交同一会话的修订。
/// 读写共享池时检查轮次所有权，持久化期间不阻塞其他会话。
/// 合并函数应可重复调用，以接收保存期间到达的后台进展。
///
/// # Errors
/// 检查点保存失败时返回底层错误，失败及取消均保留上次已确认的内存快照。
pub(crate) async fn save_contexts(
    engine: &Mutex<ContextEngine>,
    checkpointer: &dyn Checkpointer,
    key: &str,
    context: &mut ModelContext,
    current: impl Fn() -> bool,
    merge: impl Fn(&mut ModelContext, &ModelContext),
) -> Result<bool, BaseError> {
    {
        let pool = engine.lock().await;
        let Some(shared) = pool.get_context(key).filter(|_| current()) else {
            return Ok(false);
        };
        merge(context, shared);
    }
    let snapshot = SessionSnapshot::from_messages(context.get_messages());
    checkpointer.save(key, &snapshot).await?;
    let mut pool = engine.lock().await;
    let Some(shared) = pool.get_context(key).filter(|_| current()) else {
        return Ok(false);
    };
    merge(context, shared);
    pool.update_context(key, context.clone());
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{build_error, StatusCode};
    use crate::models::BaseMessage;

    enum Probe {
        Stalled,
        Failure,
        Success,
    }
    #[async_trait::async_trait]
    impl Checkpointer for Probe {
        async fn save(&self, _: &str, snapshot: &SessionSnapshot) -> Result<(), BaseError> {
            assert_eq!(snapshot.messages.len(), 1);
            match self {
                Self::Failure => Err(build_error(StatusCode::SessionError, "write failed")),
                Self::Stalled => std::future::pending().await,
                Self::Success => Ok(()),
            }
        }
        async fn recover(&self, _: &str) -> Result<Option<SessionSnapshot>, BaseError> {
            Ok(None)
        }
        async fn clear(&self, _: &str) -> Result<(), BaseError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn failed_and_cancelled_saves_do_not_publish_or_duplicate_messages() {
        let engine = Mutex::new(ContextEngine::new(Default::default()));
        let initial = engine.lock().await.create_context("s");
        let mut draft = initial.clone();
        let message: BaseMessage =
            serde_json::from_value(serde_json::json!({"role":"user","content":"one"})).unwrap();
        draft.set_messages(vec![message]);
        assert!(save_contexts(
            &engine,
            &Probe::Failure,
            "s",
            &mut draft,
            || true,
            |_, _| {}
        )
        .await
        .is_err());
        assert!(get_context(&engine, "s")
            .await
            .unwrap()
            .get_messages()
            .is_empty());
        {
            let delayed = save_contexts(
                &engine,
                &Probe::Stalled,
                "s",
                &mut draft,
                || true,
                |_, _| {},
            );
            tokio::pin!(delayed);
            assert!(futures::poll!(&mut delayed).is_pending());
            let mut pool = engine.try_lock().expect("检查点不能阻塞其他会话");
            pool.create_context("other");
            assert!(pool.get_context("s").unwrap().get_messages().is_empty());
        }
        assert!(save_contexts(
            &engine,
            &Probe::Success,
            "s",
            &mut draft,
            || true,
            |_, _| {}
        )
        .await
        .unwrap());
        assert_eq!(
            get_context(&engine, "s")
                .await
                .unwrap()
                .get_messages()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn superseded_waiter_does_not_replace_the_live_snapshot() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let engine = Mutex::new(ContextEngine::new(Default::default()));
        let cp = Probe::Success;
        let mut pool = engine.lock().await;
        let mut old = create_context(&mut pool, "shared", None);
        let mut live = old.clone();
        live.set_context_id("newer");
        pool.update_context("shared", live);
        let current = AtomicBool::new(true);
        let save = save_contexts(
            &engine,
            &cp,
            "shared",
            &mut old,
            || current.load(Ordering::SeqCst),
            |_, _| panic!("stale writer merged"),
        );
        tokio::pin!(save);
        assert!(futures::poll!(&mut save).is_pending());
        current.store(false, Ordering::SeqCst);
        drop(pool);
        assert!(!save.await.unwrap());
        assert_eq!(
            get_context(&engine, "shared").await.unwrap().context_id(),
            "newer"
        );
        clear_context(&engine, "shared").await;
        assert!(get_context(&engine, "shared").await.is_none());
    }
}
