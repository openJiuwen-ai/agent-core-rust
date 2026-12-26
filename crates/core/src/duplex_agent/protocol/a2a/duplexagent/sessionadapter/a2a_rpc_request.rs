use super::{task_snapshots::TaskSnapshots, *};

/// 解析结果。控制请求可直接返回，发送请求由调用方选择 DA 会话并创建发布器。
pub struct A2aRpcRequest {
    pub(super) id: Value,
    pub(super) snapshots: Arc<Mutex<TaskSnapshots>>,
    pub(super) send: Option<A2aRpcSend>,
    pub(super) control: Option<Value>,
}
impl A2aRpcRequest {
    /// 读取无需提交会话的控制应答或协议错误。
    pub fn control(&self) -> Option<&Value> {
        self.control.as_ref()
    }
    /// 获取待提交业务。控制请求返回空值。
    pub fn send(&self) -> Option<&A2aRpcSend> {
        self.send.as_ref()
    }
    /// 为当前业务创建进度和终态发布器。控制请求不创建发布器。
    pub fn publisher(
        &self,
        events: impl Fn(Value) + Send + Sync + 'static,
    ) -> Option<A2aRpcPublisher> {
        Some(A2aRpcPublisher::new(
            self.id.clone(),
            self.snapshots.clone(),
            self.send.clone()?,
            Box::new(events),
        ))
    }
}
