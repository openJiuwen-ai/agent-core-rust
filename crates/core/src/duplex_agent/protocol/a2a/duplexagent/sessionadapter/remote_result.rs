use super::*;
use crate::duplexagent::session::Report;

/// 普通 A2A 调用的进度或终态。report 完整保留原文、版本、可回答性与发送证据。
#[derive(Clone, Debug)]
pub struct RemoteResult {
    pub report: Report,
}

impl RemoteResult {
    /// 取得当前进度、追问、终态或传输失败的种类。
    pub fn kind(&self) -> ReportKind {
        self.report.kind
    }
    /// 优先取消息文本，其次取产物内容，最后读取 metadata.result_text。
    pub fn text(&self) -> String {
        let Ok(value) = serde_json::from_str::<Value>(&self.report.payload_json) else {
            return String::new();
        };
        let parts = |value: &Value| -> String {
            value["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|part| text(part, "text"))
                .collect()
        };
        let mut result = parts(&value);
        if result.is_empty() {
            result = value["artifacts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(parts)
                .collect();
        }
        if result.is_empty() {
            result = text(&value["metadata"], "result_text").to_owned();
        }
        result
    }
}
