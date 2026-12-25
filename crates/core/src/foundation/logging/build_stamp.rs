//! 编译时的 UTC 时间按东八区展示为 MMddHH。兼容六位构建标签。
use chrono::{DateTime, FixedOffset};
use std::sync::LazyLock;

const FALLBACK_BUILD_TAG: &str = "121216";
static VALUE: LazyLock<String> = LazyLock::new(|| load(option_env!("OJW_BUILD_TIMESTAMP")));

/// 获取进程内恒定的构建标签。
pub(crate) fn value() -> &'static str {
    VALUE.as_str()
}

fn load(raw: Option<&str>) -> String {
    let raw = raw.unwrap_or_default().trim();
    if raw.len() == 6 && raw.bytes().all(|b| b.is_ascii_digit()) {
        return raw.into();
    }
    if let Ok(instant) = DateTime::parse_from_rfc3339(raw) {
        return instant
            .with_timezone(&FixedOffset::east_opt(8 * 3600).expect("UTC+8"))
            .format("%m%d%H")
            .to_string();
    }
    if !raw.is_empty() {
        log::warn!("[OJW][BUILD] op=fallback reason=timestamp-invalid build={FALLBACK_BUILD_TAG}");
    }
    FALLBACK_BUILD_TAG.into()
}

#[test]
fn crosses_midnight() {
    assert_eq!(load(Some("2026-12-31T16:00:00Z")), "010100");
    assert_eq!(load(Some(" 003000 ")), "003000");
    for stamp in [
        None,
        Some(" "),
        Some("${build.time}"),
        Some("invalid"),
        Some("２０２６０１"),
    ] {
        assert_eq!(load(stamp), FALLBACK_BUILD_TAG);
    }
    assert_eq!(value(), load(option_env!("OJW_BUILD_TIMESTAMP")));
}
