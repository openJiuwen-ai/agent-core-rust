use std::ffi::c_void;
use std::ptr;

pub const ABI_VERSION: u32 = 1;

pub const STATUS_OK: i32 = 0;
pub const STATUS_TIMEOUT: i32 = 1;
pub const STATUS_CLOSED: i32 = 2;
pub const STATUS_INVALID_ARGUMENT: i32 = -1;
pub const STATUS_INVALID_JSON: i32 = -2;
pub const STATUS_NOT_FOUND: i32 = -3;
pub const STATUS_INTERNAL_ERROR: i32 = -4;
pub const STATUS_CALLBACK_ERROR: i32 = -5;
pub const STATUS_CANCELLED: i32 = -6;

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

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenJiuwenRuntimeOptions {
    pub struct_size: u32,
    pub worker_threads: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenJiuwenAgentCard {
    pub struct_size: u32,
    pub id: OpenJiuwenStringView,
    pub name: OpenJiuwenStringView,
    pub description: OpenJiuwenStringView,
    pub input_params: OpenJiuwenJsonView,
    pub output_params: OpenJiuwenJsonView,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenJiuwenInvokeOptions {
    pub struct_size: u32,
    pub session_id: OpenJiuwenStringView,
    pub timeout_ms: u64,
}

pub type OpenJiuwenToolInvokeFn = unsafe extern "C" fn(
    userdata: *mut c_void,
    inputs: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32;

pub type OpenJiuwenUserdataDestroyFn = unsafe extern "C" fn(userdata: *mut c_void);

pub type OpenJiuwenTraceFlushFn = unsafe extern "C" fn(
    userdata: *mut c_void,
    task_id: OpenJiuwenStringView,
    spans: OpenJiuwenJsonView,
);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenJiuwenToolCallbacks {
    pub struct_size: u32,
    pub userdata: *mut c_void,
    pub invoke: Option<OpenJiuwenToolInvokeFn>,
    pub destroy: Option<OpenJiuwenUserdataDestroyFn>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenJiuwenTraceCallbacks {
    pub struct_size: u32,
    pub userdata: *mut c_void,
    pub flush: Option<OpenJiuwenTraceFlushFn>,
    pub destroy: Option<OpenJiuwenUserdataDestroyFn>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenJiuwenToolCard {
    pub struct_size: u32,
    pub id: OpenJiuwenStringView,
    pub name: OpenJiuwenStringView,
    pub description: OpenJiuwenStringView,
    pub input_params: OpenJiuwenJsonView,
    pub properties: OpenJiuwenJsonView,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenJiuwenStreamEventType {
    Chunk = 1,
    Completed = 2,
    Error = 3,
    Cancelled = 4,
}

#[repr(C)]
pub struct OpenJiuwenStreamEvent {
    pub struct_size: u32,
    pub type_: OpenJiuwenStreamEventType,
    pub payload: OpenJiuwenOwnedJson,
}

impl Default for OpenJiuwenStreamEvent {
    fn default() -> Self {
        Self {
            struct_size: std::mem::size_of::<Self>() as u32,
            type_: OpenJiuwenStreamEventType::Completed,
            payload: OpenJiuwenOwnedJson::default(),
        }
    }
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

pub unsafe fn json_from_view(view: OpenJiuwenJsonView) -> Result<serde_json::Value, String> {
    let bytes = view_bytes(view.data, view.size)?;
    if bytes.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_slice(bytes).map_err(|e| format!("invalid JSON: {e}"))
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

pub unsafe fn take_owned_json(value: &mut OpenJiuwenOwnedJson) -> Vec<u8> {
    if value.data.is_null() {
        return Vec::new();
    }
    let bytes = Vec::from_raw_parts(value.data, value.size, value.capacity);
    *value = OpenJiuwenOwnedJson::default();
    bytes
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

pub unsafe fn write_json_bytes(
    output: *mut OpenJiuwenOwnedJson,
    bytes: &[u8],
) -> Result<(), String> {
    serde_json::from_slice::<serde_json::Value>(bytes).map_err(|e| format!("invalid JSON: {e}"))?;
    let output = output
        .as_mut()
        .ok_or_else(|| "output JSON pointer is null".to_string())?;
    free_owned_json(output);
    *output = owned_json_bytes(bytes.to_vec());
    Ok(())
}

pub fn null_string_view() -> OpenJiuwenStringView {
    OpenJiuwenStringView {
        data: ptr::null(),
        size: 0,
    }
}
