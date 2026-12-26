//! 每个 HTTP 请求使用当前连接建立时解析的认证头，避免同一次握手混入多套凭据。

use crate::common::exception::BaseError;
use crate::tools::mcp::McpServerConfig;

/// Applies auth headers from an MCP server config to every outgoing request.
pub struct McpDynamicAuthRequestCustomizer<'a> {
    config: &'a McpServerConfig,
}

impl<'a> McpDynamicAuthRequestCustomizer<'a> {
    /// 使用建连时已解析的配置创建请求定制器。
    pub fn new(config: &'a McpServerConfig) -> Self {
        Self { config }
    }

    /// 构造发送给内建或自定义传输的请求。认证头使用相同的校验规则。
    ///
    /// # Errors
    /// 非 HTTP(S) 地址、内嵌用户信息或认证头非法时返回错误。
    pub(crate) fn request(
        &self,
        method: reqwest::Method,
        url: &str,
    ) -> Result<reqwest::Request, BaseError> {
        let invalid_url = || {
            crate::common::exception::build_error(
                crate::common::exception::StatusCode::ConfigError,
                "Invalid MCP HTTP URL",
            )
        };
        let url = url::Url::parse(url).map_err(|_| invalid_url())?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid_url());
        }
        let mut request = reqwest::Request::new(method, url);
        for (name, value) in super::mcp_dynamic_auth_headers::parse(&self.config.auth_headers)? {
            request.headers_mut().insert(name, value);
        }
        Ok(request)
    }

    /// 验证请求头并标为敏感字段，避免调试输出显示值。
    ///
    /// # Errors
    /// 请求头名称或值非法时返回配置错误。
    pub(crate) fn customize(
        &self,
        mut request: reqwest::RequestBuilder,
    ) -> Result<reqwest::RequestBuilder, BaseError> {
        for (name, value) in super::mcp_dynamic_auth_headers::parse(&self.config.auth_headers)? {
            request = request.header(name, value);
        }
        Ok(request)
    }
}

#[test]
fn credentials_are_sensitive_http_headers() {
    let cfg = serde_json::from_value(serde_json::json!({
        "server_id":"s", "server_name":"n", "server_path":"http://localhost",
        "auth_headers": {"Authorization":"Bearer private"}
    }))
    .unwrap();
    let req = McpDynamicAuthRequestCustomizer::new(&cfg)
        .customize(reqwest::Client::new().post("http://localhost"))
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(req.headers()["Authorization"], "Bearer private");
    assert!(!format!("{:?}", req.headers()).contains("private"));
}
