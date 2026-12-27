/// 模型 SDK 的状态码是有符号整数，宿主也可传入 HTTP 范围外的错误码。
pub trait ModelStreamFailure: std::error::Error {
    /// 返回宿主传入的原始状态码。
    fn status(&self) -> i32;
}

impl ModelStreamFailure for ModelHttpStreamException {
    fn status(&self) -> i32 {
        self.host_status.unwrap_or_else(|| i32::from(self.status))
    }
}

/// 模型传输错误，包含可选的原始原因和 HTTP 状态。
#[derive(Debug)]
pub struct ModelHttpStreamException {
    /// 可公开的错误摘要。
    pub message: String,
    /// HTTP 状态码，无响应为零。
    pub status: u16,
    // 仅记录无法由旧接口表示的值。正常 HTTP 状态继续以公共字段为准。
    host_status: Option<i32>,
    cause: Option<Box<dyn std::error::Error + Send + Sync>>,
}
impl ModelHttpStreamException {
    /// 用原生状态码构造错误，尚未收到响应时传零。
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        Self {
            message: message.into(),
            status,
            host_status: None,
            cause: None,
        }
    }
    /// 保留宿主的有符号错误码。
    pub fn from_host(message: &str, status: i32) -> Self {
        match u16::try_from(status) {
            Ok(code) => Self::new(message, code),
            Err(_) => Self {
                host_status: Some(status),
                ..Self::new(message, 0)
            },
        }
    }

    /// 原生 HTTP 接口保留无符号状态码，不可表示的宿主错误码返回零。
    pub fn status(&self) -> u16 {
        self.status
    }
}
impl std::fmt::Display for ModelHttpStreamException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} (HTTP {})",
            self.message,
            ModelStreamFailure::status(self)
        )
    }
}
impl ModelHttpStreamException {
    /// 关联原始传输错误。
    pub fn with_cause(mut self, cause: Option<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        self.cause = cause;
        self
    }
}
impl std::error::Error for ModelHttpStreamException {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_deref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}
impl From<reqwest::Error> for ModelHttpStreamException {
    fn from(e: reqwest::Error) -> Self {
        let status = e.status().map_or(0, |s| s.as_u16());
        Self::new(e.without_url().to_string(), status)
    }
}

#[test]
fn signed_host_status_is_lossless_without_changing_native_http_codes() {
    use std::error::Error;
    for code in [i32::MIN, -1, 0, 429, 65535, 65536, i32::MAX] {
        let error = ModelHttpStreamException::from_host("stream", code)
            .with_cause(Some(Box::new(std::io::Error::other("interrupted"))));
        let failure: &dyn ModelStreamFailure = &error;
        assert_eq!(failure.status(), code);
        assert_eq!(error.status(), u16::try_from(code).unwrap_or_default());
        assert_eq!(error.source().unwrap().to_string(), "interrupted");
        assert_eq!(error.to_string(), format!("stream (HTTP {code})"));
    }
    let mut native = ModelHttpStreamException::new("stream", 429);
    native.status = 503;
    assert_eq!(ModelStreamFailure::status(&native), 503);
}
