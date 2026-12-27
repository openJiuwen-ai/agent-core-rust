/// 模型 HTTP 响应。宿主没有返回有效响应时状态为零。
#[derive(Default)]
pub struct ModelHttpResponse {
    /// HTTP 状态码，无响应为零。
    pub status: u16,
    /// HTTP 头部。
    pub headers: std::collections::BTreeMap<String, String>,
    /// UTF-8 正文。
    pub body: Option<String>,
}
impl ModelHttpResponse {
    /// 判断状态码是否属于 2xx。
    pub fn success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}
