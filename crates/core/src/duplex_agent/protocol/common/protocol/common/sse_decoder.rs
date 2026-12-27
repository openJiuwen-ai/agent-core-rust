//! 增量解码 SSE 的 data 字段，只有收到完整行后才按 UTF-8 解码。
use std::str::Utf8Error;

#[derive(Default)]
pub(crate) struct SseDecoder {
    buffer: Vec<u8>,
    scanned: usize,
}

impl SseDecoder {
    /// 尚未产出事件的字节数。调用方据此限制响应积压。
    pub(crate) fn pending(&self) -> usize {
        self.buffer.len()
    }

    /// 追加可能跨越字符、CRLF 或事件边界的数据。
    ///
    /// # Errors
    /// 已经结束的事件包含无效 UTF-8 时返回错误。
    pub(crate) fn append(&mut self, chunk: &[u8]) -> Result<Vec<String>, Utf8Error> {
        self.append_events(chunk)
            .map(|events| events.into_iter().map(|(_, data)| data).collect())
    }

    /// MCP 的连接协商需要区分 endpoint 和 message 事件，数据解码与普通 SSE 保持一致。
    ///
    /// # Errors
    /// 完整帧包含非法 UTF-8 时返回错误。
    pub(crate) fn append_events(
        &mut self,
        chunk: &[u8],
    ) -> Result<Vec<(String, String)>, Utf8Error> {
        self.buffer.extend_from_slice(chunk);
        let mut start = 0;
        let mut events = Vec::new();
        for i in self.scanned..self.buffer.len() {
            if self.buffer[i] != b'\n' {
                continue;
            }
            let end = if i > start && self.buffer[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            if end == start || self.buffer[end - 1] == b'\n' {
                if let Some(payload) = event(&self.buffer[start..end])? {
                    events.push(payload);
                }
                start = i + 1;
            }
        }
        self.buffer.drain(..start);
        self.scanned = self.buffer.len();
        Ok(events)
    }

    /// 读到 EOF 时处理最后一个没有空行分隔的事件。重复调用不产生数据。
    ///
    /// # Errors
    /// 尾部不是完整 UTF-8 时返回错误。
    pub(crate) fn finish(&mut self) -> Result<Vec<String>, Utf8Error> {
        self.scanned = 0;
        Ok(event(&std::mem::take(&mut self.buffer))?
            .map(|(_, data)| data)
            .into_iter()
            .collect())
    }
}

fn event(block: &[u8]) -> Result<Option<(String, String)>, Utf8Error> {
    let raw = std::str::from_utf8(block)?;
    let data = raw
        .lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .map(|s| s.strip_prefix(' ').unwrap_or(s))
        .collect::<Vec<_>>();
    let name = raw
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("event:"))
        .unwrap_or_default()
        .trim_start();
    Ok((!data.is_empty()).then(|| (name.to_owned(), data.join("\n"))))
}
