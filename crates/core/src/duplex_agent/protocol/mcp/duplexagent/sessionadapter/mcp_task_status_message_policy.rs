use super::*;
use crate::tools::mcp::task::McpTaskStatusMessages as Defaults;

type ExtractToken = dyn Fn(&str) -> Option<String> + Send + Sync;

/// 单个 MCP 客户端对 working 消息的解释，不改变协议状态和原始消息。
#[derive(Clone)]
pub struct McpTaskStatusMessagePolicy {
    queued: String,
    active_running: String,
    active_resumed: String,
    extract: Option<Arc<ExtractToken>>,
}

impl Default for McpTaskStatusMessagePolicy {
    fn default() -> Self {
        Self {
            queued: Defaults::DEFAULT_QUEUED.into(),
            active_running: Defaults::DEFAULT_ACTIVE_RUNNING.into(),
            active_resumed: Defaults::DEFAULT_ACTIVE_RESUMED.into(),
            extract: None,
        }
    }
}

impl McpTaskStatusMessagePolicy {
    /// 创建独立的排队、运行和恢复状态标识，忽略首尾空白。
    ///
    /// # Errors
    /// 标识为空或排队与任一运行标识相同时返回参数错误。
    pub fn new(queued: &str, running: &str, resumed: &str) -> RpcResult<Self> {
        let [queued, running, resumed] = [queued, running, resumed].map(str::trim);
        if [queued, running, resumed].contains(&"")
            || queued.eq_ignore_ascii_case(running)
            || queued.eq_ignore_ascii_case(resumed)
        {
            return Err(RpcFailure::invalid_input("invalid MCP task status tokens"));
        }
        Ok(Self {
            queued: queued.into(),
            active_running: running.into(),
            active_resumed: resumed.into(),
            extract: None,
        })
    }

    /// 从服务端的复合消息中提取状态标识，无法识别时保留 working 进度。
    pub fn with_token_extractor(
        mut self,
        extract: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.extract = Some(Arc::new(extract));
        self
    }

    /// 返回本实例排队、运行和恢复的状态标识。
    pub fn tokens(&self) -> (&str, &str, &str) {
        (&self.queued, &self.active_running, &self.active_resumed)
    }

    /// 仅排队标识抑制进度；缺失或未知消息继续发送。
    pub fn is_queued(&self, message: Option<&str>) -> bool {
        let Some(message) = message else { return false };
        let matches = |token: &str| self.queued.eq_ignore_ascii_case(token.trim());
        match &self.extract {
            Some(extract) => extract(message).as_deref().is_some_and(matches),
            None => matches(message),
        }
    }
}
