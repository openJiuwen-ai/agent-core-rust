//! C ABI structures for gateway_capi.
//!
//! ⚠️ 与 `openjiuwen-capi/src/abi.rs` 保持**字节一致**（`#[repr(C)]`、字段顺序、
//! `struct_size` 校验），保证 `libopenjiuwen_capi` 与 `libopenjiuwen_gateway_capi`
//! 可被同一 SA 同时链接、共用同一套宿主侧结构体定义。
//! 本文件只保留 gateway 用到的子集，并新增 3 个错误码（见 §5.4）。
//!
//! 本 crate 不依赖 openjiuwen-capi / openjiuwen-core，只依赖 openjiuwen-gateway。

use std::ptr;

pub const ABI_VERSION: u32 = 1;

pub const STATUS_OK: i32 = 0;
/// 切片等待超时（一轮 pending 结束，可重入）。
pub const STATUS_TIMEOUT: i32 = 1;
pub const STATUS_CLOSED: i32 = 2;
pub const STATUS_INVALID_ARGUMENT: i32 = -1;
pub const STATUS_INVALID_JSON: i32 = -2;
pub const STATUS_NOT_FOUND: i32 = -3;
pub const STATUS_INTERNAL_ERROR: i32 = -4;
pub const STATUS_CALLBACK_ERROR: i32 = -5;
pub const STATUS_CANCELLED: i32 = -6;
/// gateway `Error::Conflict`（已 start 又 login、重复领取等）。
pub const STATUS_CONFLICT: i32 = -7;
/// gateway `Error::Denied`（未授权目标、策略拒绝）。
pub const STATUS_DENIED: i32 = -8;
/// 需重新扫码（二维码 / 配对码已过期）。
pub const STATUS_LOGIN_REQUIRED: i32 = -9;

pub fn validate_struct_size(actual: u32, expected: usize, name: &str) -> Result<(), String> {
    if (actual as usize) < expected {
        return Err(format!(
            "{name}.struct_size is too small: got {actual}, need at least {expected}"
        ));
    }
    Ok(())
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct OpenJiuwenStringView {
    pub data: *const u8,
    pub size: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct OpenJiuwenJsonView {
    pub data: *const u8,
    pub size: usize,
}

#[repr(C)]
#[derive(Default)]
pub struct OpenJiuwenOwnedString {
    pub data: *mut u8,
    pub size: usize,
    pub capacity: usize,
}

#[repr(C)]
#[derive(Default)]
pub struct OpenJiuwenOwnedJson {
    pub data: *mut u8,
    pub size: usize,
    pub capacity: usize,
}

#[repr(C)]
#[derive(Default)]
pub struct OpenJiuwenError {
    pub code: i32,
    pub message: OpenJiuwenOwnedString,
    pub details: OpenJiuwenOwnedJson,
}

pub unsafe fn view_bytes<'a>(data: *const u8, size: usize) -> Result<&'a [u8], String> {
    if size == 0 {
        return Ok(&[]);
    }
    if data.is_null() {
        return Err("non-empty view has a null data pointer".to_string());
    }
    Ok(std::slice::from_raw_parts(data, size))
}

pub unsafe fn string_from_view(view: OpenJiuwenStringView) -> Result<String, String> {
    let bytes = view_bytes(view.data, view.size)?;
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|e| format!("invalid UTF-8: {e}"))
}

pub unsafe fn optional_string_from_view(view: OpenJiuwenStringView) -> Result<Option<String>, String> {
    if view.data.is_null() || view.size == 0 {
        return Ok(None);
    }
    string_from_view(view).map(Some)
}

pub fn owned_string(value: impl Into<Vec<u8>>) -> OpenJiuwenOwnedString {
    let mut bytes = value.into();
    let result = OpenJiuwenOwnedString {
        data: bytes.as_mut_ptr(),
        size: bytes.len(),
        capacity: bytes.capacity(),
    };
    std::mem::forget(bytes);
    result
}

pub fn owned_json(value: &serde_json::Value) -> Result<OpenJiuwenOwnedJson, String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    Ok(owned_json_bytes(bytes))
}

pub fn owned_json_bytes(mut bytes: Vec<u8>) -> OpenJiuwenOwnedJson {
    let result = OpenJiuwenOwnedJson {
        data: bytes.as_mut_ptr(),
        size: bytes.len(),
        capacity: bytes.capacity(),
    };
    std::mem::forget(bytes);
    result
}

pub unsafe fn free_owned_string(value: &mut OpenJiuwenOwnedString) {
    if !value.data.is_null() {
        drop(Vec::from_raw_parts(value.data, value.size, value.capacity));
    }
    *value = OpenJiuwenOwnedString::default();
}

pub unsafe fn free_owned_json(value: &mut OpenJiuwenOwnedJson) {
    if !value.data.is_null() {
        drop(Vec::from_raw_parts(value.data, value.size, value.capacity));
    }
    *value = OpenJiuwenOwnedJson::default();
}

pub unsafe fn clear_error(error: *mut OpenJiuwenError) {
    if let Some(error) = error.as_mut() {
        free_owned_string(&mut error.message);
        free_owned_json(&mut error.details);
        error.code = STATUS_OK;
    }
}

pub unsafe fn set_error(error: *mut OpenJiuwenError, code: i32, message: impl Into<String>) {
    if let Some(error) = error.as_mut() {
        free_owned_string(&mut error.message);
        free_owned_json(&mut error.details);
        error.code = code;
        error.message = owned_string(message.into().into_bytes());
    }
}

pub unsafe fn write_json(
    output: *mut OpenJiuwenOwnedJson,
    value: &serde_json::Value,
) -> Result<(), String> {
    let output = output
        .as_mut()
        .ok_or_else(|| "output JSON pointer is null".to_string())?;
    free_owned_json(output);
    *output = owned_json(value)?;
    Ok(())
}

pub fn null_string_view() -> OpenJiuwenStringView {
    OpenJiuwenStringView {
        data: ptr::null(),
        size: 0,
    }
}
