use super::{
    a2a_rpc_publisher::{error, response},
    task_snapshots::TaskSnapshots,
    *,
};

/// 每个服务注册独享的入站 JSON-RPC 处理器。任务查询与取消均校验亲和键。
pub struct A2aRpcHandler {
    ingress: A2aIngressAdapter,
    snapshots: Arc<Mutex<TaskSnapshots>>,
}
impl A2aRpcHandler {
    /// 创建使用独立短期快照的处理器。
    pub fn new(ingress: A2aIngressAdapter) -> Self {
        Self {
            ingress,
            snapshots: Arc::default(),
        }
    }
    /// 清除已保存的任务快照，不改变仍在执行的会话。
    pub fn clear(&self) {
        lock(&self.snapshots).clear();
    }
    fn control(&self, packet: Value) -> A2aRpcRequest {
        A2aRpcRequest {
            id: Value::Null,
            snapshots: self.snapshots.clone(),
            send: None,
            control: Some(packet),
        }
    }
    /// 解析原始请求。查询、取消和格式错误直接生成 JSON-RPC 控制响应，业务请求由调用方提交。
    pub async fn parse(&self, body: &str, headers: &Attributes) -> A2aRpcRequest {
        let Ok(request) = serde_json::from_str::<Value>(body) else {
            return self.control(error(&Value::Null, -32700, "parse error"));
        };
        let id = &request["id"];
        let method = text(&request, "method");
        let params = &request["params"];
        let link = header(headers, AFFINITY).unwrap_or_default();
        if matches!(
            method,
            "GetTask" | "tasks/get" | "CancelTask" | "tasks/cancel"
        ) {
            let address = text(params, "id");
            if address.trim().is_empty() {
                return self.control(error(id, -32602, "missing task id"));
            }
            if matches!(method, "GetTask" | "tasks/get") {
                let task = lock(&self.snapshots).read(address, link);
                return self.control(match task {
                    Some(task) => response(id, task),
                    None => error(id, -32001, "task not found"),
                });
            }
            let ack = self
                .ingress
                .cancel(address, "peer cancellation", link)
                .await;
            let state = if ack.status == "APPLIED" {
                "TASK_STATE_CANCELED"
            } else {
                "TASK_STATE_REJECTED"
            };
            return self.control(response(id, json!({"id":address,"status":{"state":state}})));
        }
        let stream = matches!(method, "SendStreamingMessage" | "message/stream");
        if !stream && !matches!(method, "SendMessage" | "message/send") {
            return self.control(error(id, -32601, "unknown method"));
        }
        let msg = &params["message"];
        let (Some(context), Some(message), Some(parts)) = (
            msg["contextId"].as_str(),
            msg["messageId"].as_str(),
            msg["parts"].as_array(),
        ) else {
            return self.control(error(id, -32602, "invalid message"));
        };
        let metadata = msg.get("metadata").cloned().unwrap_or_else(|| json!({}));
        if !metadata.is_object() {
            return self.control(error(id, -32602, "invalid message metadata"));
        }
        let minimum = metadata.get("minRevision").map_or(Some(0), Value::as_u64);
        let remaining = metadata
            .get("remainingMs")
            .map_or(Some(120_000), Value::as_u64);
        let (Some(minimum), Some(remaining)) = (
            minimum.filter(|v| *v <= i64::MAX as u64),
            remaining.filter(|v| *v > 0),
        ) else {
            return self.control(error(id, -32602, "invalid delegation budget"));
        };
        let send = A2aRpcSend {
            context_id: context.into(),
            message_id: message.into(),
            link: link.into(),
            metadata,
            query: parts.iter().map(|p| text(p, "text")).collect(),
            minimum,
            deadline: Instant::now() + Duration::from_millis(remaining.min(120_000)),
            stream,
        };
        A2aRpcRequest {
            id: id.clone(),
            snapshots: self.snapshots.clone(),
            send: Some(send),
            control: None,
        }
    }
}
