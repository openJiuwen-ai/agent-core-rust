use super::*;

/// 绑定服务器、租户首部和目录过滤条件的快照。
pub struct McpCatalog {
    adapter: Arc<McpCallAdapter>,
    endpoint: Url,
    headers: Attributes,
    filters: Vec<(String, String)>,
    metadata: Value,
}
impl McpCatalog {
    /// 存储目录查询上下文。版本请求只包含显式过滤参数。
    pub fn new(
        adapter: Arc<McpCallAdapter>,
        endpoint: Url,
        headers: Attributes,
        filters: Attributes,
        metadata: Value,
    ) -> Self {
        Self::with_ordered_filters(
            adapter,
            endpoint,
            headers,
            filters.into_iter().collect(),
            metadata,
        )
    }

    /// 按宿主提供的顺序构造版本探测的查询参数，保留顺序敏感的路由和签名。
    pub fn with_ordered_filters(
        adapter: Arc<McpCallAdapter>,
        endpoint: Url,
        headers: Attributes,
        filters: Vec<(String, String)>,
        metadata: Value,
    ) -> Self {
        Self {
            adapter,
            endpoint,
            headers,
            filters,
            metadata,
        }
    }
    /// 读取工具版本。不支持版本端点时返回空串。
    ///
    /// # Errors
    /// 传输失败或响应含多个版本时返回错误。
    pub async fn probe(&self) -> RpcResult<String> {
        let mut url = self.endpoint.clone();
        url.set_fragment(None);
        url.set_query(None);
        let path = format!("{}/tools/version", url.path().trim_end_matches('/'));
        url.set_path(&path);
        if !self.filters.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(self.filters.iter().map(|(k, v)| (k, v)));
        }
        let mut request = RpcRequest::new(
            url,
            self.headers.clone(),
            "tools/version",
            json!({}),
            Duration::from_secs(1),
        );
        request.kind = RpcKind::Get;
        let (_, mut results) = self.adapter.collect(request).await?;
        match results.len() {
            0 => Ok(String::new()),
            1 => Ok(match results.remove(0).get("tools_version") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => String::new(),
            }),
            _ => Err(RpcFailure::invalid("ambiguous MCP version")),
        }
    }
    /// 完成分页后再次核对已知版本。
    ///
    /// # Errors
    /// 请求失败或发现期间发生目录变更时不发布本次快照。
    pub async fn list(&self, version: &str) -> RpcResult<McpDiscovery> {
        let result = self
            .adapter
            .discover(
                &self.endpoint,
                &self.headers,
                self.metadata.clone(),
                Duration::from_secs(10),
            )
            .await?;
        if !version.is_empty() && version != self.probe().await? {
            return Err(RpcFailure::invalid("MCP catalog changed during discovery"));
        }
        Ok(result)
    }
}
