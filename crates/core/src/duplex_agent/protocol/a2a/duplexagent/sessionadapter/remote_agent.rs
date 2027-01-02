//! 普通调用和会话工具共用同一发送、恢复、取消和释放过程。
use super::{
    a2a_remote_client::{A2aRemoteClient, Release},
    *,
};
use crate::duplexagent::session::Report;

#[derive(PartialEq, Eq)]
enum Delivery {
    Invoke,
    Stream,
    Tool,
}

/// 携带 Scope 的 A2A 远程代理。克隆共享按会话隔离的客户端与远端版本。
/// 调用结束后可继续复用同一代理，会话释放时调用 [Self::release]。
#[derive(Clone)]
pub struct RemoteAgent {
    clients: Arc<Mutex<HashMap<Scope, Arc<A2aRemoteClient>>>>,
    transport: Arc<dyn RpcTransport>,
    observer: Option<RpcObserver>,
    release_group: Arc<Release>,
}
impl RemoteAgent {
    /// 绑定唯一传输。调用不会自行选择其他后端或重放业务。
    pub fn new(transport: Arc<dyn RpcTransport>) -> Self {
        Self {
            clients: Default::default(),
            transport,
            observer: None,
            release_group: Arc::new(|_| {}),
        }
    }

    /// 在最后一个业务及控制请求均停止后释放对应连接组。
    pub fn with_group_release(mut self, release: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.release_group = Arc::new(release);
        self
    }

    /// 观察请求和响应时序。字段不含凭据、消息、工具参数或原始结果。
    pub fn with_rpc_observer(
        mut self,
        observe: impl Fn(&str, &Value) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(Arc::new(observe));
        self
    }

    /// 发送 SendMessage 并等待收尾。追问、远端失败与发送失败均由结果类型表示。
    ///
    /// # Errors
    /// 工作任务被外部中断且未产生终态时返回错误。
    ///
    /// # Panics
    /// 必须在 Tokio 运行时调用。
    pub async fn invoke(
        &self,
        call: RemoteCall,
        message: RemoteMessage,
    ) -> RpcResult<RemoteResult> {
        let terminal = Arc::new(Mutex::new(None));
        let target = terminal.clone();
        let channel = delivery(move |event| {
            if event.kind() != ReportKind::Working {
                *lock(&target) = Some(event);
            }
        });
        let info = AttemptInfo::remote(&call.operation_key, call.remaining, false);
        let handle = self.dispatch(
            Delivery::Invoke,
            info,
            call,
            std::future::ready(Ok(message)),
            channel,
        );
        handle.stopped().await;
        let result = lock(&terminal).take();
        result.ok_or_else(|| RpcFailure::response("A2A worker stopped without a terminal report"))
    }

    /// 发送 SendStreamingMessage，交付全部业务进度和唯一终态。receiver 应快速返回。
    /// 发出取消后仍应等待 [Handle::stopped] 确认传输和控制请求退出。
    ///
    /// # Panics
    /// 必须在 Tokio 运行时调用。
    pub fn stream(
        &self,
        call: RemoteCall,
        message: RemoteMessage,
        receiver: impl Fn(RemoteResult) + Send + Sync + 'static,
    ) -> Handle {
        self.stream_with_async_route(call, std::future::ready(Ok(message)), receiver)
    }

    /// 供 JNI 等异步宿主在其工作线程上解析路由。调用返回前绑定本代客户端，
    /// 避免排队期间发生 [Self::release] 后将旧回复记入下一代。
    ///
    /// # Panics
    /// 必须在 Tokio 运行时调用。
    pub fn stream_with_async_route(
        &self,
        call: RemoteCall,
        route: impl std::future::Future<Output = RpcResult<RemoteMessage>> + Send + 'static,
        receiver: impl Fn(RemoteResult) + Send + Sync + 'static,
    ) -> Handle {
        self.stream_with_delivery(call, route, delivery(receiver))
    }

    /// 供带回执的宿主流式消费业务事件。交付失败应返回 DELIVERY_FAILED，禁止按网络断流补查。
    ///
    /// # Panics
    /// 必须在 Tokio 运行时调用。
    pub fn stream_with_delivery(
        &self,
        call: RemoteCall,
        route: impl std::future::Future<Output = RpcResult<RemoteMessage>> + Send + 'static,
        receiver: BoundCall,
    ) -> Handle {
        let info = AttemptInfo::remote(&call.operation_key, call.remaining, true);
        let channel = BoundCall::new(move |report| {
            if matches!(
                report.kind,
                ReportKind::Started | ReportKind::Control | ReportKind::CancelRequested
            ) {
                return Receipt::applied(report.delivery_id, report.version as u64);
            }
            receiver.report(report)
        });
        self.dispatch(Delivery::Stream, info, call, route, channel)
    }

    // SessionLoop 保留控制事实和首个有意义的进度。路由解析仍在工作任务内执行。
    pub(super) fn tool(
        &self,
        info: AttemptInfo,
        call: RemoteCall,
        route: impl std::future::Future<Output = RpcResult<RemoteMessage>> + Send + 'static,
        channel: BoundCall,
    ) -> Handle {
        self.dispatch(Delivery::Tool, info, call, route, channel)
    }

    fn dispatch(
        &self,
        mode: Delivery,
        info: AttemptInfo,
        call: RemoteCall,
        route: impl std::future::Future<Output = RpcResult<RemoteMessage>> + Send + 'static,
        channel: BoundCall,
    ) -> Handle {
        // 派发前捕获这一代客户端。同名会话重建后，旧请求不再回查表。
        let client = lock(&self.clients)
            .entry(call.scope.clone())
            .or_default()
            .clone();
        let release = self.release_group.clone();
        ProtocolAttempt::start(
            info,
            channel,
            self.transport.clone(),
            self.observer.clone(),
            move |attempt| async move {
                client
                    .send(
                        attempt,
                        call,
                        route.await?,
                        mode != Delivery::Invoke,
                        release,
                    )
                    .await
            },
        )
    }

    /// 断开当前会话关联。已经发出的请求仍由原来的句柄负责收尾。
    pub fn release(&self, scope: &Scope) {
        lock(&self.clients).remove(scope);
    }
}

fn delivery(receiver: impl Fn(RemoteResult) + Send + Sync + 'static) -> BoundCall {
    BoundCall::new(move |report: Report| {
        let receipt = Receipt::applied(&report.delivery_id, report.version as u64);
        if !matches!(
            report.kind,
            ReportKind::Started | ReportKind::Control | ReportKind::CancelRequested
        ) {
            receiver(RemoteResult { report });
        }
        receipt
    })
}
