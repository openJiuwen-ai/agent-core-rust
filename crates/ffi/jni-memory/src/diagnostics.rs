//! Lite AAR 的 Android 调试日志。

#[cfg(target_os = "android")]
mod android {
    use std::ffi::{c_char, c_int, CString};

    const INFO: c_int = 4;
    const MAX_CHUNK_BYTES: usize = 3000;

    #[link(name = "log")]
    extern "C" {
        fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    pub(super) fn write(event: &str, details: &str) {
        let mut remaining = details;
        let mut part = 1;
        loop {
            let mut end = remaining.len().min(MAX_CHUNK_BYTES);
            while !remaining.is_char_boundary(end) {
                end -= 1;
            }
            let (chunk, rest) = remaining.split_at(end);
            let line = format!("{event} part={part} {}", chunk.replace('\0', "\\u0000"));
            if let Ok(text) = CString::new(line) {
                // tag 和 text 都在同步调用期间保持有效，且以 NUL 结尾。
                let status = unsafe {
                    __android_log_write(INFO, c"JiuwenMemoryLite".as_ptr(), text.as_ptr())
                };
                if status < 0 {
                    break;
                }
            }
            if rest.is_empty() {
                break;
            }
            remaining = rest;
            part += 1;
        }
    }
}

pub(crate) fn info(event: &str, details: impl FnOnce() -> String) {
    #[cfg(target_os = "android")]
    android::write(event, &details());
    #[cfg(not(target_os = "android"))]
    let _ = (event, details);
}
