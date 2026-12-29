use super::*;

/// 一次远程委派的身份和预算。重试保留 operation_key，各次委派独立生成。
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCall {
    pub scope: Scope,
    pub name: String,
    pub call_id: String,
    pub operation_key: String,
    pub remaining: Duration,
}

impl RemoteCall {
    /// 为新的独立调用生成幂等键。可复用该对象重试同一次委派。
    pub fn new(
        scope: Scope,
        name: impl Into<String>,
        call_id: impl Into<String>,
        remaining: Duration,
    ) -> Self {
        Self {
            scope,
            name: name.into(),
            call_id: call_id.into(),
            operation_key: uuid::Uuid::new_v4().to_string(),
            remaining,
        }
    }
    pub(super) fn validate(&self) -> RpcResult<()> {
        if [&self.name, &self.call_id, &self.operation_key]
            .iter()
            .any(|id| id.trim().is_empty())
        {
            return Err(RpcFailure::invalid_input("missing remote call identity"));
        }
        Ok(())
    }
}
impl From<&Execution> for RemoteCall {
    fn from(call: &Execution) -> Self {
        Self {
            scope: call.scope.clone(),
            name: call.call.name.clone(),
            call_id: call.call.call_id.clone(),
            operation_key: call.operation_key.clone(),
            remaining: call.remaining,
        }
    }
}
