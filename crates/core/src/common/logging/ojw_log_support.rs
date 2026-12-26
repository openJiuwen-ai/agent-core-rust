use serde_json::{Map, Value};
/// 将空值和空串显示为占位符。
pub(crate) fn str(value: Option<&str>) -> &str {
    value.filter(|s| !s.is_empty()).unwrap_or("-")
}
/// 按 UTF-16 代码单元截断，零上限表示默认 8192。
pub(crate) fn truncate(value: Option<&str>, max: usize) -> String {
    let Some(value) = value else {
        return "-".into();
    };
    let limit = if max == 0 { 8192 } else { max };
    let len = value.encode_utf16().count();
    if len <= limit {
        return value.into();
    }
    let prefix: Vec<_> = value.encode_utf16().take(limit).collect();
    format!("{}...(len={len})", String::from_utf16_lossy(&prefix))
}
/// 按顺序展示标识，零上限表示最多 8 个。
pub(crate) fn join_ids<'a>(values: impl IntoIterator<Item = &'a str>, max: usize) -> String {
    let limit = if max == 0 { 8 } else { max };
    let mut it = values.into_iter();
    let list = it
        .by_ref()
        .take(limit)
        .map(|s| str(Some(s)))
        .collect::<Vec<_>>();
    if list.is_empty() {
        return "-".into();
    }
    let mut out = list.join("|");
    if it.next().is_some() {
        out.push_str(",...")
    }
    out
}
/// 只输出前 16 个键，避免写出值。
pub(crate) fn keys(map: &Map<String, Value>) -> String {
    join_ids(map.keys().map(String::as_str), 16)
}
/// 递归遮蔽敏感字段，解析失败时不输出原文。
/// 只修改日志副本。工具参数和工具结果有时是二次序列化的 JSON 字符串。
pub(crate) fn redact_value(value: &mut Value) {
    redact(value, 0);
}

fn redact(value: &mut Value, encoded_depth: usize) {
    match value {
        Value::Array(items) => {
            for item in items {
                redact(item, encoded_depth);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                if matches!(
                    key.to_ascii_lowercase().replace(['_', '-'], "").as_str(),
                    "apikey"
                        | "token"
                        | "authorization"
                        | "password"
                        | "secret"
                        | "accesstoken"
                        | "refreshtoken"
                        | "clientsecret"
                ) {
                    *item = Value::String("***".into());
                } else {
                    redact(item, encoded_depth);
                }
            }
        }
        Value::String(raw) if raw.trim_start().starts_with(['{', '[']) => {
            // 限制嵌套字符串的解析层数，避免恶意日志占用过大的栈。
            if encoded_depth >= 3 {
                *raw = "[nested JSON]".into();
            } else if let Ok(mut nested) = serde_json::from_str::<Value>(raw) {
                let before = nested.to_string();
                redact(&mut nested, encoded_depth + 1);
                let after = nested.to_string();
                if before != after {
                    *raw = after;
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn redact_json(json: &str) -> String {
    if json.is_empty() {
        return "-".into();
    }
    let Ok(mut v) = serde_json::from_str(json) else {
        return "[invalid JSON]".into();
    };
    redact_value(&mut v);
    v.to_string()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hides_nested_auth() {
        assert_eq!(
            redact_json(r#"[{"API-Key":"x\"y","token":"z"}]"#),
            r#"[{"API-Key":"***","token":"***"}]"#
        );
        assert_eq!(truncate(Some("😊abc"), 2), "😊...(len=5)");
        assert_eq!(join_ids(["a", "b"], 1), "a,...");
    }
}
