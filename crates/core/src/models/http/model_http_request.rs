use std::{collections::BTreeMap, time::Duration};
/// 交给宿主传输的完整请求。头部可能包含凭证，禁止直接输出到日志。
#[derive(Clone)]
pub struct ModelHttpRequest {
    /// HTTP 方法。
    pub method: String,
    /// 完整地址。
    pub url: String,
    /// HTTP 头部。
    pub headers: BTreeMap<String, String>,
    /// UTF-8 正文。
    pub body: Option<String>,
    /// 可选内容类型。
    pub content_type: Option<String>,
    /// 请求总时限。
    pub timeout: Option<Duration>,
    /// 客户端是否显式关闭证书检查。
    pub insecure_tls: bool,
}
impl ModelHttpRequest {
    /// 将可重放的原生请求转换成宿主的字符串协议。
    ///
    /// # Errors
    /// 头部或正文不能按 UTF-8 读取、正文为一次性流时返回错误。
    pub(crate) fn from_request(
        r: reqwest::Request,
        insecure_tls: bool,
        timeout: Duration,
    ) -> Result<Self, String> {
        let headers = r
            .headers()
            .iter()
            .map(|(k, v)| {
                v.to_str()
                    .map(|s| (k.to_string(), s.to_owned()))
                    .map_err(|e| e.to_string())
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        let body = r
            .body()
            .map(|b| {
                std::str::from_utf8(b.as_bytes().ok_or("non-replayable model body")?)
                    .map(str::to_owned)
                    .map_err(|e| e.to_string())
            })
            .transpose()?;
        Ok(Self {
            method: r.method().to_string(),
            url: r.url().to_string(),
            content_type: headers.get("content-type").cloned(),
            headers,
            body,
            timeout: r.timeout().copied().or(Some(timeout)),
            insecure_tls,
        })
    }
}
