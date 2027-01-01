//! A2A 协议面表驱动测试（由 a2a_protocol_surface_testcase.yaml 生成）。
//!
//! 本地 `Case/Expect` 是共享 `a2a_support::Case` 的扩展（name/ignore/SSE/HTTP/data），
//! 共享 Case 仅服务旧表驱动套件，不在本文件重构，避免波及 588 条旧用例。
//! 布局保持 `crates/core/tests/a2a_protocol_surface.rs`，与仓库现有集成测试一致。
//! conditional/component/live 用例落为独立 `#[ignore]` 函数，避免 runner 静默跳过。

#![allow(dead_code)]

mod a2a_support;

use a2a_support::{parse_sse_frames, post_json, post_sse, post_sse_first_frames, TestServer};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy)]
enum Expect {
    OkTask,
    OkTaskRaw,
    OkIdEcho,
    OkAny { fields: &'static [&'static str], uid: &'static str },
    OkEmpty,
    Rpc { code: i64, contains: &'static str, reason: &'static str, domain: &'static str, id_echo: bool, timestamp: bool, no_sensitive: bool, contains_method: bool },
    ErrorAny,
    Sse { single_key: bool, id_echo: bool, terminal: bool },
    SseSubscribe { single_key: bool, id_echo: bool },
    HttpIn(&'static [u16]),
    HttpRpc { code: i64, contains: &'static str },
    HttpOk { task: bool },
    IdEcho(&'static str),
    Card { fields: &'static [&'static str], shape: &'static str },
}

struct Case {
    tc: &'static str,
    name: &'static str,
    body: &'static str,
    expect: Expect,
    timeout_ms: u64,
}

static A2A_01_SEND_MESSAGE_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_001_001", name: "a2a_send_message_minimal_ok", body: r#"{"jsonrpc":"2.0","id":1001,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_001_002", name: "a2a_send_message_full_fields_ok", body: r#"{"jsonrpc":"2.0","id":1002,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"c-1","taskId":"t-1","metadata":{"k":"v"},"extensions":["https://ext"],"referenceTaskIds":["t-ref"]},"configuration":{"acceptedOutputModes":["text/plain"],"historyLength":10,"returnImmediately":false},"metadata":{"traceId":"t-1"},"tenant":"tenant-a"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_001_003", name: "a2a_send_message_configuration_fields_ok", body: r#"{"jsonrpc":"2.0","id":1003,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":["text/plain"],"historyLength":10,"returnImmediately":false}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_001_004", name: "a2a_send_message_params_ok", body: r#"{"jsonrpc":"2.0","id":1004,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":{"traceId":"t-1"},"tenant":"tenant-a"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_002_001", name: "a2a_send_message_message_missing_invalid_params", body: r#"{"jsonrpc":"2.0","id":1005,"method":"SendMessage","params":{}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_002_002", name: "a2a_send_message_message_null_invalid_params", body: r#"{"jsonrpc":"2.0","id":1006,"method":"SendMessage","params":{"message":null}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_002_003", name: "a2a_send_message_message_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1007,"method":"SendMessage","params":{"message":""}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_002_004", name: "a2a_send_message_message_empty_invalid_params", body: r#"{"jsonrpc":"2.0","id":1008,"method":"SendMessage","params":{"message":{}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_001", name: "a2a_send_message_message_id_normal_ok", body: r#"{"jsonrpc":"2.0","id":1009,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_002", name: "a2a_send_message_message_id_normal_3_chars_ok", body: r#"{"jsonrpc":"2.0","id":20001,"method":"SendMessage","params":{"message":{"messageId":"abc","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_003", name: "a2a_send_message_message_id_normal_10_chars_ok", body: r#"{"jsonrpc":"2.0","id":20001,"method":"SendMessage","params":{"message":{"messageId":"abcdefghij","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_004", name: "a2a_send_message_message_id_normal_alnum_ok", body: r#"{"jsonrpc":"2.0","id":20001,"method":"SendMessage","params":{"message":{"messageId":"a12b","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_005", name: "a2a_send_message_message_id_normal_special_ok", body: r#"{"jsonrpc":"2.0","id":20001,"method":"SendMessage","params":{"message":{"messageId":"aa@#12","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_007", name: "a2a_send_message_message_id_length_1_boundary", body: r#"{"jsonrpc":"2.0","id":20002,"method":"SendMessage","params":{"message":{"messageId":"a","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_008", name: "a2a_send_message_message_id_length_257_invalid_params", body: r#"{"jsonrpc":"2.0","id":20003,"method":"SendMessage","params":{"message":{"messageId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_009", name: "a2a_send_message_message_id_missing_invalid_params", body: r#"{"jsonrpc":"2.0","id":1010,"method":"SendMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_010", name: "a2a_send_message_message_id_empty_invalid_params", body: r#"{"jsonrpc":"2.0","id":1011,"method":"SendMessage","params":{"message":{"messageId":"","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_011", name: "a2a_send_message_message_id_null_parse_error", body: r#"{"jsonrpc":"2.0","id":1012,"method":"SendMessage","params":{"message":{"messageId":null,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_012", name: "a2a_send_message_message_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1013,"method":"SendMessage","params":{"message":{"messageId":123,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_013", name: "a2a_send_message_message_id_bool_parse_error", body: r#"{"jsonrpc":"2.0","id":20004,"method":"SendMessage","params":{"message":{"messageId":true,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_014", name: "a2a_send_message_message_id_array_parse_error", body: r#"{"jsonrpc":"2.0","id":20004,"method":"SendMessage","params":{"message":{"messageId":[],"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_015", name: "a2a_send_message_message_id_object_parse_error", body: r#"{"jsonrpc":"2.0","id":20004,"method":"SendMessage","params":{"message":{"messageId":{},"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_001", name: "a2a_send_message_role_unspecified_ok", body: r#"{"jsonrpc":"2.0","id":1015,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_UNSPECIFIED","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_002", name: "a2a_send_message_role_user_ok", body: r#"{"jsonrpc":"2.0","id":1016,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_003", name: "a2a_send_message_role_agent_ok", body: r#"{"jsonrpc":"2.0","id":1017,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_AGENT","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_004", name: "a2a_send_message_role_numeric_0_ok", body: r#"{"jsonrpc":"2.0","id":1018,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":0,"parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_005", name: "a2a_send_message_role_numeric_1_ok", body: r#"{"jsonrpc":"2.0","id":1019,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":1,"parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_006", name: "a2a_send_message_role_numeric_2_ok", body: r#"{"jsonrpc":"2.0","id":1020,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":2,"parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_007", name: "a2a_send_message_role_empty_parse_error", body: r#"{"jsonrpc":"2.0","id":1021,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown variant", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_008", name: "a2a_send_message_role_unknown_parse_error", body: r#"{"jsonrpc":"2.0","id":1022,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown variant", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_009", name: "a2a_send_message_role_out_of_range_parse_error", body: r#"{"jsonrpc":"2.0","id":1023,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":99,"parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_010", name: "a2a_send_message_role_float_parse_error", body: r#"{"jsonrpc":"2.0","id":1024,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":1.5,"parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_011", name: "a2a_send_message_role_null_parse_error", body: r#"{"jsonrpc":"2.0","id":30087,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":null,"parts":[{"text":"hi"}]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_004_012", name: "a2a_send_message_role_missing_invalid_params", body: r#"{"jsonrpc":"2.0","id":30088,"method":"SendMessage","params":{"message":{"message":{"messageId":"m-1","parts":[{"text":"hi"}]}}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_005_001", name: "a2a_send_message_parts_text_ok", body: r#"{"jsonrpc":"2.0","id":1025,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_005_002", name: "a2a_send_message_parts_missing_invalid_params", body: r#"{"jsonrpc":"2.0","id":1026,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER"}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_005_003", name: "a2a_send_message_parts_empty_invalid_params", body: r#"{"jsonrpc":"2.0","id":1027,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_005_004", name: "a2a_send_message_parts_null_invalid_params", body: r#"{"jsonrpc":"2.0","id":1028,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":null}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_005_005", name: "a2a_send_message_parts_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1029,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":""}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_005_006", name: "a2a_send_message_parts_element_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1030,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[1]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_005_007", name: "a2a_send_message_parts_multi_content_parse_error", body: r#"{"jsonrpc":"2.0","id":1031,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"a","url":"https://x"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "duplicate field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_005_008", name: "a2a_send_message_parts_element_null_parse_error", body: r#"{"jsonrpc":"2.0","id":20012,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[null]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_001", name: "a2a_send_message_part_text_ok", body: r#"{"jsonrpc":"2.0","id":1032,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi","filename":"a.txt","mediaType":"text/plain"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_003", name: "a2a_send_message_part_raw_base64_ok", body: r#"{"jsonrpc":"2.0","id":1036,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"raw":"aGk="}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_004", name: "a2a_send_message_part_url_ok", body: r#"{"jsonrpc":"2.0","id":1039,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"url":"https://example.com"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_006", name: "a2a_send_message_part_data_ok", body: r#"{"jsonrpc":"2.0","id":1041,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"data":{"k":"v"}}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_007", name: "a2a_send_message_part_text_normal_3_chars_ok", body: r#"{"jsonrpc":"2.0","id":20005,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"abc"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_008", name: "a2a_send_message_part_text_normal_10_chars_ok", body: r#"{"jsonrpc":"2.0","id":20005,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"abcdefghij"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_009", name: "a2a_send_message_part_text_normal_alnum_ok", body: r#"{"jsonrpc":"2.0","id":20005,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"a12b"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_010", name: "a2a_send_message_part_text_normal_special_ok", body: r#"{"jsonrpc":"2.0","id":20005,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"aa@#12"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_011", name: "a2a_send_message_part_text_length_1_boundary", body: r#"{"jsonrpc":"2.0","id":20006,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"a"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_012", name: "a2a_send_message_part_text_length_256_boundary", body: r#"{"jsonrpc":"2.0","id":20006,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_013", name: "a2a_send_message_part_text_number_parse_error", body: r#"{"jsonrpc":"2.0","id":1034,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":123}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_014", name: "a2a_send_message_part_text_object_parse_error", body: r#"{"jsonrpc":"2.0","id":1035,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":{}}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_015", name: "a2a_send_message_part_raw_invalid_base64_parse_error", body: r#"{"jsonrpc":"2.0","id":1037,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"raw":"not-base64!"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_016", name: "a2a_send_message_part_raw_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1038,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"raw":123}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_017", name: "a2a_send_message_part_empty_invalid_params", body: r#"{"jsonrpc":"2.0","id":1042,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_018", name: "a2a_send_message_part_metadata_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1043,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi","metadata":[]}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_019", name: "a2a_send_message_part_text_bool_parse_error", body: r#"{"jsonrpc":"2.0","id":20007,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":true}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_020", name: "a2a_send_message_part_text_array_parse_error", body: r#"{"jsonrpc":"2.0","id":20007,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":[]}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_021", name: "a2a_send_message_part_text_chinese_ok", body: r#"{"jsonrpc":"2.0","id":30046,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"中文文本"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_022", name: "a2a_send_message_part_text_emoji_ok", body: r#"{"jsonrpc":"2.0","id":30047,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi😀"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_023", name: "a2a_send_message_part_text_escape_ok", body: r#"{"jsonrpc":"2.0","id":30048,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"a\"b\\c\nd"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_025", name: "a2a_send_message_part_text_float_invalid", body: r#"{"jsonrpc":"2.0","id":30050,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":1.5}]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_026", name: "a2a_send_message_part_raw_empty_ok", body: r#"{"jsonrpc":"2.0","id":30051,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"raw":""}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_028", name: "a2a_send_message_part_raw_long_ok", body: r#"{"jsonrpc":"2.0","id":30053,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"raw":"YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFh"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_029", name: "a2a_send_message_part_raw_object_invalid", body: r#"{"jsonrpc":"2.0","id":30054,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"raw":{}}]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_030", name: "a2a_send_message_part_url_length_1_boundary", body: r#"{"jsonrpc":"2.0","id":30055,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"url":"a"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_031", name: "a2a_send_message_part_url_length_256_boundary", body: r#"{"jsonrpc":"2.0","id":30056,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"url":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_032", name: "a2a_send_message_part_url_number_invalid", body: r#"{"jsonrpc":"2.0","id":30057,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"url":123}]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_033", name: "a2a_send_message_part_url_float_invalid", body: r#"{"jsonrpc":"2.0","id":30058,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"url":1.5}]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_006_034", name: "a2a_send_message_part_url_array_invalid", body: r#"{"jsonrpc":"2.0","id":30059,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"url":[]}]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_001", name: "a2a_send_message_context_id_ok", body: r#"{"jsonrpc":"2.0","id":1044,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"c-1"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_002", name: "a2a_send_message_task_id_existing_ok", body: r#"{"jsonrpc":"2.0","id":1045,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"known-task-1"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_003", name: "a2a_send_message_task_id_new_ok", body: r#"{"jsonrpc":"2.0","id":1046,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"task-new-by-client"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_004", name: "a2a_send_message_message_metadata_ok", body: r#"{"jsonrpc":"2.0","id":1047,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"metadata":{"k":"v"}}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_005", name: "a2a_send_message_message_metadata_keys_3_ok", body: r#"{"jsonrpc":"2.0","id":20013,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"metadata":{"k0":0,"k1":1,"k2":2}}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_006", name: "a2a_send_message_message_metadata_keys_10_ok", body: r#"{"jsonrpc":"2.0","id":20013,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"metadata":{"k0":0,"k1":1,"k2":2,"k3":3,"k4":4,"k5":5,"k6":6,"k7":7,"k8":8,"k9":9}}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_007", name: "a2a_send_message_extensions_count_3_ok", body: r#"{"jsonrpc":"2.0","id":20015,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"extensions":["v0","v1","v2"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_008", name: "a2a_send_message_reference_task_ids_count_3_ok", body: r#"{"jsonrpc":"2.0","id":20015,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"referenceTaskIds":["v0","v1","v2"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_009", name: "a2a_send_message_context_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1048,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":123}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_010", name: "a2a_send_message_message_metadata_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1049,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"metadata":[]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_011", name: "a2a_send_message_extensions_element_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1050,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"extensions":[1]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_012", name: "a2a_send_message_reference_task_ids_element_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1051,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"referenceTaskIds":[1]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_013", name: "a2a_send_message_context_id_length_257_invalid_params", body: r#"{"jsonrpc":"2.0","id":20013,"method":"SendMessage","params":{"message":{"messageId":"m-1","contextId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_014", name: "a2a_send_message_task_id_length_257_invalid_params", body: r#"{"jsonrpc":"2.0","id":20014,"method":"SendMessage","params":{"message":{"messageId":"m-1","taskId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_015", name: "a2a_send_message_context_id_normal_abc", body: r#"{"jsonrpc":"2.0","id":30001,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"abc"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_016", name: "a2a_send_message_context_id_normal_abcdefghij", body: r#"{"jsonrpc":"2.0","id":30002,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"abcdefghij"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_017", name: "a2a_send_message_context_id_normal_a12b", body: r#"{"jsonrpc":"2.0","id":30003,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"a12b"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_018", name: "a2a_send_message_context_id_normal_aaspecial12", body: r#"{"jsonrpc":"2.0","id":30004,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"aa@#12"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_019", name: "a2a_send_message_context_id_length_1_boundary", body: r#"{"jsonrpc":"2.0","id":30005,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"a"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_020", name: "a2a_send_message_context_id_length_256_boundary", body: r#"{"jsonrpc":"2.0","id":30006,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_022", name: "a2a_send_message_context_id_null_invalid", body: r#"{"jsonrpc":"2.0","id":30008,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":null}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_023", name: "a2a_send_message_context_id_float_invalid", body: r#"{"jsonrpc":"2.0","id":30009,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":1.5}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_024", name: "a2a_send_message_context_id_bool_invalid", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":true}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_025", name: "a2a_send_message_context_id_array_invalid", body: r#"{"jsonrpc":"2.0","id":30011,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":[]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_026", name: "a2a_send_message_context_id_object_invalid", body: r#"{"jsonrpc":"2.0","id":30012,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":{}}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_027", name: "a2a_send_message_context_id_missing_ok", body: r#"{"jsonrpc":"2.0","id":30013,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_028", name: "a2a_send_message_task_id_normal_abc", body: r#"{"jsonrpc":"2.0","id":30014,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"abc"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_029", name: "a2a_send_message_task_id_normal_abcdefghij", body: r#"{"jsonrpc":"2.0","id":30015,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"abcdefghij"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_030", name: "a2a_send_message_task_id_normal_a12b", body: r#"{"jsonrpc":"2.0","id":30016,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"a12b"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_031", name: "a2a_send_message_task_id_normal_aaspecial12", body: r#"{"jsonrpc":"2.0","id":30017,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"aa@#12"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_032", name: "a2a_send_message_task_id_length_1_boundary", body: r#"{"jsonrpc":"2.0","id":30018,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"a"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_033", name: "a2a_send_message_task_id_length_256_boundary", body: r#"{"jsonrpc":"2.0","id":30019,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_035", name: "a2a_send_message_task_id_null_invalid", body: r#"{"jsonrpc":"2.0","id":30021,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":null}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_036", name: "a2a_send_message_task_id_number_invalid", body: r#"{"jsonrpc":"2.0","id":30022,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":123}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_037", name: "a2a_send_message_task_id_float_invalid", body: r#"{"jsonrpc":"2.0","id":30023,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":1.5}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_038", name: "a2a_send_message_task_id_bool_invalid", body: r#"{"jsonrpc":"2.0","id":30024,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":true}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_039", name: "a2a_send_message_task_id_array_invalid", body: r#"{"jsonrpc":"2.0","id":30025,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":[]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_040", name: "a2a_send_message_task_id_object_invalid", body: r#"{"jsonrpc":"2.0","id":30026,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":{}}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_041", name: "a2a_send_message_task_id_missing_ok", body: r#"{"jsonrpc":"2.0","id":30027,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_042", name: "a2a_send_message_extensions_count_10_ok", body: r#"{"jsonrpc":"2.0","id":30028,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"extensions":["e0","e1","e2","e3","e4","e5","e6","e7","e8","e9"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_043", name: "a2a_send_message_extensions_count_1_ok", body: r#"{"jsonrpc":"2.0","id":30029,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"extensions":["e0"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_044", name: "a2a_send_message_extensions_count_256_ok", body: r#"{"jsonrpc":"2.0","id":30030,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"extensions":["e0","e1","e2","e3","e4","e5","e6","e7","e8","e9","e10","e11","e12","e13","e14","e15","e16","e17","e18","e19","e20","e21","e22","e23","e24","e25","e26","e27","e28","e29","e30","e31","e32","e33","e34","e35","e36","e37","e38","e39","e40","e41","e42","e43","e44","e45","e46","e47","e48","e49","e50","e51","e52","e53","e54","e55","e56","e57","e58","e59","e60","e61","e62","e63","e64","e65","e66","e67","e68","e69","e70","e71","e72","e73","e74","e75","e76","e77","e78","e79","e80","e81","e82","e83","e84","e85","e86","e87","e88","e89","e90","e91","e92","e93","e94","e95","e96","e97","e98","e99","e100","e101","e102","e103","e104","e105","e106","e107","e108","e109","e110","e111","e112","e113","e114","e115","e116","e117","e118","e119","e120","e121","e122","e123","e124","e125","e126","e127","e128","e129","e130","e131","e132","e133","e134","e135","e136","e137","e138","e139","e140","e141","e142","e143","e144","e145","e146","e147","e148","e149","e150","e151","e152","e153","e154","e155","e156","e157","e158","e159","e160","e161","e162","e163","e164","e165","e166","e167","e168","e169","e170","e171","e172","e173","e174","e175","e176","e177","e178","e179","e180","e181","e182","e183","e184","e185","e186","e187","e188","e189","e190","e191","e192","e193","e194","e195","e196","e197","e198","e199","e200","e201","e202","e203","e204","e205","e206","e207","e208","e209","e210","e211","e212","e213","e214","e215","e216","e217","e218","e219","e220","e221","e222","e223","e224","e225","e226","e227","e228","e229","e230","e231","e232","e233","e234","e235","e236","e237","e238","e239","e240","e241","e242","e243","e244","e245","e246","e247","e248","e249","e250","e251","e252","e253","e254","e255"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_047", name: "a2a_send_message_extensions_257_invalid", body: r#"{"jsonrpc":"2.0","id":30033,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"extensions":["e0","e1","e2","e3","e4","e5","e6","e7","e8","e9","e10","e11","e12","e13","e14","e15","e16","e17","e18","e19","e20","e21","e22","e23","e24","e25","e26","e27","e28","e29","e30","e31","e32","e33","e34","e35","e36","e37","e38","e39","e40","e41","e42","e43","e44","e45","e46","e47","e48","e49","e50","e51","e52","e53","e54","e55","e56","e57","e58","e59","e60","e61","e62","e63","e64","e65","e66","e67","e68","e69","e70","e71","e72","e73","e74","e75","e76","e77","e78","e79","e80","e81","e82","e83","e84","e85","e86","e87","e88","e89","e90","e91","e92","e93","e94","e95","e96","e97","e98","e99","e100","e101","e102","e103","e104","e105","e106","e107","e108","e109","e110","e111","e112","e113","e114","e115","e116","e117","e118","e119","e120","e121","e122","e123","e124","e125","e126","e127","e128","e129","e130","e131","e132","e133","e134","e135","e136","e137","e138","e139","e140","e141","e142","e143","e144","e145","e146","e147","e148","e149","e150","e151","e152","e153","e154","e155","e156","e157","e158","e159","e160","e161","e162","e163","e164","e165","e166","e167","e168","e169","e170","e171","e172","e173","e174","e175","e176","e177","e178","e179","e180","e181","e182","e183","e184","e185","e186","e187","e188","e189","e190","e191","e192","e193","e194","e195","e196","e197","e198","e199","e200","e201","e202","e203","e204","e205","e206","e207","e208","e209","e210","e211","e212","e213","e214","e215","e216","e217","e218","e219","e220","e221","e222","e223","e224","e225","e226","e227","e228","e229","e230","e231","e232","e233","e234","e235","e236","e237","e238","e239","e240","e241","e242","e243","e244","e245","e246","e247","e248","e249","e250","e251","e252","e253","e254","e255","e256"]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_048", name: "a2a_send_message_extensions_non_array_invalid", body: r#"{"jsonrpc":"2.0","id":30034,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"extensions":"x"}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_049", name: "a2a_send_message_extensions_element_null_invalid", body: r#"{"jsonrpc":"2.0","id":30035,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"extensions":[null]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_050", name: "a2a_send_message_extensions_missing_ok", body: r#"{"jsonrpc":"2.0","id":30036,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_051", name: "a2a_send_message_reference_task_ids_count_10_ok", body: r#"{"jsonrpc":"2.0","id":30037,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"referenceTaskIds":["r0","r1","r2","r3","r4","r5","r6","r7","r8","r9"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_052", name: "a2a_send_message_reference_task_ids_count_1_ok", body: r#"{"jsonrpc":"2.0","id":30038,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"referenceTaskIds":["r0"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_053", name: "a2a_send_message_reference_task_ids_count_256_ok", body: r#"{"jsonrpc":"2.0","id":30039,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"referenceTaskIds":["r0","r1","r2","r3","r4","r5","r6","r7","r8","r9","r10","r11","r12","r13","r14","r15","r16","r17","r18","r19","r20","r21","r22","r23","r24","r25","r26","r27","r28","r29","r30","r31","r32","r33","r34","r35","r36","r37","r38","r39","r40","r41","r42","r43","r44","r45","r46","r47","r48","r49","r50","r51","r52","r53","r54","r55","r56","r57","r58","r59","r60","r61","r62","r63","r64","r65","r66","r67","r68","r69","r70","r71","r72","r73","r74","r75","r76","r77","r78","r79","r80","r81","r82","r83","r84","r85","r86","r87","r88","r89","r90","r91","r92","r93","r94","r95","r96","r97","r98","r99","r100","r101","r102","r103","r104","r105","r106","r107","r108","r109","r110","r111","r112","r113","r114","r115","r116","r117","r118","r119","r120","r121","r122","r123","r124","r125","r126","r127","r128","r129","r130","r131","r132","r133","r134","r135","r136","r137","r138","r139","r140","r141","r142","r143","r144","r145","r146","r147","r148","r149","r150","r151","r152","r153","r154","r155","r156","r157","r158","r159","r160","r161","r162","r163","r164","r165","r166","r167","r168","r169","r170","r171","r172","r173","r174","r175","r176","r177","r178","r179","r180","r181","r182","r183","r184","r185","r186","r187","r188","r189","r190","r191","r192","r193","r194","r195","r196","r197","r198","r199","r200","r201","r202","r203","r204","r205","r206","r207","r208","r209","r210","r211","r212","r213","r214","r215","r216","r217","r218","r219","r220","r221","r222","r223","r224","r225","r226","r227","r228","r229","r230","r231","r232","r233","r234","r235","r236","r237","r238","r239","r240","r241","r242","r243","r244","r245","r246","r247","r248","r249","r250","r251","r252","r253","r254","r255"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_056", name: "a2a_send_message_reference_task_ids_257_invalid", body: r#"{"jsonrpc":"2.0","id":30042,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"referenceTaskIds":["r0","r1","r2","r3","r4","r5","r6","r7","r8","r9","r10","r11","r12","r13","r14","r15","r16","r17","r18","r19","r20","r21","r22","r23","r24","r25","r26","r27","r28","r29","r30","r31","r32","r33","r34","r35","r36","r37","r38","r39","r40","r41","r42","r43","r44","r45","r46","r47","r48","r49","r50","r51","r52","r53","r54","r55","r56","r57","r58","r59","r60","r61","r62","r63","r64","r65","r66","r67","r68","r69","r70","r71","r72","r73","r74","r75","r76","r77","r78","r79","r80","r81","r82","r83","r84","r85","r86","r87","r88","r89","r90","r91","r92","r93","r94","r95","r96","r97","r98","r99","r100","r101","r102","r103","r104","r105","r106","r107","r108","r109","r110","r111","r112","r113","r114","r115","r116","r117","r118","r119","r120","r121","r122","r123","r124","r125","r126","r127","r128","r129","r130","r131","r132","r133","r134","r135","r136","r137","r138","r139","r140","r141","r142","r143","r144","r145","r146","r147","r148","r149","r150","r151","r152","r153","r154","r155","r156","r157","r158","r159","r160","r161","r162","r163","r164","r165","r166","r167","r168","r169","r170","r171","r172","r173","r174","r175","r176","r177","r178","r179","r180","r181","r182","r183","r184","r185","r186","r187","r188","r189","r190","r191","r192","r193","r194","r195","r196","r197","r198","r199","r200","r201","r202","r203","r204","r205","r206","r207","r208","r209","r210","r211","r212","r213","r214","r215","r216","r217","r218","r219","r220","r221","r222","r223","r224","r225","r226","r227","r228","r229","r230","r231","r232","r233","r234","r235","r236","r237","r238","r239","r240","r241","r242","r243","r244","r245","r246","r247","r248","r249","r250","r251","r252","r253","r254","r255","r256"]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_057", name: "a2a_send_message_reference_task_ids_non_array_invalid", body: r#"{"jsonrpc":"2.0","id":30043,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"referenceTaskIds":"x"}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_058", name: "a2a_send_message_reference_task_ids_element_null_invalid", body: r#"{"jsonrpc":"2.0","id":30044,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"referenceTaskIds":[null]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_059", name: "a2a_send_message_reference_task_ids_missing_ok", body: r#"{"jsonrpc":"2.0","id":30045,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_007_060", name: "a2a_send_message_task_context_mismatch_error", body: r#"{"jsonrpc":"2.0","id":30061,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"known-task-1","contextId":"wrong-context"}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_001", name: "a2a_send_message_configuration_ok", body: r#"{"jsonrpc":"2.0","id":1052,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":["text/plain"],"historyLength":10,"returnImmediately":false}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_002", name: "a2a_send_message_accepted_output_modes_ok", body: r#"{"jsonrpc":"2.0","id":1054,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":["text/plain"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_003", name: "a2a_send_message_history_length_ok", body: r#"{"jsonrpc":"2.0","id":1057,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":10}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_004", name: "a2a_send_message_return_immediately_ok", body: r#"{"jsonrpc":"2.0","id":1059,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"returnImmediately":true}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_005", name: "a2a_send_message_history_length_negative_ok", body: r#"{"jsonrpc":"2.0","id":20008,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":-100}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_006", name: "a2a_send_message_history_length_zero_ok", body: r#"{"jsonrpc":"2.0","id":20008,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":0}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_007", name: "a2a_send_message_history_length_positive_ok", body: r#"{"jsonrpc":"2.0","id":20008,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":99}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_008", name: "a2a_send_message_history_length_min_boundary", body: r#"{"jsonrpc":"2.0","id":20009,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":-2147483648}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_009", name: "a2a_send_message_history_length_max_boundary", body: r#"{"jsonrpc":"2.0","id":20009,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":2147483647}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_010", name: "a2a_send_message_configuration_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1053,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":[]}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_011", name: "a2a_send_message_accepted_output_modes_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1055,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":"x"}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_012", name: "a2a_send_message_push_config_business_error", body: r#"{"jsonrpc":"2.0","id":1056,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"taskPushNotificationConfig":{"url":"https://example.com/hook"}}}}"#, expect: Expect::Rpc { code: -32003, contains: "push notification not supported", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_013", name: "a2a_send_message_history_length_float_parse_error", body: r#"{"jsonrpc":"2.0","id":1058,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":1.5}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_014", name: "a2a_send_message_return_immediately_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1060,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"returnImmediately":"true"}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_015", name: "a2a_send_message_history_length_min_minus_1_parse_error", body: r#"{"jsonrpc":"2.0","id":20010,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":-2147483649}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_016", name: "a2a_send_message_history_length_max_plus_1_parse_error", body: r#"{"jsonrpc":"2.0","id":20010,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":2147483648}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_017", name: "a2a_send_message_history_length_string_parse_error", body: r#"{"jsonrpc":"2.0","id":20010,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":"10"}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_018", name: "a2a_send_message_history_length_bool_parse_error", body: r#"{"jsonrpc":"2.0","id":20010,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":true}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_001", name: "a2a_send_message_params_metadata_ok", body: r#"{"jsonrpc":"2.0","id":1061,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":{"traceId":"t-1"}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_002", name: "a2a_send_message_tenant_ok", body: r#"{"jsonrpc":"2.0","id":1063,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":"tenant-a"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_003", name: "a2a_send_message_params_metadata_keys_3_ok", body: r#"{"jsonrpc":"2.0","id":20013,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":{"k0":0,"k1":1,"k2":2}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_004", name: "a2a_send_message_params_metadata_keys_10_ok", body: r#"{"jsonrpc":"2.0","id":20013,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":{"k0":0,"k1":1,"k2":2,"k3":3,"k4":4,"k5":5,"k6":6,"k7":7,"k8":8,"k9":9}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_005", name: "a2a_send_message_tenant_3_chars_ok", body: r#"{"jsonrpc":"2.0","id":20014,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":"abc"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_006", name: "a2a_send_message_tenant_10_chars_ok", body: r#"{"jsonrpc":"2.0","id":20014,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":"abcdefghij"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_007", name: "a2a_send_message_tenant_alnum_ok", body: r#"{"jsonrpc":"2.0","id":20014,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":"a12b"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_008", name: "a2a_send_message_tenant_special_ok", body: r#"{"jsonrpc":"2.0","id":20014,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":"aa@#12"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_010", name: "a2a_send_message_params_metadata_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1062,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":[]}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_011", name: "a2a_send_message_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":1064,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_019", name: "a2a_send_message_accepted_output_modes_count_257_invalid_params", body: r#"{"jsonrpc":"2.0","id":20016,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":["m0","m1","m2","m3","m4","m5","m6","m7","m8","m9","m10","m11","m12","m13","m14","m15","m16","m17","m18","m19","m20","m21","m22","m23","m24","m25","m26","m27","m28","m29","m30","m31","m32","m33","m34","m35","m36","m37","m38","m39","m40","m41","m42","m43","m44","m45","m46","m47","m48","m49","m50","m51","m52","m53","m54","m55","m56","m57","m58","m59","m60","m61","m62","m63","m64","m65","m66","m67","m68","m69","m70","m71","m72","m73","m74","m75","m76","m77","m78","m79","m80","m81","m82","m83","m84","m85","m86","m87","m88","m89","m90","m91","m92","m93","m94","m95","m96","m97","m98","m99","m100","m101","m102","m103","m104","m105","m106","m107","m108","m109","m110","m111","m112","m113","m114","m115","m116","m117","m118","m119","m120","m121","m122","m123","m124","m125","m126","m127","m128","m129","m130","m131","m132","m133","m134","m135","m136","m137","m138","m139","m140","m141","m142","m143","m144","m145","m146","m147","m148","m149","m150","m151","m152","m153","m154","m155","m156","m157","m158","m159","m160","m161","m162","m163","m164","m165","m166","m167","m168","m169","m170","m171","m172","m173","m174","m175","m176","m177","m178","m179","m180","m181","m182","m183","m184","m185","m186","m187","m188","m189","m190","m191","m192","m193","m194","m195","m196","m197","m198","m199","m200","m201","m202","m203","m204","m205","m206","m207","m208","m209","m210","m211","m212","m213","m214","m215","m216","m217","m218","m219","m220","m221","m222","m223","m224","m225","m226","m227","m228","m229","m230","m231","m232","m233","m234","m235","m236","m237","m238","m239","m240","m241","m242","m243","m244","m245","m246","m247","m248","m249","m250","m251","m252","m253","m254","m255","m256"]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_020", name: "a2a_send_message_accepted_output_modes_count_1_ok", body: r#"{"jsonrpc":"2.0","id":30073,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":["m0"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_021", name: "a2a_send_message_accepted_output_modes_count_3_ok", body: r#"{"jsonrpc":"2.0","id":30074,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":["m0","m1","m2"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_022", name: "a2a_send_message_accepted_output_modes_count_10_ok", body: r#"{"jsonrpc":"2.0","id":30075,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":["m0","m1","m2","m3","m4","m5","m6","m7","m8","m9"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_023", name: "a2a_send_message_accepted_output_modes_count_256_ok", body: r#"{"jsonrpc":"2.0","id":30076,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":["m0","m1","m2","m3","m4","m5","m6","m7","m8","m9","m10","m11","m12","m13","m14","m15","m16","m17","m18","m19","m20","m21","m22","m23","m24","m25","m26","m27","m28","m29","m30","m31","m32","m33","m34","m35","m36","m37","m38","m39","m40","m41","m42","m43","m44","m45","m46","m47","m48","m49","m50","m51","m52","m53","m54","m55","m56","m57","m58","m59","m60","m61","m62","m63","m64","m65","m66","m67","m68","m69","m70","m71","m72","m73","m74","m75","m76","m77","m78","m79","m80","m81","m82","m83","m84","m85","m86","m87","m88","m89","m90","m91","m92","m93","m94","m95","m96","m97","m98","m99","m100","m101","m102","m103","m104","m105","m106","m107","m108","m109","m110","m111","m112","m113","m114","m115","m116","m117","m118","m119","m120","m121","m122","m123","m124","m125","m126","m127","m128","m129","m130","m131","m132","m133","m134","m135","m136","m137","m138","m139","m140","m141","m142","m143","m144","m145","m146","m147","m148","m149","m150","m151","m152","m153","m154","m155","m156","m157","m158","m159","m160","m161","m162","m163","m164","m165","m166","m167","m168","m169","m170","m171","m172","m173","m174","m175","m176","m177","m178","m179","m180","m181","m182","m183","m184","m185","m186","m187","m188","m189","m190","m191","m192","m193","m194","m195","m196","m197","m198","m199","m200","m201","m202","m203","m204","m205","m206","m207","m208","m209","m210","m211","m212","m213","m214","m215","m216","m217","m218","m219","m220","m221","m222","m223","m224","m225","m226","m227","m228","m229","m230","m231","m232","m233","m234","m235","m236","m237","m238","m239","m240","m241","m242","m243","m244","m245","m246","m247","m248","m249","m250","m251","m252","m253","m254","m255"]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_026", name: "a2a_send_message_accepted_output_modes_element_type_invalid", body: r#"{"jsonrpc":"2.0","id":30079,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":[1]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_027", name: "a2a_send_message_accepted_output_modes_element_null_invalid", body: r#"{"jsonrpc":"2.0","id":30080,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"acceptedOutputModes":[null]}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_028", name: "a2a_send_message_accepted_output_modes_missing_ok", body: r#"{"jsonrpc":"2.0","id":30081,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_029", name: "a2a_send_message_return_immediately_false_ok", body: r#"{"jsonrpc":"2.0","id":30082,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"returnImmediately":false}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_030", name: "a2a_send_message_return_immediately_number1_invalid", body: r#"{"jsonrpc":"2.0","id":30083,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"returnImmediately":1}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_031", name: "a2a_send_message_return_immediately_number0_invalid", body: r#"{"jsonrpc":"2.0","id":30084,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"returnImmediately":0}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_032", name: "a2a_send_message_return_immediately_null_invalid", body: r#"{"jsonrpc":"2.0","id":30085,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"returnImmediately":null}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_008_033", name: "a2a_send_message_return_immediately_missing_ok", body: r#"{"jsonrpc":"2.0","id":30086,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_012", name: "a2a_send_message_tenant_length_257_invalid_params", body: r#"{"jsonrpc":"2.0","id":20015,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_013", name: "a2a_send_message_tenant_length_1_boundary", body: r#"{"jsonrpc":"2.0","id":30061,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":"a"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_014", name: "a2a_send_message_tenant_length_256_boundary", body: r#"{"jsonrpc":"2.0","id":30062,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_015", name: "a2a_send_message_tenant_null_invalid", body: r#"{"jsonrpc":"2.0","id":30063,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":null}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_016", name: "a2a_send_message_tenant_float_invalid", body: r#"{"jsonrpc":"2.0","id":30064,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":1.5}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_017", name: "a2a_send_message_tenant_bool_invalid", body: r#"{"jsonrpc":"2.0","id":30065,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":true}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_018", name: "a2a_send_message_tenant_array_invalid", body: r#"{"jsonrpc":"2.0","id":30066,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":[]}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_019", name: "a2a_send_message_tenant_object_invalid", body: r#"{"jsonrpc":"2.0","id":30067,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":{}}}"#, expect: Expect::ErrorAny, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_020", name: "a2a_send_message_metadata_keys_256_ok", body: r#"{"jsonrpc":"2.0","id":30068,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":{"k0":0,"k1":1,"k2":2,"k3":3,"k4":4,"k5":5,"k6":6,"k7":7,"k8":8,"k9":9,"k10":10,"k11":11,"k12":12,"k13":13,"k14":14,"k15":15,"k16":16,"k17":17,"k18":18,"k19":19,"k20":20,"k21":21,"k22":22,"k23":23,"k24":24,"k25":25,"k26":26,"k27":27,"k28":28,"k29":29,"k30":30,"k31":31,"k32":32,"k33":33,"k34":34,"k35":35,"k36":36,"k37":37,"k38":38,"k39":39,"k40":40,"k41":41,"k42":42,"k43":43,"k44":44,"k45":45,"k46":46,"k47":47,"k48":48,"k49":49,"k50":50,"k51":51,"k52":52,"k53":53,"k54":54,"k55":55,"k56":56,"k57":57,"k58":58,"k59":59,"k60":60,"k61":61,"k62":62,"k63":63,"k64":64,"k65":65,"k66":66,"k67":67,"k68":68,"k69":69,"k70":70,"k71":71,"k72":72,"k73":73,"k74":74,"k75":75,"k76":76,"k77":77,"k78":78,"k79":79,"k80":80,"k81":81,"k82":82,"k83":83,"k84":84,"k85":85,"k86":86,"k87":87,"k88":88,"k89":89,"k90":90,"k91":91,"k92":92,"k93":93,"k94":94,"k95":95,"k96":96,"k97":97,"k98":98,"k99":99,"k100":100,"k101":101,"k102":102,"k103":103,"k104":104,"k105":105,"k106":106,"k107":107,"k108":108,"k109":109,"k110":110,"k111":111,"k112":112,"k113":113,"k114":114,"k115":115,"k116":116,"k117":117,"k118":118,"k119":119,"k120":120,"k121":121,"k122":122,"k123":123,"k124":124,"k125":125,"k126":126,"k127":127,"k128":128,"k129":129,"k130":130,"k131":131,"k132":132,"k133":133,"k134":134,"k135":135,"k136":136,"k137":137,"k138":138,"k139":139,"k140":140,"k141":141,"k142":142,"k143":143,"k144":144,"k145":145,"k146":146,"k147":147,"k148":148,"k149":149,"k150":150,"k151":151,"k152":152,"k153":153,"k154":154,"k155":155,"k156":156,"k157":157,"k158":158,"k159":159,"k160":160,"k161":161,"k162":162,"k163":163,"k164":164,"k165":165,"k166":166,"k167":167,"k168":168,"k169":169,"k170":170,"k171":171,"k172":172,"k173":173,"k174":174,"k175":175,"k176":176,"k177":177,"k178":178,"k179":179,"k180":180,"k181":181,"k182":182,"k183":183,"k184":184,"k185":185,"k186":186,"k187":187,"k188":188,"k189":189,"k190":190,"k191":191,"k192":192,"k193":193,"k194":194,"k195":195,"k196":196,"k197":197,"k198":198,"k199":199,"k200":200,"k201":201,"k202":202,"k203":203,"k204":204,"k205":205,"k206":206,"k207":207,"k208":208,"k209":209,"k210":210,"k211":211,"k212":212,"k213":213,"k214":214,"k215":215,"k216":216,"k217":217,"k218":218,"k219":219,"k220":220,"k221":221,"k222":222,"k223":223,"k224":224,"k225":225,"k226":226,"k227":227,"k228":228,"k229":229,"k230":230,"k231":231,"k232":232,"k233":233,"k234":234,"k235":235,"k236":236,"k237":237,"k238":238,"k239":239,"k240":240,"k241":241,"k242":242,"k243":243,"k244":244,"k245":245,"k246":246,"k247":247,"k248":248,"k249":249,"k250":250,"k251":251,"k252":252,"k253":253,"k254":254,"k255":255}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_023", name: "a2a_send_message_metadata_value_array_ok", body: r#"{"jsonrpc":"2.0","id":30071,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"metadata":{"k":[]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_009_024", name: "a2a_send_message_metadata_missing_ok", body: r#"{"jsonrpc":"2.0","id":30072,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_010_001", name: "a2a_send_message_envelope_unknown_field_ok", body: r#"{"jsonrpc":"2.0","id":1065,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}},"bogus":1}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_010_002", name: "a2a_send_message_duplicate_message_id_ok", body: r#"{"jsonrpc":"2.0","id":1070,"method":"SendMessage","params":{"message":{"messageId":"p1","messageId":"p2","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTaskRaw, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_010_003", name: "a2a_send_message_snake_case_fields_ok", body: r#"{"jsonrpc":"2.0","id":1071,"method":"SendMessage","params":{"message":{"message_id":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_010_004", name: "a2a_send_message_params_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":1066,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_010_005", name: "a2a_send_message_message_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":1067,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"bogus":1}}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_010_006", name: "a2a_send_message_part_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":1068,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi","bogus":1}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_010_007", name: "a2a_send_message_configuration_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":1069,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"bogus":1}}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_011_001", name: "a2a_send_message_error_structure_parse_error", body: r#"{"jsonrpc":"2.0","id":1072,"method":"SendMessage","params":{"message":{"messageId":123,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "PARSE_ERROR", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_011_002", name: "a2a_send_message_invalid_jsonrpc_invalid_request", body: r#"{"jsonrpc":"1.0","id":1073,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32600, contains: "invalid jsonrpc version", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_011_003", name: "a2a_send_message_unknown_method_method_not_found", body: r#"{"jsonrpc":"2.0","id":1074,"method":"message/send","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_011_004", name: "a2a_send_message_id_echo_string_ok", body: r#"{"jsonrpc":"2.0","id":"abc","method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkIdEcho, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_011_005", name: "a2a_send_message_id_echo_integer_ok", body: r#"{"jsonrpc":"2.0","id":42,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkIdEcho, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_003_016", name: "a2a_send_message_message_id_float_parse_error", body: r#"{"jsonrpc":"2.0","id":20017,"method":"SendMessage","params":{"message":{"messageId":1.5,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_001", name: "a2a_send_message_message_id_length_256_boundary", body: r#"{"jsonrpc":"2.0","id":1077,"method":"SendMessage","params":{"message":{"messageId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_003", name: "a2a_send_message_text_length_256_boundary", body: r#"{"jsonrpc":"2.0","id":1079,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_005", name: "a2a_send_message_parts_count_10_boundary", body: r#"{"jsonrpc":"2.0","id":1081,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"p0"},{"text":"p1"},{"text":"p2"},{"text":"p3"},{"text":"p4"},{"text":"p5"},{"text":"p6"},{"text":"p7"},{"text":"p8"},{"text":"p9"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_006", name: "a2a_send_message_history_length_int32_max_boundary", body: r#"{"jsonrpc":"2.0","id":1082,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":2147483647}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_007", name: "a2a_send_message_parts_count_3_ok", body: r#"{"jsonrpc":"2.0","id":20011,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"p0"},{"text":"p1"},{"text":"p2"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_008", name: "a2a_send_message_parts_count_10_ok", body: r#"{"jsonrpc":"2.0","id":20011,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"p0"},{"text":"p1"},{"text":"p2"},{"text":"p3"},{"text":"p4"},{"text":"p5"},{"text":"p6"},{"text":"p7"},{"text":"p8"},{"text":"p9"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_009", name: "a2a_send_message_parts_count_256_ok", body: r#"{"jsonrpc":"2.0","id":20011,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"p0"},{"text":"p1"},{"text":"p2"},{"text":"p3"},{"text":"p4"},{"text":"p5"},{"text":"p6"},{"text":"p7"},{"text":"p8"},{"text":"p9"},{"text":"p10"},{"text":"p11"},{"text":"p12"},{"text":"p13"},{"text":"p14"},{"text":"p15"},{"text":"p16"},{"text":"p17"},{"text":"p18"},{"text":"p19"},{"text":"p20"},{"text":"p21"},{"text":"p22"},{"text":"p23"},{"text":"p24"},{"text":"p25"},{"text":"p26"},{"text":"p27"},{"text":"p28"},{"text":"p29"},{"text":"p30"},{"text":"p31"},{"text":"p32"},{"text":"p33"},{"text":"p34"},{"text":"p35"},{"text":"p36"},{"text":"p37"},{"text":"p38"},{"text":"p39"},{"text":"p40"},{"text":"p41"},{"text":"p42"},{"text":"p43"},{"text":"p44"},{"text":"p45"},{"text":"p46"},{"text":"p47"},{"text":"p48"},{"text":"p49"},{"text":"p50"},{"text":"p51"},{"text":"p52"},{"text":"p53"},{"text":"p54"},{"text":"p55"},{"text":"p56"},{"text":"p57"},{"text":"p58"},{"text":"p59"},{"text":"p60"},{"text":"p61"},{"text":"p62"},{"text":"p63"},{"text":"p64"},{"text":"p65"},{"text":"p66"},{"text":"p67"},{"text":"p68"},{"text":"p69"},{"text":"p70"},{"text":"p71"},{"text":"p72"},{"text":"p73"},{"text":"p74"},{"text":"p75"},{"text":"p76"},{"text":"p77"},{"text":"p78"},{"text":"p79"},{"text":"p80"},{"text":"p81"},{"text":"p82"},{"text":"p83"},{"text":"p84"},{"text":"p85"},{"text":"p86"},{"text":"p87"},{"text":"p88"},{"text":"p89"},{"text":"p90"},{"text":"p91"},{"text":"p92"},{"text":"p93"},{"text":"p94"},{"text":"p95"},{"text":"p96"},{"text":"p97"},{"text":"p98"},{"text":"p99"},{"text":"p100"},{"text":"p101"},{"text":"p102"},{"text":"p103"},{"text":"p104"},{"text":"p105"},{"text":"p106"},{"text":"p107"},{"text":"p108"},{"text":"p109"},{"text":"p110"},{"text":"p111"},{"text":"p112"},{"text":"p113"},{"text":"p114"},{"text":"p115"},{"text":"p116"},{"text":"p117"},{"text":"p118"},{"text":"p119"},{"text":"p120"},{"text":"p121"},{"text":"p122"},{"text":"p123"},{"text":"p124"},{"text":"p125"},{"text":"p126"},{"text":"p127"},{"text":"p128"},{"text":"p129"},{"text":"p130"},{"text":"p131"},{"text":"p132"},{"text":"p133"},{"text":"p134"},{"text":"p135"},{"text":"p136"},{"text":"p137"},{"text":"p138"},{"text":"p139"},{"text":"p140"},{"text":"p141"},{"text":"p142"},{"text":"p143"},{"text":"p144"},{"text":"p145"},{"text":"p146"},{"text":"p147"},{"text":"p148"},{"text":"p149"},{"text":"p150"},{"text":"p151"},{"text":"p152"},{"text":"p153"},{"text":"p154"},{"text":"p155"},{"text":"p156"},{"text":"p157"},{"text":"p158"},{"text":"p159"},{"text":"p160"},{"text":"p161"},{"text":"p162"},{"text":"p163"},{"text":"p164"},{"text":"p165"},{"text":"p166"},{"text":"p167"},{"text":"p168"},{"text":"p169"},{"text":"p170"},{"text":"p171"},{"text":"p172"},{"text":"p173"},{"text":"p174"},{"text":"p175"},{"text":"p176"},{"text":"p177"},{"text":"p178"},{"text":"p179"},{"text":"p180"},{"text":"p181"},{"text":"p182"},{"text":"p183"},{"text":"p184"},{"text":"p185"},{"text":"p186"},{"text":"p187"},{"text":"p188"},{"text":"p189"},{"text":"p190"},{"text":"p191"},{"text":"p192"},{"text":"p193"},{"text":"p194"},{"text":"p195"},{"text":"p196"},{"text":"p197"},{"text":"p198"},{"text":"p199"},{"text":"p200"},{"text":"p201"},{"text":"p202"},{"text":"p203"},{"text":"p204"},{"text":"p205"},{"text":"p206"},{"text":"p207"},{"text":"p208"},{"text":"p209"},{"text":"p210"},{"text":"p211"},{"text":"p212"},{"text":"p213"},{"text":"p214"},{"text":"p215"},{"text":"p216"},{"text":"p217"},{"text":"p218"},{"text":"p219"},{"text":"p220"},{"text":"p221"},{"text":"p222"},{"text":"p223"},{"text":"p224"},{"text":"p225"},{"text":"p226"},{"text":"p227"},{"text":"p228"},{"text":"p229"},{"text":"p230"},{"text":"p231"},{"text":"p232"},{"text":"p233"},{"text":"p234"},{"text":"p235"},{"text":"p236"},{"text":"p237"},{"text":"p238"},{"text":"p239"},{"text":"p240"},{"text":"p241"},{"text":"p242"},{"text":"p243"},{"text":"p244"},{"text":"p245"},{"text":"p246"},{"text":"p247"},{"text":"p248"},{"text":"p249"},{"text":"p250"},{"text":"p251"},{"text":"p252"},{"text":"p253"},{"text":"p254"},{"text":"p255"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_011", name: "a2a_send_message_text_length_257_boundary", body: r#"{"jsonrpc":"2.0","id":20013,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_012", name: "a2a_send_message_parts_count_1_boundary", body: r#"{"jsonrpc":"2.0","id":20014,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkTask, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_012_013", name: "a2a_send_message_parts_count_257_boundary", body: r#"{"jsonrpc":"2.0","id":20015,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"p0"},{"text":"p1"},{"text":"p2"},{"text":"p3"},{"text":"p4"},{"text":"p5"},{"text":"p6"},{"text":"p7"},{"text":"p8"},{"text":"p9"},{"text":"p10"},{"text":"p11"},{"text":"p12"},{"text":"p13"},{"text":"p14"},{"text":"p15"},{"text":"p16"},{"text":"p17"},{"text":"p18"},{"text":"p19"},{"text":"p20"},{"text":"p21"},{"text":"p22"},{"text":"p23"},{"text":"p24"},{"text":"p25"},{"text":"p26"},{"text":"p27"},{"text":"p28"},{"text":"p29"},{"text":"p30"},{"text":"p31"},{"text":"p32"},{"text":"p33"},{"text":"p34"},{"text":"p35"},{"text":"p36"},{"text":"p37"},{"text":"p38"},{"text":"p39"},{"text":"p40"},{"text":"p41"},{"text":"p42"},{"text":"p43"},{"text":"p44"},{"text":"p45"},{"text":"p46"},{"text":"p47"},{"text":"p48"},{"text":"p49"},{"text":"p50"},{"text":"p51"},{"text":"p52"},{"text":"p53"},{"text":"p54"},{"text":"p55"},{"text":"p56"},{"text":"p57"},{"text":"p58"},{"text":"p59"},{"text":"p60"},{"text":"p61"},{"text":"p62"},{"text":"p63"},{"text":"p64"},{"text":"p65"},{"text":"p66"},{"text":"p67"},{"text":"p68"},{"text":"p69"},{"text":"p70"},{"text":"p71"},{"text":"p72"},{"text":"p73"},{"text":"p74"},{"text":"p75"},{"text":"p76"},{"text":"p77"},{"text":"p78"},{"text":"p79"},{"text":"p80"},{"text":"p81"},{"text":"p82"},{"text":"p83"},{"text":"p84"},{"text":"p85"},{"text":"p86"},{"text":"p87"},{"text":"p88"},{"text":"p89"},{"text":"p90"},{"text":"p91"},{"text":"p92"},{"text":"p93"},{"text":"p94"},{"text":"p95"},{"text":"p96"},{"text":"p97"},{"text":"p98"},{"text":"p99"},{"text":"p100"},{"text":"p101"},{"text":"p102"},{"text":"p103"},{"text":"p104"},{"text":"p105"},{"text":"p106"},{"text":"p107"},{"text":"p108"},{"text":"p109"},{"text":"p110"},{"text":"p111"},{"text":"p112"},{"text":"p113"},{"text":"p114"},{"text":"p115"},{"text":"p116"},{"text":"p117"},{"text":"p118"},{"text":"p119"},{"text":"p120"},{"text":"p121"},{"text":"p122"},{"text":"p123"},{"text":"p124"},{"text":"p125"},{"text":"p126"},{"text":"p127"},{"text":"p128"},{"text":"p129"},{"text":"p130"},{"text":"p131"},{"text":"p132"},{"text":"p133"},{"text":"p134"},{"text":"p135"},{"text":"p136"},{"text":"p137"},{"text":"p138"},{"text":"p139"},{"text":"p140"},{"text":"p141"},{"text":"p142"},{"text":"p143"},{"text":"p144"},{"text":"p145"},{"text":"p146"},{"text":"p147"},{"text":"p148"},{"text":"p149"},{"text":"p150"},{"text":"p151"},{"text":"p152"},{"text":"p153"},{"text":"p154"},{"text":"p155"},{"text":"p156"},{"text":"p157"},{"text":"p158"},{"text":"p159"},{"text":"p160"},{"text":"p161"},{"text":"p162"},{"text":"p163"},{"text":"p164"},{"text":"p165"},{"text":"p166"},{"text":"p167"},{"text":"p168"},{"text":"p169"},{"text":"p170"},{"text":"p171"},{"text":"p172"},{"text":"p173"},{"text":"p174"},{"text":"p175"},{"text":"p176"},{"text":"p177"},{"text":"p178"},{"text":"p179"},{"text":"p180"},{"text":"p181"},{"text":"p182"},{"text":"p183"},{"text":"p184"},{"text":"p185"},{"text":"p186"},{"text":"p187"},{"text":"p188"},{"text":"p189"},{"text":"p190"},{"text":"p191"},{"text":"p192"},{"text":"p193"},{"text":"p194"},{"text":"p195"},{"text":"p196"},{"text":"p197"},{"text":"p198"},{"text":"p199"},{"text":"p200"},{"text":"p201"},{"text":"p202"},{"text":"p203"},{"text":"p204"},{"text":"p205"},{"text":"p206"},{"text":"p207"},{"text":"p208"},{"text":"p209"},{"text":"p210"},{"text":"p211"},{"text":"p212"},{"text":"p213"},{"text":"p214"},{"text":"p215"},{"text":"p216"},{"text":"p217"},{"text":"p218"},{"text":"p219"},{"text":"p220"},{"text":"p221"},{"text":"p222"},{"text":"p223"},{"text":"p224"},{"text":"p225"},{"text":"p226"},{"text":"p227"},{"text":"p228"},{"text":"p229"},{"text":"p230"},{"text":"p231"},{"text":"p232"},{"text":"p233"},{"text":"p234"},{"text":"p235"},{"text":"p236"},{"text":"p237"},{"text":"p238"},{"text":"p239"},{"text":"p240"},{"text":"p241"},{"text":"p242"},{"text":"p243"},{"text":"p244"},{"text":"p245"},{"text":"p246"},{"text":"p247"},{"text":"p248"},{"text":"p249"},{"text":"p250"},{"text":"p251"},{"text":"p252"},{"text":"p253"},{"text":"p254"},{"text":"p255"},{"text":"p256"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

static A2A_02_STREAM_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_001", name: "a2a_stream_minimal_sse", body: r#"{"jsonrpc":"2.0","id":2001,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Sse { single_key: false, id_echo: false, terminal: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_002", name: "a2a_stream_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":2002,"method":"SendStreamingMessage"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_003", name: "a2a_stream_message_missing_invalid_params", body: r#"{"jsonrpc":"2.0","id":2003,"method":"SendStreamingMessage","params":{}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_004", name: "a2a_stream_message_id_null_parse_error", body: r#"{"jsonrpc":"2.0","id":2004,"method":"SendStreamingMessage","params":{"message":{"messageId":null,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_005", name: "a2a_stream_role_empty_parse_error", body: r#"{"jsonrpc":"2.0","id":2005,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown variant", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_006", name: "a2a_stream_parts_empty_invalid_params", body: r#"{"jsonrpc":"2.0","id":2006,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_007", name: "a2a_stream_params_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":2007,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_008", name: "a2a_stream_param_error_not_sse", body: r#"{"jsonrpc":"2.0","id":30002,"method":"SendStreamingMessage","params":{"message":{"messageId":null,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_009", name: "a2a_stream_message_id_missing", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_010", name: "a2a_stream_message_id_empty", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_011", name: "a2a_stream_message_id_int", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":123,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_012", name: "a2a_stream_message_id_bool", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":true,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_013", name: "a2a_stream_message_id_array", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":[],"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_014", name: "a2a_stream_role_unknown", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_015", name: "a2a_stream_role_out_of_range", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":99,"parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_016", name: "a2a_stream_role_float", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":1.5,"parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_017", name: "a2a_stream_role_null", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":null,"parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_018", name: "a2a_stream_parts_empty", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[]}}}"#, expect: Expect::Rpc { code: -32602, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_019", name: "a2a_stream_parts_type", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":""}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_020", name: "a2a_stream_parts_element_type", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[1]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_021", name: "a2a_stream_parts_element_null", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[null]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_022", name: "a2a_stream_text_number", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":123}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_023", name: "a2a_stream_text_object", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":{}}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_024", name: "a2a_stream_context_id_type", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":123}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_025", name: "a2a_stream_history_length_float", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"configuration":{"historyLength":1.5}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_026", name: "a2a_stream_tenant_type", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]},"tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_027", name: "a2a_stream_params_array", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage","params":[]}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_028", name: "a2a_stream_params_missing", body: r#"{"jsonrpc":"2.0","id":30010,"method":"SendStreamingMessage"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_029", name: "a2a_stream_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":2008,"method":"message/stream","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_030", name: "a2a_stream_sse_content_type", body: r#"{"jsonrpc":"2.0","id":30001,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Sse { single_key: false, id_echo: false, terminal: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_031", name: "a2a_stream_sse_first_frame", body: r#"{"jsonrpc":"2.0","id":30001,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Sse { single_key: false, id_echo: false, terminal: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_032", name: "a2a_stream_sse_single_result_key", body: r#"{"jsonrpc":"2.0","id":30001,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Sse { single_key: true, id_echo: false, terminal: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_033", name: "a2a_stream_sse_id_echo", body: r#"{"jsonrpc":"2.0","id":30001,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Sse { single_key: false, id_echo: true, terminal: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_034", name: "a2a_stream_sse_terminal_ends", body: r#"{"jsonrpc":"2.0","id":30001,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Sse { single_key: false, id_echo: false, terminal: true }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_035", name: "a2a_stream_sse_no_accept_header", body: r#"{"jsonrpc":"2.0","id":30001,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Sse { single_key: false, id_echo: false, terminal: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_102_040", name: "a2a_stream_full_fields_combination_ok", body: r#"{"jsonrpc":"2.0","id":20040,"method":"SendStreamingMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}],"contextId":"c-1","metadata":{"k":"v"},"extensions":["https://ext"]},"configuration":{"acceptedOutputModes":["text/plain"],"historyLength":10,"returnImmediately":false},"metadata":{"traceId":"t-1"},"tenant":"tenant-a"}}"#, expect: Expect::Sse { single_key: true, id_echo: false, terminal: false }, timeout_ms: 30000 },
];

static A2A_03_GET_TASK_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_001", name: "a2a_get_task_known_ok", body: r#"{"jsonrpc":"2.0","id":3001,"method":"GetTask","params":{"id":"known-task-1"}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_002", name: "a2a_get_task_history_length_0_ok", body: r#"{"jsonrpc":"2.0","id":30020,"method":"GetTask","params":{"id":"known-task-1","historyLength":0}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_003", name: "a2a_get_task_history_length_100_ok", body: r#"{"jsonrpc":"2.0","id":30020,"method":"GetTask","params":{"id":"known-task-1","historyLength":100}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_004", name: "a2a_get_task_history_length_max_boundary", body: r#"{"jsonrpc":"2.0","id":30020,"method":"GetTask","params":{"id":"known-task-1","historyLength":2147483647}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_005", name: "a2a_get_task_tenant_ok", body: r#"{"jsonrpc":"2.0","id":30020,"method":"GetTask","params":{"id":"known-task-1","tenant":"tenant-a"}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_006", name: "a2a_get_task_id_missing_task_not_found", body: r#"{"jsonrpc":"2.0","id":3002,"method":"GetTask","params":{}}"#, expect: Expect::Rpc { code: -32001, contains: "task not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_007", name: "a2a_get_task_id_empty_task_not_found", body: r#"{"jsonrpc":"2.0","id":3003,"method":"GetTask","params":{"id":""}}"#, expect: Expect::Rpc { code: -32001, contains: "task not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_008", name: "a2a_get_task_id_null_parse_error", body: r#"{"jsonrpc":"2.0","id":3004,"method":"GetTask","params":{"id":null}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_009", name: "a2a_get_task_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":3005,"method":"GetTask","params":{"id":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_010", name: "a2a_get_task_history_length_float_parse_error", body: r#"{"jsonrpc":"2.0","id":3006,"method":"GetTask","params":{"id":"known-task-1","historyLength":1.5}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_011", name: "a2a_get_task_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":3007,"method":"GetTask","params":{"id":"known-task-1","tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_012", name: "a2a_get_task_params_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":3008,"method":"GetTask","params":{"id":"known-task-1","bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_013", name: "a2a_get_task_tenant_null_parse_error", body: r#"{"jsonrpc":"2.0","id":30020,"method":"GetTask","params":{"id":"known-task-1","tenant":null}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_014", name: "a2a_get_task_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":30020,"method":"GetTask"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_015", name: "a2a_get_task_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":3009,"method":"tasks/get","params":{"id":"known-task-1"}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_103_016", name: "a2a_get_task_id_history_tenant_combination_ok", body: r#"{"jsonrpc":"2.0","id":30062,"method":"GetTask","params":{"id":"known-task-1","historyLength":10,"tenant":"tenant-a"}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
];

static A2A_04_LIST_TASKS_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_001", name: "a2a_list_tasks_empty_ok", body: r#"{"jsonrpc":"2.0","id":4001,"method":"ListTasks","params":{}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_002", name: "a2a_list_tasks_page_size_1_ok", body: r#"{"jsonrpc":"2.0","id":4002,"method":"ListTasks","params":{"pageSize":1}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_003", name: "a2a_list_tasks_context_filter_ok", body: r#"{"jsonrpc":"2.0","id":4006,"method":"ListTasks","params":{"contextId":"ctx-x"}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_004", name: "a2a_list_tasks_status_full_enum_ok", body: r#"{"jsonrpc":"2.0","id":4007,"method":"ListTasks","params":{"status":"TASK_STATE_COMPLETED"}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_005", name: "a2a_list_tasks_status_timestamp_ok", body: r#"{"jsonrpc":"2.0","id":4009,"method":"ListTasks","params":{"statusTimestampAfter":"2026-01-01T00:00:00Z"}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_006", name: "a2a_list_tasks_include_artifacts_ok", body: r#"{"jsonrpc":"2.0","id":4010,"method":"ListTasks","params":{"includeArtifacts":true}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_007", name: "a2a_list_tasks_page_size_max_ok", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"pageSize":2147483647}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_008", name: "a2a_list_tasks_context_id_empty_ok", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"contextId":""}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_009", name: "a2a_list_tasks_status_failed_ok", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"status":"TASK_STATE_FAILED"}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_010", name: "a2a_list_tasks_page_size_0_default_ok", body: r#"{"jsonrpc":"2.0","id":4003,"method":"ListTasks","params":{"pageSize":0}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_011", name: "a2a_list_tasks_page_size_negative_default_ok", body: r#"{"jsonrpc":"2.0","id":4004,"method":"ListTasks","params":{"pageSize":-1}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_012", name: "a2a_list_tasks_page_token_non_numeric_ok", body: r#"{"jsonrpc":"2.0","id":4005,"method":"ListTasks","params":{"pageToken":"abc"}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_013", name: "a2a_list_tasks_status_short_enum_parse_error", body: r#"{"jsonrpc":"2.0","id":4008,"method":"ListTasks","params":{"status":"COMPLETED"}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown variant", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_014", name: "a2a_list_tasks_params_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":4011,"method":"ListTasks","params":{"bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_015", name: "a2a_list_tasks_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":4012,"method":"ListTasks"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_016", name: "a2a_list_tasks_page_size_max_plus_1_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"pageSize":2147483648}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_017", name: "a2a_list_tasks_page_size_string_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"pageSize":"10"}}"#, expect: Expect::OkAny { fields: &[], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_018", name: "a2a_list_tasks_page_token_number_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"pageToken":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_019", name: "a2a_list_tasks_context_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"contextId":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_020", name: "a2a_list_tasks_status_null_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"status":null}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_021", name: "a2a_list_tasks_status_timestamp_invalid_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"statusTimestampAfter":"not-a-date"}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_022", name: "a2a_list_tasks_include_artifacts_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"includeArtifacts":"true"}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_023", name: "a2a_list_tasks_history_length_float_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"historyLength":1.5}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_024", name: "a2a_list_tasks_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30030,"method":"ListTasks","params":{"tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_025", name: "a2a_list_tasks_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":4013,"method":"tasks/list","params":{}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_104_026", name: "a2a_list_tasks_multi_filter_combination_ok", body: r#"{"jsonrpc":"2.0","id":30063,"method":"ListTasks","params":{"contextId":"ctx-x","status":"TASK_STATE_COMPLETED","pageSize":1,"pageToken":"0","historyLength":10,"includeArtifacts":true,"tenant":"tenant-a"}}"#, expect: Expect::OkAny { fields: &["pageSize"], uid: "" }, timeout_ms: 3000 },
];

static A2A_06_CREATE_PUSH_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_001", name: "a2a_create_push_config_ok", body: r#"{"jsonrpc":"2.0","id":6001,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook"}}"#, expect: Expect::OkAny { fields: &["id", "url", "taskId"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_002", name: "a2a_create_push_config_id_ok", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","id":"cfg-1"}}"#, expect: Expect::OkAny { fields: &["id", "url", "taskId"], uid: "cfg-1" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_003", name: "a2a_create_push_config_token_ok", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","token":"t-1"}}"#, expect: Expect::OkAny { fields: &["id", "url", "taskId"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_004", name: "a2a_create_push_config_auth_ok", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","authentication":{"scheme":"Bearer","credentials":"token"}}}"#, expect: Expect::OkAny { fields: &["id", "url", "taskId"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_005", name: "a2a_create_push_config_tenant_ok", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","tenant":"tenant-a"}}"#, expect: Expect::OkAny { fields: &["id", "url", "taskId"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_009", name: "a2a_create_push_config_url_type_parse_error", body: r#"{"jsonrpc":"2.0","id":6005,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_010", name: "a2a_create_push_config_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":6006,"method":"CreateTaskPushNotificationConfig","params":{"config":{"url":"https://example.com/hook"},"taskId":"known-task-1"}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_011", name: "a2a_create_push_config_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":6007,"method":"CreateTaskPushNotificationConfig"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_013", name: "a2a_create_push_config_auth_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","authentication":[]}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_014", name: "a2a_create_push_config_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_017", name: "a2a_create_push_config_task_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":123,"url":"https://example.com/hook"}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_018", name: "a2a_create_push_config_params_array_parse_error", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":[]}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_019", name: "a2a_create_push_config_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":6008,"method":"tasks/pushNotificationConfig/set","params":{}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_020", name: "a2a_create_push_config_full_fields_combination_ok", body: r#"{"jsonrpc":"2.0","id":30065,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","id":"cfg-combo-1","token":"t-1","authentication":{"scheme":"Bearer","credentials":"token"}}}"#, expect: Expect::OkAny { fields: &["id", "url", "taskId"], uid: "cfg-combo-1" }, timeout_ms: 3000 },
];

static A2A_06_CREATE_PUSH_NO_STORE_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_006", name: "a2a_create_push_config_url_missing_push_not_supported", body: r#"{"jsonrpc":"2.0","id":6002,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_007", name: "a2a_create_push_config_url_empty_push_not_supported", body: r#"{"jsonrpc":"2.0","id":6003,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":""}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_008", name: "a2a_create_push_config_task_id_missing_push_not_supported", body: r#"{"jsonrpc":"2.0","id":6004,"method":"CreateTaskPushNotificationConfig","params":{"url":"https://example.com/hook"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_012", name: "a2a_create_push_config_auth_scheme_missing_push_not_supported", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","authentication":{"credentials":"token"}}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_015", name: "a2a_create_push_config_url_not_a_url_push_not_supported", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"not-a-url"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_106_016", name: "a2a_create_push_config_url_short_push_not_supported", body: r#"{"jsonrpc":"2.0","id":30050,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"abc"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

static A2A_07_GET_PUSH_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_001", name: "a2a_get_push_config_ok", body: r#"{"jsonrpc":"2.0","id":7001,"method":"GetTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":"config-1"}}"#, expect: Expect::OkAny { fields: &["id", "url", "taskId"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_002", name: "a2a_get_push_config_tenant_ok", body: r#"{"jsonrpc":"2.0","id":30060,"method":"GetTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":"config-1","tenant":"tenant-a"}}"#, expect: Expect::OkAny { fields: &["id", "url", "taskId"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_005", name: "a2a_get_push_config_id_null_parse_error", body: r#"{"jsonrpc":"2.0","id":7004,"method":"GetTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":null}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_006", name: "a2a_get_push_config_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":7005,"method":"GetTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":"config-1","bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_008", name: "a2a_get_push_config_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30060,"method":"GetTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_009", name: "a2a_get_push_config_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30060,"method":"GetTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":"config-1","tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_010", name: "a2a_get_push_config_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":30060,"method":"GetTaskPushNotificationConfig"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_011", name: "a2a_get_push_config_params_array_parse_error", body: r#"{"jsonrpc":"2.0","id":30060,"method":"GetTaskPushNotificationConfig","params":[]}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_012", name: "a2a_get_push_config_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":7006,"method":"tasks/pushNotificationConfig/get","params":{"taskId":"known-task-1","id":"config-1"}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

static A2A_07_GET_PUSH_NO_STORE_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_003", name: "a2a_get_push_config_task_id_missing_push_not_supported", body: r#"{"jsonrpc":"2.0","id":7002,"method":"GetTaskPushNotificationConfig","params":{"id":"config-1"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_004", name: "a2a_get_push_config_id_missing_push_not_supported", body: r#"{"jsonrpc":"2.0","id":7003,"method":"GetTaskPushNotificationConfig","params":{"taskId":"known-task-1"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_107_007", name: "a2a_get_push_config_id_empty_push_not_supported", body: r#"{"jsonrpc":"2.0","id":30060,"method":"GetTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":""}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

static A2A_08_LIST_PUSH_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_001", name: "a2a_list_push_configs_ok", body: r#"{"jsonrpc":"2.0","id":8001,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1"}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_002", name: "a2a_list_push_configs_page_size_1_ok", body: r#"{"jsonrpc":"2.0","id":8003,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageSize":1}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_003", name: "a2a_list_push_configs_page_size_negative_ok", body: r#"{"jsonrpc":"2.0","id":30070,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageSize":-1}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_004", name: "a2a_list_push_configs_page_size_max_ok", body: r#"{"jsonrpc":"2.0","id":30070,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageSize":2147483647}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_005", name: "a2a_list_push_configs_page_token_number_ok", body: r#"{"jsonrpc":"2.0","id":30070,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageToken":"0"}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_006", name: "a2a_list_push_configs_page_size_0_default_ok", body: r#"{"jsonrpc":"2.0","id":8004,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageSize":0}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_007", name: "a2a_list_push_configs_page_token_non_numeric_ok", body: r#"{"jsonrpc":"2.0","id":8005,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageToken":"abc"}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_009", name: "a2a_list_push_configs_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":8006,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_010", name: "a2a_list_push_configs_page_size_string_parse_error", body: r#"{"jsonrpc":"2.0","id":30070,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageSize":"10"}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_011", name: "a2a_list_push_configs_page_token_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30070,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageToken":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_013", name: "a2a_list_push_configs_task_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30070,"method":"ListTaskPushNotificationConfigs","params":{"taskId":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_014", name: "a2a_list_push_configs_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30070,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_015", name: "a2a_list_push_configs_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":8007,"method":"tasks/pushNotificationConfig/list","params":{"taskId":"known-task-1"}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_016", name: "a2a_list_push_configs_task_pagination_tenant_combination_ok", body: r#"{"jsonrpc":"2.0","id":30066,"method":"ListTaskPushNotificationConfigs","params":{"taskId":"known-task-1","pageSize":1,"pageToken":"0","tenant":"tenant-a"}}"#, expect: Expect::OkAny { fields: &["configs"], uid: "" }, timeout_ms: 3000 },
];

static A2A_08_LIST_PUSH_NO_STORE_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_008", name: "a2a_list_push_configs_task_id_missing_push_not_supported", body: r#"{"jsonrpc":"2.0","id":8002,"method":"ListTaskPushNotificationConfigs","params":{}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_108_012", name: "a2a_list_push_configs_task_id_empty_push_not_supported", body: r#"{"jsonrpc":"2.0","id":30070,"method":"ListTaskPushNotificationConfigs","params":{"taskId":""}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

static A2A_09_DELETE_PUSH_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_001", name: "a2a_delete_push_config_ok", body: r#"{"jsonrpc":"2.0","id":9001,"method":"DeleteTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":"config-1"}}"#, expect: Expect::OkEmpty, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_002", name: "a2a_delete_push_config_tenant_ok", body: r#"{"jsonrpc":"2.0","id":30080,"method":"DeleteTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":"config-1","tenant":"tenant-a"}}"#, expect: Expect::OkEmpty, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_005", name: "a2a_delete_push_config_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":9004,"method":"DeleteTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":"config-1","bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_007", name: "a2a_delete_push_config_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30080,"method":"DeleteTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_008", name: "a2a_delete_push_config_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30080,"method":"DeleteTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":"config-1","tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_009", name: "a2a_delete_push_config_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":30080,"method":"DeleteTaskPushNotificationConfig"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_010", name: "a2a_delete_push_config_params_array_parse_error", body: r#"{"jsonrpc":"2.0","id":30080,"method":"DeleteTaskPushNotificationConfig","params":[]}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_011", name: "a2a_delete_push_config_task_id_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30080,"method":"DeleteTaskPushNotificationConfig","params":{"taskId":123,"id":"config-1"}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_012", name: "a2a_delete_push_config_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":9005,"method":"tasks/pushNotificationConfig/delete","params":{"taskId":"known-task-1","id":"config-1"}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

static A2A_09_DELETE_PUSH_NO_STORE_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_003", name: "a2a_delete_push_config_task_id_missing_push_not_supported", body: r#"{"jsonrpc":"2.0","id":9002,"method":"DeleteTaskPushNotificationConfig","params":{"id":"config-1"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_004", name: "a2a_delete_push_config_id_missing_push_not_supported", body: r#"{"jsonrpc":"2.0","id":9003,"method":"DeleteTaskPushNotificationConfig","params":{"taskId":"known-task-1"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_109_006", name: "a2a_delete_push_config_id_empty_push_not_supported", body: r#"{"jsonrpc":"2.0","id":30080,"method":"DeleteTaskPushNotificationConfig","params":{"taskId":"known-task-1","id":""}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

static A2A_10_EXTENDED_CARD_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_110_001", name: "a2a_extended_card_tenant_value_unsupported", body: r#"{"jsonrpc":"2.0","id":10001,"method":"GetExtendedAgentCard","params":{"tenant":"value-1"}}"#, expect: Expect::Rpc { code: -32004, contains: "not configured", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_110_002", name: "a2a_extended_card_tenant_empty_unsupported", body: r#"{"jsonrpc":"2.0","id":10002,"method":"GetExtendedAgentCard","params":{"tenant":""}}"#, expect: Expect::Rpc { code: -32004, contains: "not configured", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_110_003", name: "a2a_extended_card_tenant_null_parse_error", body: r#"{"jsonrpc":"2.0","id":10003,"method":"GetExtendedAgentCard","params":{"tenant":null}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_110_004", name: "a2a_extended_card_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":10004,"method":"GetExtendedAgentCard","params":{"tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_110_005", name: "a2a_extended_card_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":10005,"method":"GetExtendedAgentCard","params":{"tenant":"value-1","bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_110_006", name: "a2a_extended_card_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":30090,"method":"GetExtendedAgentCard"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_110_007", name: "a2a_extended_card_tenant_missing_unsupported", body: r#"{"jsonrpc":"2.0","id":30090,"method":"GetExtendedAgentCard","params":{}}"#, expect: Expect::Rpc { code: -32004, contains: "not configured", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_110_008", name: "a2a_extended_card_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":10006,"method":"agent/authenticatedExtendedCard","params":{}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

static A2A_11_SUBSCRIBE_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_001", name: "a2a_subscribe_task_working_sse", body: r#"{"jsonrpc":"2.0","id":11001,"method":"SubscribeToTask","params":{"id":"working-task-1"}}"#, expect: Expect::SseSubscribe { single_key: false, id_echo: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_002", name: "a2a_subscribe_task_not_found_task_not_found", body: r#"{"jsonrpc":"2.0","id":11002,"method":"SubscribeToTask","params":{"id":"not-exist"}}"#, expect: Expect::Rpc { code: -32001, contains: "task not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_003", name: "a2a_subscribe_task_id_missing_task_not_found", body: r#"{"jsonrpc":"2.0","id":11003,"method":"SubscribeToTask","params":{}}"#, expect: Expect::Rpc { code: -32001, contains: "task not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_004", name: "a2a_subscribe_task_id_null_parse_error", body: r#"{"jsonrpc":"2.0","id":11004,"method":"SubscribeToTask","params":{"id":null}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_005", name: "a2a_subscribe_task_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":11005,"method":"SubscribeToTask","params":{"id":"working-task-1","bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_006", name: "a2a_subscribe_task_id_empty_task_not_found", body: r#"{"jsonrpc":"2.0","id":30102,"method":"SubscribeToTask","params":{"id":""}}"#, expect: Expect::Rpc { code: -32001, contains: "task", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_007", name: "a2a_subscribe_task_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30102,"method":"SubscribeToTask","params":{"id":"working-task-1","tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_008", name: "a2a_subscribe_task_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":30102,"method":"SubscribeToTask"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_009", name: "a2a_subscribe_task_params_array_parse_error", body: r#"{"jsonrpc":"2.0","id":30102,"method":"SubscribeToTask","params":[]}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_010", name: "a2a_subscribe_task_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":11006,"method":"tasks/resubscribe","params":{"id":"working-task-1"}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_011", name: "a2a_subscribe_task_sse_content_type", body: r#"{"jsonrpc":"2.0","id":30100,"method":"SubscribeToTask","params":{"id":"working-task-1"}}"#, expect: Expect::SseSubscribe { single_key: false, id_echo: false }, timeout_ms: 30000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_111_012", name: "a2a_subscribe_task_sse_frame_invariants", body: r#"{"jsonrpc":"2.0","id":30101,"method":"SubscribeToTask","params":{"id":"working-task-1"}}"#, expect: Expect::SseSubscribe { single_key: true, id_echo: true }, timeout_ms: 30000 },
];

static A2A_12_AGENT_CARD_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_001", name: "a2a_agent_card_get_ok", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &["name", "supportedInterfaces", "capabilities"], shape: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_002", name: "a2a_agent_card_cors_origin", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json","headers":{"Origin":"https://a.example"}}"#, expect: Expect::Card { fields: &[], shape: "cors_origin" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_003", name: "a2a_agent_card_post_method_not_allowed", body: r#"{"http_method":"POST","path":"/.well-known/agent-card.json","body":{}}"#, expect: Expect::HttpIn(&[405]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_004", name: "a2a_agent_card_unknown_path_not_found", body: r#"{"http_method":"GET","path":"/unknown"}"#, expect: Expect::HttpIn(&[404]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_005", name: "a2a_agent_card_content_type_json", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &[], shape: "content_type" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_006", name: "a2a_agent_card_name_present", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &["name"], shape: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_007", name: "a2a_agent_card_description_present", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &["description"], shape: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_008", name: "a2a_agent_card_version_present", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &["version"], shape: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_009", name: "a2a_agent_card_supported_interfaces", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &[], shape: "supportedInterfaces" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_010", name: "a2a_agent_card_capabilities", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &["capabilities"], shape: "" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_011", name: "a2a_agent_card_input_output_modes", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &[], shape: "modes" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_012", name: "a2a_agent_card_skills_array", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &[], shape: "skills" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_013", name: "a2a_agent_card_optional_fields", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json"}"#, expect: Expect::Card { fields: &[], shape: "no_optional" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_112_014", name: "a2a_agent_card_cors_credentials", body: r#"{"http_method":"GET","path":"/.well-known/agent-card.json","headers":{"Origin":"https://a.example"}}"#, expect: Expect::Card { fields: &[], shape: "credentials" }, timeout_ms: 3000 },
];

static A2A_13_TRANSPORT_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_001", name: "a2a_transport_post_valid_ok", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":13001,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpOk { task: true }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_002", name: "a2a_transport_id_null_ok", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":null,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpOk { task: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_003", name: "a2a_transport_id_string_ok", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":"abc","method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::IdEcho("abc"), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_004", name: "a2a_transport_charset_ok", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","headers":{"Content-Type":"application/json; charset=utf-8"},"body":{"jsonrpc":"2.0","id":30115,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpOk { task: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_005", name: "a2a_transport_post_no_trailing_slash_not_found", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc","body":{"jsonrpc":"2.0","id":13002,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpIn(&[404]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_006", name: "a2a_transport_get_empty_body_bad_request", body: r#"{"http_method":"GET","path":"/a2a/jsonrpc/"}"#, expect: Expect::HttpIn(&[400]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_007", name: "a2a_transport_get_valid_json_method_not_allowed", body: r#"{"http_method":"GET","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":13003,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpIn(&[405]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_008", name: "a2a_transport_unknown_path_not_found", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc-x/","body":{"jsonrpc":"2.0","id":13004,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpIn(&[404]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_009", name: "a2a_transport_content_type_text_unsupported", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","headers":{"Content-Type":"text/plain"},"body":{"jsonrpc":"2.0","id":13005,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpIn(&[415]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_010", name: "a2a_transport_invalid_jsonrpc_version", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"1.0","id":13006,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpRpc { code: -32600, contains: "invalid jsonrpc version" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_011", name: "a2a_transport_id_float_unprocessable", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":1.5,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpIn(&[422]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_012", name: "a2a_transport_id_object_unprocessable", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":{},"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpIn(&[422]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_013", name: "a2a_transport_method_empty_invalid_request", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":13007,"method":"","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpRpc { code: -32600, contains: "method is required" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_014", name: "a2a_transport_unknown_method_not_found", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":13008,"method":"unknownMethod","params":{}}}"#, expect: Expect::HttpRpc { code: -32601, contains: "method not found" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_015", name: "a2a_transport_params_missing_parse_error", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":30110,"method":"SendMessage"}}"#, expect: Expect::HttpRpc { code: -32700, contains: "invalid params" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_016", name: "a2a_transport_params_null_parse_error", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":30111,"method":"SendMessage","params":null}}"#, expect: Expect::HttpRpc { code: -32700, contains: "invalid params" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_017", name: "a2a_transport_params_array_parse_error", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":30112,"method":"SendMessage","params":[]}}"#, expect: Expect::HttpRpc { code: -32700, contains: "invalid params" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_018", name: "a2a_transport_jsonrpc_missing_unprocessable", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"id":30113,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpIn(&[422]), timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_113_019", name: "a2a_transport_method_missing_unprocessable", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"2.0","id":30114,"params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpIn(&[422]), timeout_ms: 3000 },
];

static A2A_14_ERRORS_CASES: &[Case] = &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_001", name: "a2a_error_parse_error_structure", body: r#"{"jsonrpc":"2.0","id":14001,"method":"SendMessage","params":{"message":{"messageId":123,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "PARSE_ERROR", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_002", name: "a2a_error_invalid_request", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","body":{"jsonrpc":"1.0","id":14002,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpRpc { code: -32600, contains: "invalid jsonrpc version" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_003", name: "a2a_error_method_not_found", body: r#"{"jsonrpc":"2.0","id":14003,"method":"message/send","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_004", name: "a2a_error_task_not_found", body: r#"{"jsonrpc":"2.0","id":14004,"method":"GetTask","params":{"id":"not-exist"}}"#, expect: Expect::Rpc { code: -32001, contains: "not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_005", name: "a2a_error_task_not_cancelable", body: r#"{"jsonrpc":"2.0","id":14005,"method":"CancelTask","params":{"id":"completed-task-1"}}"#, expect: Expect::Rpc { code: -32002, contains: "cannot be canceled", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_006", name: "a2a_error_push_not_supported", body: r#"{"jsonrpc":"2.0","id":14006,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_007", name: "a2a_error_data_reason_domain", body: r#"{"jsonrpc":"2.0","id":14007,"method":"SendMessage","params":{"message":{"messageId":123,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "a2a-protocol.org", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_008", name: "a2a_error_id_echo_string", body: r#"{"jsonrpc":"2.0","id":"abc","method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkIdEcho, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_009", name: "a2a_error_id_echo_integer", body: r#"{"jsonrpc":"2.0","id":42,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkIdEcho, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_010", name: "a2a_error_id_echo_null", body: r#"{"jsonrpc":"2.0","id":null,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::OkIdEcho, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_011", name: "a2a_error_message_sanitized", body: r#"{"jsonrpc":"2.0","id":14008,"method":"SendMessage","params":{"message":{"messageId":123,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: true, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_012", name: "a2a_error_message_contains_method", body: r#"{"jsonrpc":"2.0","id":30130,"method":"unknownMethod","params":{}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: true }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_015", name: "a2a_error_reason_invalid_request", body: r#"{"jsonrpc":"1.0","id":41001,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32600, contains: "invalid jsonrpc version", reason: "INVALID_REQUEST", domain: "a2a-protocol.org", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_016", name: "a2a_error_reason_method_not_found", body: r#"{"jsonrpc":"2.0","id":41002,"method":"unknownMethod","params":{}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "METHOD_NOT_FOUND", domain: "a2a-protocol.org", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_019", name: "a2a_error_reason_task_not_found", body: r#"{"jsonrpc":"2.0","id":41005,"method":"GetTask","params":{"id":"not-exist"}}"#, expect: Expect::Rpc { code: -32001, contains: "not found", reason: "TASK_NOT_FOUND", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_020", name: "a2a_error_reason_task_not_cancelable", body: r#"{"jsonrpc":"2.0","id":41006,"method":"CancelTask","params":{"id":"completed-task-1"}}"#, expect: Expect::Rpc { code: -32002, contains: "cannot be canceled", reason: "TASK_NOT_CANCELABLE", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_021", name: "a2a_error_reason_push_not_supported", body: r#"{"jsonrpc":"2.0","id":41007,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook"}}"#, expect: Expect::Rpc { code: -32003, contains: "push", reason: "PUSH_NOTIFICATION_NOT_SUPPORTED", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_022", name: "a2a_error_reason_unsupported_operation", body: r#"{"jsonrpc":"2.0","id":41008,"method":"GetExtendedAgentCard","params":{"tenant":"value-1"}}"#, expect: Expect::Rpc { code: -32004, contains: "not configured", reason: "UNSUPPORTED_OPERATION", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_025", name: "a2a_error_reason_extended_card_not_configured", body: r#"{"jsonrpc":"2.0","id":41017,"method":"GetExtendedAgentCard","params":{"tenant":"value-1"}}"#, expect: Expect::Rpc { code: -32007, contains: "extended agent card not configured", reason: "EXTENDED_AGENT_CARD_NOT_CONFIGURED", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_027", name: "a2a_error_reason_version_not_supported", body: r#"{"http_method":"POST","path":"/a2a/jsonrpc/","headers":{"A2A-Version":"99.0","Content-Type":"application/json"},"body":{"jsonrpc":"2.0","id":41019,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}}"#, expect: Expect::HttpRpc { code: -32009, contains: "version" }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_028", name: "a2a_error_id_echo_error_string", body: r#"{"jsonrpc":"2.0","id":"abc","method":"unknownMethod","params":{}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: true, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_029", name: "a2a_error_id_echo_error_integer", body: r#"{"jsonrpc":"2.0","id":42,"method":"unknownMethod","params":{}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: true, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_030", name: "a2a_error_id_echo_error_null", body: r#"{"jsonrpc":"2.0","id":null,"method":"unknownMethod","params":{}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: true, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_031", name: "a2a_error_priority_invalid_jsonrpc_before_method", body: r#"{"jsonrpc":"1.0","id":41020,"method":"unknownMethod","params":{}}"#, expect: Expect::Rpc { code: -32600, contains: "invalid jsonrpc version", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_032", name: "a2a_error_data_timestamp_present", body: r#"{"jsonrpc":"1.0","id":41021,"method":"SendMessage","params":{"message":{"messageId":"m-1","role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32600, contains: "invalid jsonrpc version", reason: "", domain: "", id_echo: false, timestamp: true, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_114_033", name: "a2a_error_jsonrpc_http_200", body: r#"{"jsonrpc":"2.0","id":41022,"method":"SendMessage","params":{"message":{"messageId":123,"role":"ROLE_USER","parts":[{"text":"hi"}]}}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
];

/// 按 input 里的 http_method/path/headers/body 发一次原始 HTTP 请求。
async fn http_exchange(base: &str, input: &Value) -> (u16, reqwest::header::HeaderMap, Value) {
    let method = input["http_method"].as_str().unwrap_or("GET");
    let path = input["path"].as_str().unwrap_or("/");
    let mut req = a2a_support::client().request(method.parse().unwrap(), format!("{base}{path}"));
    let mut has_content_type = false;
    if let Some(h) = input["headers"].as_object() {
        for (k, v) in h {
            if k.eq_ignore_ascii_case("content-type") { has_content_type = true; }
            req = req.header(k, v.as_str().unwrap_or(""));
        }
    }
    if let Some(b) = input.get("body") {
        if !has_content_type { req = req.header("content-type", "application/json"); }
        req = req.body(serde_json::to_string(b).unwrap());
    }
    let resp = req.send().await.expect("http request");
    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let v = resp.json().await.unwrap_or(Value::Null);
    (status, headers, v)
}

fn header_contains(headers: &reqwest::header::HeaderMap, name: &str, needle: &str) -> bool {
    headers.get(name).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains(needle))
}


async fn run_cases(base: &str, cases: &[Case]) {
    let mut failures: Vec<String> = Vec::new();
    for c in cases {
        println!("running {}", c.tc);
        let fut = async {
            match c.expect {
                Expect::ErrorAny => {
                let body: Value = serde_json::from_str(c.body).expect("json");
                let resp = post_json(base, &body).await;
                let status = resp.status().as_u16();
                let v: Value = resp.json().await.unwrap_or(Value::Null);
                status == 200 && v["jsonrpc"] == "2.0" && !v["error"].is_null()
                    && v["error"]["message"].as_str().is_some_and(|s| !s.is_empty())
            }
            Expect::Rpc { code, contains, reason, domain, id_echo, timestamp, no_sensitive, contains_method } => {
                    let body: Value = serde_json::from_str(c.body).expect("json");
                    let resp = post_json(base, &body).await;
                    let status = resp.status().as_u16();
                    let v: Value = resp.json().await.unwrap_or(Value::Null);
                    let msg = v["error"]["message"].as_str().unwrap_or("");
                    let data0 = &v["error"]["data"][0];
                    let ts_ok = !timestamp
                        || data0["metadata"]["timestamp"].as_str().is_some_and(|s| !s.is_empty());
                    let clean = !no_sensitive
                        || !["panicked", "backtrace", "RUST_BACKTRACE"].iter().any(|p| msg.contains(p));
                    let method_ok = !contains_method || msg.contains("unknownMethod");
                    status == 200
                        && v["jsonrpc"] == "2.0"
                        && v["error"]["code"].as_i64() == Some(code)
                        && !msg.is_empty()
                        && (contains.is_empty() || msg.contains(contains))
                        && (reason.is_empty() || data0["reason"].as_str() == Some(reason))
                        && (domain.is_empty() || data0["domain"].as_str() == Some(domain))
                        && (!id_echo || v["id"] == body["id"])
                        && ts_ok && clean && method_ok
                }
                Expect::OkTask => {
                    let body: Value = serde_json::from_str(c.body).expect("json");
                    let resp = post_json(base, &body).await;
                    let status = resp.status().as_u16();
                    let v: Value = resp.json().await.unwrap_or(Value::Null);
                    let task = &v["result"]["task"];
                    status == 200 && v["jsonrpc"] == "2.0" && v["error"].is_null()
                        && !task["id"].is_null() && !task["contextId"].is_null()
                        && !task["status"]["state"].is_null()
                }
                Expect::OkTaskRaw => {
                    // 重复键用例必须发送原始字符串；serde 解析会折叠重复键。
                    let resp = a2a_support::post_raw(
                        base, "/a2a/jsonrpc/", Some("application/json"), c.body,
                    ).await;
                    let status = resp.status().as_u16();
                    let v: Value = resp.json().await.unwrap_or(Value::Null);
                    let task = &v["result"]["task"];
                    status == 200 && v["jsonrpc"] == "2.0" && v["error"].is_null()
                        && !task["id"].is_null() && !task["contextId"].is_null()
                        && !task["status"]["state"].is_null()
                }
                Expect::OkIdEcho => {
                    let body: Value = serde_json::from_str(c.body).expect("json");
                    let resp = post_json(base, &body).await;
                    let status = resp.status().as_u16();
                    let v: Value = resp.json().await.unwrap_or(Value::Null);
                    status == 200 && v["jsonrpc"] == "2.0" && v["error"].is_null()
                        && v["id"] == body["id"]
                }
                Expect::OkAny { fields, uid } => {
                    let body: Value = serde_json::from_str(c.body).expect("json");
                    let resp = post_json(base, &body).await;
                    let status = resp.status().as_u16();
                    let v: Value = resp.json().await.unwrap_or(Value::Null);
                    status == 200 && v["jsonrpc"] == "2.0" && v["error"].is_null()
                        && !v["result"].is_null()
                        && fields.iter().all(|f| match *f {
                            "configs" | "tasks" => v["result"][*f].as_array().is_some(),
                            _ => !v["result"][*f].is_null(),
                        })
                        && (uid.is_empty() || v["result"]["id"].as_str() == Some(uid))
                }
                Expect::OkEmpty => {
                    let body: Value = serde_json::from_str(c.body).expect("json");
                    let resp = post_json(base, &body).await;
                    let status = resp.status().as_u16();
                    let v: Value = resp.json().await.unwrap_or(Value::Null);
                    status == 200 && v["jsonrpc"] == "2.0" && v["error"].is_null()
                        && (v["result"].is_null() || v["result"] == json!({}))
                }
                Expect::Sse { single_key, id_echo, terminal } => {
                    let body: Value = serde_json::from_str(c.body).expect("json");
                    let (status, headers, raw) = post_sse(base, &body).await;
                    let ct = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
                    let frames = parse_sse_frames(&raw);
                    status.as_u16() == 200 && ct.contains("text/event-stream") && !frames.is_empty()
                        && (!single_key || frames.iter().all(|f| f["result"].as_object().is_some_and(|o| o.len() == 1)))
                        && (!id_echo || frames.iter().all(|f| f["id"] == body["id"]))
                        && (!terminal || frames.last().is_some_and(|f| {
                            let st = f["result"]["status"]["state"].as_str()
                                .or_else(|| f["result"]["task"]["status"]["state"].as_str())
                                .unwrap_or("");
                            matches!(st, "TASK_STATE_COMPLETED" | "TASK_STATE_FAILED" | "TASK_STATE_CANCELED")
                        }))
                }
                Expect::SseSubscribe { single_key, id_echo } => {
                    let body: Value = serde_json::from_str(c.body).expect("json");
                    let (status, headers, raw) = post_sse_first_frames(base, &body, 1).await;
                    let ct = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
                    let frames = parse_sse_frames(&raw);
                    status.as_u16() == 200 && ct.contains("text/event-stream") && !frames.is_empty()
                        && (!single_key || frames.iter().all(|f| f["result"].as_object().is_some_and(|o| o.len() == 1)))
                        && (!id_echo || frames.iter().all(|f| f["id"] == body["id"]))
                }
                Expect::HttpRpc { code, contains } => {
                let inp: Value = serde_json::from_str(c.body).expect("json");
                let (status, _headers, v) = http_exchange(base, &inp).await;
                let msg = v["error"]["message"].as_str().unwrap_or("");
                status == 200 && v["jsonrpc"] == "2.0"
                    && v["error"]["code"].as_i64() == Some(code)
                    && !msg.is_empty() && (contains.is_empty() || msg.contains(contains))
            }
            Expect::HttpIn(codes) => {
                    let inp: Value = serde_json::from_str(c.body).expect("json");
                    let (status, _headers, _v) = http_exchange(base, &inp).await;
                    codes.contains(&status)
                }
                Expect::HttpOk { task } => {
                    let inp: Value = serde_json::from_str(c.body).expect("json");
                    let (status, _headers, v) = http_exchange(base, &inp).await;
                    status == 200 && v["jsonrpc"] == "2.0" && v["error"].is_null()
                        && !v["result"].is_null()
                        && (!task || !v["result"]["task"].is_null())
                }
                Expect::IdEcho(expected) => {
                    let inp: Value = serde_json::from_str(c.body).expect("json");
                    let (status, _headers, v) = http_exchange(base, &inp).await;
                    status == 200 && v["id"].as_str() == Some(expected)
                }
                Expect::Card { fields, shape } => {
                    let inp: Value = serde_json::from_str(c.body).expect("json");
                    let (status, headers, v) = http_exchange(base, &inp).await;
                    let mut ok = status == 200
                        && fields.iter().all(|f| !v[*f].is_null())
                        && fields.iter().all(|f| *f != "name" && *f != "version" || v[*f].as_str().is_some_and(|s| !s.is_empty()));
                    ok &= match shape {
                        "cors_origin" => headers.get("access-control-allow-origin")
                            .and_then(|h| h.to_str().ok())
                            .zip(inp["headers"]["Origin"].as_str())
                            .is_some_and(|(got, want)| got == want),
                        "credentials" => header_contains(&headers, "access-control-allow-credentials", "true")
                            && header_contains(&headers, "vary", "Origin"),
                        "content_type" => header_contains(&headers, "content-type", "application/json"),
                        "supportedInterfaces" => v["supportedInterfaces"].as_array().is_some_and(|a| {
                            !a.is_empty() && a.iter().all(|i| i["url"].is_string()
                                && i["protocolBinding"].is_string() && i["protocolVersion"].is_string())
                        }),
                        "modes" => v["defaultInputModes"].is_array() && v["defaultOutputModes"].is_array(),
                        "skills" => v["skills"].is_array(),
                        "no_optional" => v.get("provider").is_none()
                            && v.get("documentationUrl").is_none() && v.get("iconUrl").is_none(),
                        _ => true,
                    };
                    ok
                }
            }
        };
        let ok = tokio::time::timeout(std::time::Duration::from_millis(c.timeout_ms), fut)
            .await
            .unwrap_or(false);
        if !ok {
            failures.push(format!("{} {} expect={:?}", c.tc, c.name, c.expect));
        }
    }
    println!("executed={}", cases.len());
    assert!(failures.is_empty(), "surface case failures:\n{}", failures.join("\n"));
}
async fn setup_task(base: &str, task_id: &str) {
    let body = json!({"jsonrpc":"2.0","id":999001,"method":"SendMessage","params":{"message":{"messageId":"setup-known","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":task_id}}});
    let _ = post_json(base, &body).await;
}

async fn setup_working_task(base: &str) {
    let body = json!({"jsonrpc":"2.0","id":999003,"method":"SendMessage","params":{"message":{"messageId":"setup-working","role":"ROLE_USER","parts":[{"text":"hi"}],"taskId":"working-task-1"},"configuration":{"returnImmediately":true}}});
    let _ = post_json(base, &body).await;
}

async fn setup_config(base: &str) {
    let body = json!({"jsonrpc":"2.0","id":999002,"method":"CreateTaskPushNotificationConfig","params":{"taskId":"known-task-1","url":"https://example.com/hook","id":"config-1"}});
    let _ = post_json(base, &body).await;
}

#[tokio::test]
async fn a2a_01_send_message() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_01_SEND_MESSAGE_CASES).await;
}

// TC_IF_A2A_PROTOCOL_SURFACE_003_017
// 同一 messageId 两次发送：契约声明 messageId 为 unique identifier，
// 未定义重复错误码；按“重复应拒绝”断言，用于暴露唯一性校验缺口。
#[tokio::test]
async fn a2a_03_message_id_uniqueness() {
    let server = TestServer::start().await;
    let body = json!({
        "jsonrpc": "2.0",
        "id": 30067,
        "method": "SendMessage",
        "params": {"message": {"messageId": "dup-mid-1", "role": "ROLE_USER", "parts": [{"text": "hi"}]}}
    });
    let first: Value = post_json(&server.base, &body).await.json().await.expect("first json");
    assert!(first.get("error").is_none(), "first messageId should succeed");
    let mut second_body = body.clone();
    second_body["id"] = json!(30068);
    let second: Value = post_json(&server.base, &second_body).await.json().await.expect("second json");
    assert!(second.get("error").is_some(), "duplicate messageId should be rejected");
}

#[tokio::test]
async fn a2a_02_stream() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_02_STREAM_CASES).await;
}

#[tokio::test]
async fn a2a_03_get_task() {
    let server = TestServer::start().await;
    setup_task(&server.base, "known-task-1").await;
    run_cases(&server.base, A2A_03_GET_TASK_CASES).await;
}

#[tokio::test]
async fn a2a_04_list_tasks() {
    let server = TestServer::start().await;
    setup_task(&server.base, "known-task-1").await;
    run_cases(&server.base, A2A_04_LIST_TASKS_CASES).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_001() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_001", name: "a2a_cancel_task_working_ok", body: r#"{"jsonrpc":"2.0","id":5001,"method":"CancelTask","params":{"id":"working-task-1"}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_002() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_002", name: "a2a_cancel_task_metadata_object_ok", body: r#"{"jsonrpc":"2.0","id":30040,"method":"CancelTask","params":{"id":"working-task-1","metadata":{"k":"v"}}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_003() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_003", name: "a2a_cancel_task_metadata_null_ok", body: r#"{"jsonrpc":"2.0","id":30040,"method":"CancelTask","params":{"id":"working-task-1","metadata":null}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_004() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_004", name: "a2a_cancel_task_tenant_ok", body: r#"{"jsonrpc":"2.0","id":30040,"method":"CancelTask","params":{"id":"working-task-1","tenant":"tenant-a"}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_016() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_016", name: "a2a_cancel_task_id_metadata_tenant_combination_ok", body: r#"{"jsonrpc":"2.0","id":30064,"method":"CancelTask","params":{"id":"working-task-1","metadata":{"reason":"user"},"tenant":"tenant-a"}}"#, expect: Expect::OkAny { fields: &["id", "contextId", "status"], uid: "" }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_005() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_005", name: "a2a_cancel_task_not_found_task_not_found", body: r#"{"jsonrpc":"2.0","id":5002,"method":"CancelTask","params":{"id":"not-exist"}}"#, expect: Expect::Rpc { code: -32001, contains: "task not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_006() {
    let server = TestServer::start().await;
    setup_task(&server.base, "completed-task-1").await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_006", name: "a2a_cancel_task_terminal_not_cancelable", body: r#"{"jsonrpc":"2.0","id":5003,"method":"CancelTask","params":{"id":"completed-task-1"}}"#, expect: Expect::Rpc { code: -32002, contains: "cannot be canceled", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_007() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_007", name: "a2a_cancel_task_id_missing_task_not_found", body: r#"{"jsonrpc":"2.0","id":5004,"method":"CancelTask","params":{}}"#, expect: Expect::Rpc { code: -32001, contains: "task not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_008() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_008", name: "a2a_cancel_task_id_null_parse_error", body: r#"{"jsonrpc":"2.0","id":5005,"method":"CancelTask","params":{"id":null}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_009() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_009", name: "a2a_cancel_task_metadata_type_parse_error", body: r#"{"jsonrpc":"2.0","id":5006,"method":"CancelTask","params":{"id":"working-task-1","metadata":[]}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid type", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_010() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_010", name: "a2a_cancel_task_params_unknown_field_parse_error", body: r#"{"jsonrpc":"2.0","id":5007,"method":"CancelTask","params":{"id":"working-task-1","bogus":1}}"#, expect: Expect::Rpc { code: -32700, contains: "unknown field", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_011() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_011", name: "a2a_cancel_task_metadata_string_parse_error", body: r#"{"jsonrpc":"2.0","id":30040,"method":"CancelTask","params":{"id":"working-task-1","metadata":"x"}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_012() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_012", name: "a2a_cancel_task_tenant_null_parse_error", body: r#"{"jsonrpc":"2.0","id":30040,"method":"CancelTask","params":{"id":"working-task-1","tenant":null}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_013() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_013", name: "a2a_cancel_task_tenant_type_parse_error", body: r#"{"jsonrpc":"2.0","id":30040,"method":"CancelTask","params":{"id":"working-task-1","tenant":123}}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_014() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_014", name: "a2a_cancel_task_params_missing_parse_error", body: r#"{"jsonrpc":"2.0","id":30040,"method":"CancelTask"}"#, expect: Expect::Rpc { code: -32700, contains: "invalid params", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_05_cancel_task_case_015() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, &[
    Case { tc: "TC_IF_A2A_PROTOCOL_SURFACE_105_015", name: "a2a_cancel_task_v1_method_not_found", body: r#"{"jsonrpc":"2.0","id":5008,"method":"tasks/cancel","params":{"id":"working-task-1"}}"#, expect: Expect::Rpc { code: -32601, contains: "method not found", reason: "", domain: "", id_echo: false, timestamp: false, no_sensitive: false, contains_method: false }, timeout_ms: 3000 },
    ]).await;
}

#[tokio::test]
async fn a2a_06_create_push() {
    let server = TestServer::start_push().await;
    setup_task(&server.base, "known-task-1").await;
    setup_config(&server.base).await;
    run_cases(&server.base, A2A_06_CREATE_PUSH_CASES).await;
}

#[tokio::test]
async fn a2a_06_create_push_no_store() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_06_CREATE_PUSH_NO_STORE_CASES).await;
}

#[tokio::test]
async fn a2a_07_get_push() {
    let server = TestServer::start_push().await;
    setup_task(&server.base, "known-task-1").await;
    setup_config(&server.base).await;
    run_cases(&server.base, A2A_07_GET_PUSH_CASES).await;
}

#[tokio::test]
async fn a2a_07_get_push_no_store() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_07_GET_PUSH_NO_STORE_CASES).await;
}

#[tokio::test]
async fn a2a_08_list_push() {
    let server = TestServer::start_push().await;
    setup_task(&server.base, "known-task-1").await;
    setup_config(&server.base).await;
    run_cases(&server.base, A2A_08_LIST_PUSH_CASES).await;
}

#[tokio::test]
async fn a2a_08_list_push_no_store() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_08_LIST_PUSH_NO_STORE_CASES).await;
}

#[tokio::test]
async fn a2a_09_delete_push() {
    let server = TestServer::start_push().await;
    setup_task(&server.base, "known-task-1").await;
    setup_config(&server.base).await;
    run_cases(&server.base, A2A_09_DELETE_PUSH_CASES).await;
}

#[tokio::test]
async fn a2a_09_delete_push_no_store() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_09_DELETE_PUSH_NO_STORE_CASES).await;
}

#[tokio::test]
async fn a2a_10_extended_card() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_10_EXTENDED_CARD_CASES).await;
}

#[tokio::test]
async fn a2a_11_subscribe() {
    let server = TestServer::start_with(a2a_support::SlowExecutor).await;
    setup_working_task(&server.base).await;
    run_cases(&server.base, A2A_11_SUBSCRIBE_CASES).await;
}

#[tokio::test]
async fn a2a_12_agent_card() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_12_AGENT_CARD_CASES).await;
}

#[tokio::test]
async fn a2a_13_transport() {
    let server = TestServer::start().await;
    run_cases(&server.base, A2A_13_TRANSPORT_CASES).await;
}

#[tokio::test]
async fn a2a_14_errors() {
    let server = TestServer::start().await;
    setup_task(&server.base, "known-task-1").await;
    setup_task(&server.base, "completed-task-1").await;
    run_cases(&server.base, A2A_14_ERRORS_CASES).await;
}

// ---- conditional / component / live：显式 #[ignore]，不进入 runner 静默跳过 ----

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_001_005() {
    // TC_IF_A2A_PROTOCOL_SURFACE_001_005 a2a_send_message_executor_event_order
    // 契约期望：事件序列中 TaskStatusUpdateEvent 在 Task 之前，且 Task.status.state == COMPLETED
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_001_006() {
    // TC_IF_A2A_PROTOCOL_SURFACE_001_006 a2a_send_message_executor_terminal_task
    // 契约期望：执行器终态事件包含 task id 与 status
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_102_036() {
    // TC_IF_A2A_PROTOCOL_SURFACE_102_036 a2a_stream_artifact_last_chunk_terminal
    // 契约期望：每个终态 artifact 的 last_chunk=true
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_102_037() {
    // TC_IF_A2A_PROTOCOL_SURFACE_102_037 a2a_stream_status_only_closes_artifacts
    // 契约期望：仅 status 更新时，之前 artifact 的 last_chunk=true
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_102_038() {
    // TC_IF_A2A_PROTOCOL_SURFACE_102_038 a2a_stream_completed_marks_last_chunk
    // 契约期望：完成流的最后一个 artifact last_chunk=true
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_102_039() {
    // TC_IF_A2A_PROTOCOL_SURFACE_102_039 a2a_stream_artifact_generated_id
    // 契约期望：artifactId 缺省时生成非空 id
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_111_013() {
    // TC_IF_A2A_PROTOCOL_SURFACE_111_013 a2a_subscribe_artifact_last_chunk_terminal
    // 契约期望：订阅流中每个终态 artifact last_chunk=true
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_111_014() {
    // TC_IF_A2A_PROTOCOL_SURFACE_111_014 a2a_subscribe_status_only_closes_artifacts
    // 契约期望：仅 status 更新时，之前 artifact last_chunk=true
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_112_016() {
    // TC_IF_A2A_PROTOCOL_SURFACE_112_016 a2a_agent_card_default_protocol_jsonrpc
    // 契约期望：supportedInterfaces 为空时默认 JSONRPC
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_112_017() {
    // TC_IF_A2A_PROTOCOL_SURFACE_112_017 a2a_agent_card_interface_url_trailing_slash
    // 契约期望：AgentCard URL 以 / 结尾
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_112_018() {
    // TC_IF_A2A_PROTOCOL_SURFACE_112_018 a2a_agent_card_http_json_binding
    // 契约期望：supportedInterfaces 含 HTTP+JSON
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_112_019() {
    // TC_IF_A2A_PROTOCOL_SURFACE_112_019 a2a_agent_card_protocol_version_default
    // 契约期望：protocolVersion 默认 1.0
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_112_020() {
    // TC_IF_A2A_PROTOCOL_SURFACE_112_020 a2a_agent_card_default_modes
    // 契约期望：defaultInputModes == ['text/plain','application/json'] && defaultOutputModes == ['text/plain','application/json']
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_112_021() {
    // TC_IF_A2A_PROTOCOL_SURFACE_112_021 a2a_agent_card_skills_empty_array
    // 契约期望：skills 保留为空数组，不被省略
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_113_021() {
    // TC_IF_A2A_PROTOCOL_SURFACE_113_021 a2a_transport_interface_url_from_card
    // 契约期望：AgentCard.supportedInterfaces[0].url 以 / 结尾
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_113_022() {
    // TC_IF_A2A_PROTOCOL_SURFACE_113_022 a2a_transport_jsonrpc_route_normalized
    // 契约期望：路由归一化为 /a2a/jsonrpc/
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_113_023() {
    // TC_IF_A2A_PROTOCOL_SURFACE_113_023 a2a_transport_grpc_binding_rejected
    // 契约期望：构造返回错误，错误消息包含 'GRPC'
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_114_013() {
    // TC_IF_A2A_PROTOCOL_SURFACE_114_013 a2a_error_unknown_response_fallback
    // 契约期望：agent_result.status == 'completed' && agent_result.artifacts 为空
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_114_014() {
    // TC_IF_A2A_PROTOCOL_SURFACE_114_014 a2a_error_task_state_mapping_all
    // 契约期望：TaskState 映射：UNSPECIFIED→unknown；SUBMITTED→submitted；WORKING→working；COMPLETED→completed；FAILED→failed；CANCELED→canceled；INPUT_REQUIRED→input-required；REJECTED→failed；AUTH_REQUIRED
}

#[ignore = "live (JNI host)"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_114_017() {
    // TC_IF_A2A_PROTOCOL_SURFACE_114_017 a2a_error_reason_invalid_params_jni
    // 契约期望：error.code=-32602 && data[0].reason=INVALID_PARAMS
}

#[ignore = "component fixture pending"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_114_018() {
    // TC_IF_A2A_PROTOCOL_SURFACE_114_018 a2a_error_reason_internal_error
    // 契约期望：error.code=-32603 && data[0].reason=INTERNAL_ERROR
}

#[ignore = "conditional/contract-defect (DEF-001/DEF-002)"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_114_024() {
    // TC_IF_A2A_PROTOCOL_SURFACE_114_024 a2a_error_reason_invalid_agent_response
    // 契约期望：error.code=-32006 && data[0].reason=INVALID_AGENT_RESPONSE
}

#[ignore = "conditional/contract-defect (DEF-001/DEF-002)"]
#[tokio::test]
async fn ignored_tc_if_a2a_protocol_surface_114_026() {
    // TC_IF_A2A_PROTOCOL_SURFACE_114_026 a2a_error_reason_extension_support_required
    // 契约期望：error.code=-32008 && data[0].reason=EXTENSION_SUPPORT_REQUIRED
}

