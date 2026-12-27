use super::super::{McpClient, NO_TIMEOUT};
use crate::common::exception::BaseError;
use serde_json::Value;
/// 转发一次自定义 RPC。未指定超时时使用客户端默认策略。
///
/// # Errors
/// 客户端不支持该方法、请求失败或响应不合法时返回底层错误。
pub async fn send_custom_request(
    client: &dyn McpClient,
    method: &str,
    params: &Value,
    timeout: Option<f32>,
) -> Result<Value, BaseError> {
    client
        .send_custom_request(method, params, timeout.unwrap_or(NO_TIMEOUT))
        .await
}
