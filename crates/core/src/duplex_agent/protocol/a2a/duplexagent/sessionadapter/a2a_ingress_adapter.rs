//! 入站任务只允许原始会话、输入和亲和键操作，重复回复按回执标识去重。
use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Default)]
struct Delivery {
    acknowledged: HashSet<String>,
    terminal: bool,
}

struct Binding {
    session: Session,
    link: String,
    submission: RequestReceipt,
    receiver: Box<dyn Fn(Reply) -> PortResult<()> + Send + Sync>,
    // 回执由阻塞线程串行交付。取消请求必须异步等待交付结果，避免占住接收请求的线程。
    delivery: tokio::sync::Mutex<Delivery>,
}
impl Binding {
    fn deliver(&self, reply: Reply) -> PortResult<Receipt> {
        let mut state = self.delivery.blocking_lock();
        let id = reply.receipt_id.clone();
        if state.acknowledged.contains(&id) {
            return Ok(Receipt::new(id, "DUPLICATE", "", 0));
        }
        if state.terminal {
            return Ok(Receipt::new(id, "CLOSED", "terminal", 0));
        }
        let terminal = reply.kind != "PROGRESS";
        catch_unwind(AssertUnwindSafe(|| (self.receiver)(reply))).map_err(|_| {
            PortError::Failure {
                reason: "A2A receiver failed".into(),
                retryable: true,
            }
        })??;
        state.acknowledged.insert(id.clone());
        state.terminal = terminal;
        Ok(Receipt::applied(id, 0))
    }
}

/// DA 会话的委派回复端口。一个注册表中的地址在该请求结束前固定到原始接收者。
#[derive(Default, Clone)]
pub struct A2aIngressAdapter {
    tasks: Arc<Mutex<HashMap<String, Arc<Binding>>>>,
}
impl A2aIngressAdapter {
    /// 提交绑定回复目标的输入，同一注册的重复提交返回最初回执。需在 Tokio 运行时调用。
    ///
    /// # Errors
    /// 未指定回复目标、地址已绑定到其他会话、输入或亲和键时拒绝。
    pub fn submit(
        &self,
        session: &Session,
        input: Input,
        link: impl Into<String>,
        receiver: impl Fn(Reply) + Send + Sync + 'static,
    ) -> RpcResult<RequestReceipt> {
        self.submit_with_ack(session, input, link, move |reply| {
            receiver(reply);
            Ok(())
        })
    }

    /// 绑定能反馈投递失败的宿主接收者。仅在接收者返回成功后记入已确认集合，
    /// 失败的同一回执仍可重试。接收者在阻塞线程执行，不应重入同一目标的投递。
    ///
    /// # Errors
    /// 当前无 Tokio 运行时，或回复标识为空、与其他请求冲突时，拒绝提交。
    pub fn submit_with_ack(
        &self,
        session: &Session,
        input: Input,
        link: impl Into<String>,
        receiver: impl Fn(Reply) -> PortResult<()> + Send + Sync + 'static,
    ) -> RpcResult<RequestReceipt> {
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| RpcFailure::invalid_input("A2A requires a Tokio runtime"))?;
        let id = input
            .reply_to
            .clone()
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| RpcFailure::invalid_input("missing A2A reply target"))?;
        let link = link.into();
        let mut tasks = lock(&self.tasks);
        if let Some(binding) = tasks.get(&id) {
            if !binding.session.same_binding(session)
                || binding.link != link
                || binding.submission.input_id != input.input_id
            {
                return Err(RpcFailure::invalid_input("conflicting A2A task"));
            }
            return Ok(binding.submission.clone());
        }
        let submission = session.submit(input);
        let binding = Arc::new(Binding {
            session: session.clone(),
            link,
            submission: submission.clone(),
            receiver: Box::new(receiver),
            delivery: tokio::sync::Mutex::default(),
        });
        tasks.insert(id.clone(), binding.clone());
        let registry = Arc::downgrade(&self.tasks);
        drop(tasks);
        runtime.spawn(async move {
            binding.submission.completed().await;
            if let Some(tasks) = registry.upgrade() {
                let mut tasks = lock(&tasks);
                if tasks.get(&id).is_some_and(|b| Arc::ptr_eq(b, &binding)) {
                    tasks.remove(&id);
                }
            }
        });
        Ok(submission)
    }
    /// 仅取消仍在进行且亲和键匹配的委派。未命中时返回 REJECTED。
    pub async fn cancel(&self, id: &str, reason: &str, link: &str) -> Receipt {
        let binding = lock(&self.tasks).get(id).cloned();
        if let Some(binding) = binding.filter(|b| b.link == link) {
            if binding.delivery.lock().await.terminal {
                return Receipt::new(id, "REJECTED", "unknown task", 0);
            }
            return binding
                .session
                .cancel(
                    Target::Delegation(binding.submission.input_id.clone()),
                    reason,
                )
                .await;
        }
        Receipt::new(id, "REJECTED", "unknown task", 0)
    }
}
#[async_trait]
impl Replies for A2aIngressAdapter {
    async fn reply(&self, reply: Reply) -> PortResult<Receipt> {
        let binding = lock(&self.tasks).get(&reply.target).cloned();
        let Some(binding) = binding else {
            return Ok(Receipt::new(reply.receipt_id, "CLOSED", "unknown task", 0));
        };
        tokio::task::spawn_blocking(move || binding.deliver(reply))
            .await
            .map_err(|_| PortError::Failure {
                reason: "A2A delivery interrupted".into(),
                retryable: true,
            })?
    }
}
