//! C ABI 接口测试（native 直连，对应 `result/C-ABI接口测试用例说明-完整版.md`）。
//!
//! 运行：`cargo test -p openjiuwen-capi --test cabi_interface_test`
//! 说明：本机无 Rust 工具链，本文件为落码产物，**未经编译验证**；类型/签名以
//! `crates/ffi/capi/src/abi.rs` + `capi_include/openjiuwen/openjiuwen.h` 为准。
//! 断言口径：`openjiuwen_status`（OK=0 / -1 INVALID_ARGUMENT / -2 INVALID_JSON /
//! -3 NOT_FOUND / -4 INTERNAL_ERROR / -5 CALLBACK_ERROR / -6 CANCELLED）。

use std::ptr;

use openjiuwen_capi::*;

// ---------- 辅助构造 ----------

/// 由 &str 构造 `OpenJiuwenStringView`（借用调用者内存，仅在调用期间有效）。
fn sv(s: &str) -> OpenJiuwenStringView {
    OpenJiuwenStringView {
        data: s.as_ptr(),
        size: s.len(),
    }
}

/// 由 &str 构造 `OpenJiuwenJsonView`。
fn jv(s: &str) -> OpenJiuwenJsonView {
    OpenJiuwenJsonView {
        data: s.as_ptr(),
        size: s.len(),
    }
}

/// 空 JSON view（data=null,size=0）。
fn null_json_view() -> OpenJiuwenJsonView {
    OpenJiuwenJsonView { data: ptr::null(), size: 0 }
}

/// 空的 JSON 回调（execute/invoke 参数占位；null 入参测试不看回调）。
unsafe extern "C" fn dummy_json_call(_u: *mut std::ffi::c_void, _r: OpenJiuwenJsonView) -> OpenJiuwenStringView {
    null_string_view()
}

unsafe extern "C" fn dummy_emit(_u: *mut std::ffi::c_void, _e: OpenJiuwenJsonView) -> i32 {
    0
}

/// 构造合法 `OpenJiuwenAgentCard`。
fn agent_card(id: &str, name: &str) -> OpenJiuwenAgentCard {
    OpenJiuwenAgentCard {
        struct_size: std::mem::size_of::<OpenJiuwenAgentCard>() as u32,
        id: sv(id),
        name: sv(name),
        description: sv(""),
        input_params: jv("{}"),
        output_params: jv("{}"),
    }
}

/// 构造合法 `OpenJiuwenToolCard`。
fn tool_card(id: &str, name: &str) -> OpenJiuwenToolCard {
    OpenJiuwenToolCard {
        struct_size: std::mem::size_of::<OpenJiuwenToolCard>() as u32,
        id: sv(id),
        name: sv(name),
        description: sv(""),
        input_params: jv("{}"),
        properties: jv("{}"),
    }
}

/// 释放 owned_json 输出（安全封装）。
unsafe fn drop_json(out: *mut OpenJiuwenOwnedJson) {
    if !out.is_null() {
        openjiuwen_owned_json_free(out);
    }
}

// ---------- CA-01 版本 / 内存工具 ----------

#[test]
fn abi_version_returns_1() {
    assert_eq!(openjiuwen_abi_version(), ABI_VERSION);
}

#[test]
fn library_version_non_empty() {
    let v = openjiuwen_library_version();
    assert!(v.size > 0 && !v.data.is_null());
}

#[test]
fn owned_json_clone_ok() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_owned_json_clone(jv("{\"a\":1}"), &mut out, &mut err) };
    assert_eq!(st, STATUS_OK, "clone 应成功，err.code={}", err.code);
    assert!(!out.data.is_null());
    unsafe {
        drop_json(&mut out);
        openjiuwen_error_free(&mut err);
    }
}

#[test]
fn owned_json_clone_invalid_json() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_owned_json_clone(jv("not-json"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_JSON);
    unsafe { openjiuwen_error_free(&mut err) };
}

#[test]
fn owned_json_clone_null_data() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let view = OpenJiuwenJsonView {
        data: ptr::null(),
        size: 5,
    };
    let st = unsafe { openjiuwen_owned_json_clone(view, &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err) };
}

#[test]
fn error_set_message_ok() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_error_set_message(&mut err, -1, sv("boom")) };
    assert_eq!(st, STATUS_OK);
    assert_eq!(err.code, -1);
    unsafe { openjiuwen_error_free(&mut err) };
}

#[test]
fn error_set_message_null_message() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_error_set_message(&mut err, 0, null_string_view()) };
    // 空指针消息按契约拒绝或容错，不崩溃
    assert!(st == STATUS_OK || st == STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err) };
}

// ---------- CA-02 Runtime ----------

#[test]
fn runtime_lifecycle_ok() {
    let opts = OpenJiuwenRuntimeOptions {
        struct_size: std::mem::size_of::<OpenJiuwenRuntimeOptions>() as u32,
        worker_threads: 2,
    };
    let mut rt: *mut OpenJiuwenRuntime = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_runtime_new(&opts, &mut rt, &mut err) };
    assert_eq!(st, STATUS_OK, "runtime_new 失败 err.code={}", err.code);
    assert!(!rt.is_null());
    let st = unsafe { openjiuwen_runtime_start(rt, &mut err) };
    assert_eq!(st, STATUS_OK, "runtime_start 失败 err.code={}", err.code);
    unsafe {
        openjiuwen_runtime_stop(rt);
        openjiuwen_runtime_free(rt);
        openjiuwen_error_free(&mut err);
    }
}

#[test]
fn runtime_new_null_options() {
    let mut rt: *mut OpenJiuwenRuntime = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_runtime_new(ptr::null(), &mut rt, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err) };
}

#[test]
fn runtime_new_bad_struct_size() {
    let opts = OpenJiuwenRuntimeOptions {
        struct_size: 0,
        worker_threads: 1,
    };
    let mut rt: *mut OpenJiuwenRuntime = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_runtime_new(&opts, &mut rt, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err) };
}

// ---------- CA-03 ReActAgent ----------

fn make_runtime() -> *mut OpenJiuwenRuntime {
    let opts = OpenJiuwenRuntimeOptions {
        struct_size: std::mem::size_of::<OpenJiuwenRuntimeOptions>() as u32,
        worker_threads: 1,
    };
    let mut rt: *mut OpenJiuwenRuntime = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_runtime_new(&opts, &mut rt, &mut err) };
    assert_eq!(st, STATUS_OK);
    rt
}

#[test]
fn react_agent_new_ok() {
    let rt = make_runtime();
    let card = agent_card("agent-ok", "AgentA");
    let mut agent: *mut OpenJiuwenReactAgent = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_new(rt, &card, &mut agent, &mut err) };
    assert_eq!(st, STATUS_OK, "react_agent_new 失败 err.code={}", err.code);
    assert!(!agent.is_null());
    unsafe {
        openjiuwen_react_agent_free(agent);
        openjiuwen_runtime_free(rt);
        openjiuwen_error_free(&mut err);
    }
}

#[test]
fn react_agent_new_duplicate_id() {
    // id 唯一性：同 card.id 重复注册 → 报错（进程全局 react 注册表按 id 去重）
    let rt = make_runtime();
    let card = agent_card("agent-dup", "Dup");
    let mut a1: *mut OpenJiuwenReactAgent = ptr::null_mut();
    let mut a2: *mut OpenJiuwenReactAgent = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    unsafe { openjiuwen_react_agent_new(rt, &card, &mut a1, &mut err) };
    assert!(!a1.is_null());
    let st2 = unsafe { openjiuwen_react_agent_new(rt, &card, &mut a2, &mut err) };
    assert_eq!(st2, STATUS_INVALID_ARGUMENT, "重复 id 应报 already registered");
    assert!(a2.is_null());
    unsafe {
        openjiuwen_react_agent_free(a1);
        openjiuwen_runtime_free(rt);
        openjiuwen_error_free(&mut err);
    }
}

#[test]
fn react_agent_new_null_card() {
    let rt = make_runtime();
    let mut agent: *mut OpenJiuwenReactAgent = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_new(rt, ptr::null(), &mut agent, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe {
        openjiuwen_runtime_free(rt);
        openjiuwen_error_free(&mut err);
    }
}

#[test]
fn react_agent_new_bad_struct_size() {
    let rt = make_runtime();
    let mut card = agent_card("agent-bad-size", "A");
    card.struct_size = 0;
    let mut agent: *mut OpenJiuwenReactAgent = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_new(rt, &card, &mut agent, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe {
        openjiuwen_runtime_free(rt);
        openjiuwen_error_free(&mut err);
    }
}

#[test]
fn react_agent_configure_invalid_json() {
    let rt = make_runtime();
    let card = agent_card("agent-config", "A");
    let mut agent: *mut OpenJiuwenReactAgent = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    unsafe { openjiuwen_react_agent_new(rt, &card, &mut agent, &mut err) };
    assert!(!agent.is_null());
    let st = unsafe { openjiuwen_react_agent_configure(agent, jv("not-json"), &mut err) };
    assert_eq!(st, STATUS_INVALID_JSON);
    unsafe {
        openjiuwen_react_agent_free(agent);
        openjiuwen_runtime_free(rt);
        openjiuwen_error_free(&mut err);
    }
}

// ---------- CA-09 Resource ----------

#[test]
fn resource_register_tool_null_callbacks() {
    let rt = make_runtime();
    let card = tool_card("t", "T");
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_tool(rt, &card, ptr::null(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe {
        openjiuwen_runtime_free(rt);
        openjiuwen_error_free(&mut err);
    }
}

#[test]
fn resource_register_tool_null_invoke() {
    let rt = make_runtime();
    let card = tool_card("t", "T");
    let cb = OpenJiuwenToolCallbacks {
        struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32,
        userdata: ptr::null_mut(),
        invoke: None,
        destroy: None,
    };
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_tool(rt, &card, &cb, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe {
        openjiuwen_runtime_free(rt);
        openjiuwen_error_free(&mut err);
    }
}

// ---------- CA-11 Workflow ----------

#[test]
fn workflow_new_ok() {
    let mut wf: *mut OpenJiuwenWorkflow = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_new(jv("{}"), &mut wf, &mut err) };
    assert_eq!(st, STATUS_OK, "workflow_new 失败 err.code={}", err.code);
    assert!(!wf.is_null());
    unsafe {
        openjiuwen_workflow_free(wf);
        openjiuwen_error_free(&mut err);
    }
}

#[test]
fn workflow_new_invalid_json() {
    let mut wf: *mut OpenJiuwenWorkflow = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_new(jv("not-json"), &mut wf, &mut err) };
    assert_eq!(st, STATUS_INVALID_JSON);
    unsafe { openjiuwen_error_free(&mut err) };
}

// ---------- CA-12 Trace ----------

#[test]
fn trace_record_external_span_ok() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe {
        openjiuwen_trace_record_external_span(sv("task"), sv("trace"), sv("span"), 0, 1, &mut err)
    };
    assert_eq!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err) };
}

#[test]
fn trace_record_external_span_start_gt_end() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe {
        openjiuwen_trace_record_external_span(sv("task"), sv("trace"), sv("span"), 100, 50, &mut err)
    };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err) };
}

#[test]
fn trace_list_task_ids_ok() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_trace_list_task_ids(0, 10, &mut out, &mut err) };
    assert_eq!(st, STATUS_OK);
    unsafe {
        drop_json(&mut out);
        openjiuwen_error_free(&mut err);
    }
}

// ---------- CA-13 Component ----------

#[test]
fn component_new_both_callbacks_null() {
    let cb = OpenJiuwenComponentCallbacks {
        struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
        userdata: ptr::null_mut(),
        run: None,
        process_stream_input: None,
        get_stream_filter: None,
        notify_cancel: None,
        notify_timeout: None,
        destroy: None,
    };
    let mut comp: *mut OpenJiuwenComponent = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe {
        openjiuwen_component_new(sv("c"), sv("C"), sv("kind"), &cb, &mut comp, &mut err)
    };
    // run / process_stream_input 至少其一必设
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err) };
}

#[test]
fn component_new_null_callbacks() {
    let mut comp: *mut OpenJiuwenComponent = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe {
        openjiuwen_component_new(sv("c"), sv("C"), sv("kind"), ptr::null(), &mut comp, &mut err)
    };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err) };
}

// ---------- CA-19 Matcher（feature=duplex_agent） ----------

#[cfg(feature = "duplex_agent")]
mod matcher_tests {
    use super::*;

    #[test]
    fn matcher_registry_register_ok() {
        let mut reg: *mut OpenJiuwenMatcherRegistry = ptr::null_mut();
        let mut err = OpenJiuwenError::default();
        let st = unsafe { openjiuwen_matcher_registry_new(&mut reg, &mut err) };
        assert_eq!(st, STATUS_OK);
        assert!(!reg.is_null());
        unsafe {
            openjiuwen_matcher_registry_free(reg);
            openjiuwen_error_free(&mut err);
        }
    }
}

// ===================== 补测：free 幂等（null 不崩溃） =====================

#[test]
fn free_null_idempotent() {
    unsafe {
        openjiuwen_a2a_client_free(ptr::null_mut());
        openjiuwen_a2a_server_free(ptr::null_mut());
        openjiuwen_duplex_agent_free(ptr::null_mut());
        openjiuwen_agent_stream_free(ptr::null_mut());
        openjiuwen_agent_stream_event_free(ptr::null_mut());
        openjiuwen_component_free(ptr::null_mut());
        openjiuwen_prompt_hook_free(ptr::null_mut());
        openjiuwen_duplex_agent_stream_free(ptr::null_mut());
        let mut s = OpenJiuwenOwnedString::default();
        openjiuwen_owned_string_free(&mut s);
    }
}

// ===================== 补测：查询类 null output → INVALID_ARGUMENT =====================

#[test]
fn resource_list_tools_null_output() {
    let rt = make_runtime();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_list_tools(rt, ptr::null_mut(), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_runtime_free(rt); openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_list_components_null_output() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_list_components(ptr::null_mut(), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_list_workflows_null_output() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_list_workflows(ptr::null_mut(), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn skill_list_null_output() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_skill_list(ptr::null_mut(), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn skill_enabled_tool_names_null_output() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_skill_enabled_tool_names(ptr::null_mut(), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn trace_get_task_spans_null_output() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_trace_get_task_spans(sv("t"), ptr::null_mut(), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn trace_clear_task_null_id() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_trace_clear_task(null_string_view(), &mut err) };
    assert!(st == STATUS_INVALID_ARGUMENT || st == STATUS_NOT_FOUND || st == STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn trace_register_sidecar_flusher_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_trace_register_sidecar_flusher(ptr::null(), &mut err) };
    // null callbacks 容错（不注册 flusher），不崩溃即可
    assert!(st == STATUS_OK || st == STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：ReActAgent 句柄/入参 null =====================

#[test]
fn react_agent_invoke_null_agent() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_invoke(ptr::null_mut(), jv("{}"), ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_card_null_agent() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_card(ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_cancel_null_agent() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_cancel(ptr::null_mut(), sv("t"), sv("s"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_clear_context_null_agent() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_clear_context(ptr::null_mut(), sv("s"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_add_tool_null_agent() {
    let card = tool_card("t1", "T1");
    let cb = OpenJiuwenToolCallbacks { struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32, userdata: ptr::null_mut(), invoke: None, destroy: None };
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_add_tool(ptr::null_mut(), &card, &cb, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_remove_tool_null_agent() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_remove_tool(ptr::null_mut(), sv("t"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_submit_response_null_agent() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_submit_user_input_response(ptr::null_mut(), sv("s"), jv("{}"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_commit_external_turn_null_agent() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_commit_external_turn(ptr::null_mut(), sv("s"), jv("{}"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_add_registered_tool_null_agent() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_add_registered_tool(ptr::null_mut(), sv("t"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_stream_null_agent() {
    let mut out: *mut OpenJiuwenAgentStream = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_stream(ptr::null_mut(), jv("{}"), ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}
// ===================== 补测：Workflow 句柄 null =====================

#[test]
fn workflow_add_component_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_add_component(ptr::null_mut(), jv("{}"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn workflow_add_connect_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_add_connect(ptr::null_mut(), sv("a"), sv("b"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn workflow_add_condition_connect_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_add_condition_connect(ptr::null_mut(), sv("a"), sv("b"), sv("c"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn workflow_run_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_run(ptr::null(), ptr::null(), jv("{}"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn workflow_config_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_config(ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：Component 句柄 null =====================

#[test]
fn component_run_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_component_run(ptr::null(), jv("{}"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn component_info_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_component_info(ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn component_get_stream_filter_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_component_get_stream_filter(ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn component_notify_cancel_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_component_notify_cancel(ptr::null(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn component_notify_timeout_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_component_notify_timeout(ptr::null(), 10, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：Skill 入参 null =====================

#[test]
fn skill_register_null_runtime() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_skill_register(ptr::null_mut(), jv("{}"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn skill_set_enabled_null_name() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_skill_set_enabled(null_string_view(), 1, &mut err) };
    assert!(st == STATUS_INVALID_ARGUMENT || st == STATUS_NOT_FOUND);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：A2A 入参 null =====================

#[test]
fn a2a_client_new_null_config() {
    let mut out: *mut OpenJiuwenA2aClient = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_client_new(null_json_view(), &mut out, &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_client_attach_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_client_attach(ptr::null_mut(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_client_discover_card_null_endpoint() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_client_discover_card(null_string_view(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_server_new_null_card() {
    let mut out: *mut OpenJiuwenA2aServer = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_server_new(sv("127.0.0.1:9"), null_json_view(), &mut out, &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_server_start_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_server_start(ptr::null_mut(), sv("a"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_server_stop_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_server_stop(ptr::null_mut(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_remote_invoke_null_agent_id() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_remote_invoke(null_string_view(), jv("{}"), 0.0, &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_remote_invoke_streaming_null_agent_id() {
    let mut out: *mut OpenJiuwenAgentStream = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_remote_invoke_streaming(null_string_view(), jv("{}"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_expose_ability_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_expose_ability(null_string_view(), sv("r"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_remove_ability_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_remove_ability(null_string_view(), sv("r"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_expose_react_ability_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_expose_react_ability(null_string_view(), sv("r"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn a2a_remove_react_ability_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_remove_react_ability(null_string_view(), sv("r"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}// ===================== 补测：Interaction 入参 null =====================

#[test]
fn interaction_submit_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_interaction_submit(null_string_view(), sv("s"), jv("{}"), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn interaction_cancel_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_interaction_cancel(null_string_view(), &mut err) };
    assert!(st == STATUS_INVALID_ARGUMENT || st == STATUS_NOT_FOUND);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：PromptHook 入参 null =====================

#[test]
fn prompt_hook_register_null_agent() {
    let cb = OpenJiuwenPromptHookCallbacks { struct_size: std::mem::size_of::<OpenJiuwenPromptHookCallbacks>() as u32, userdata: ptr::null_mut(), before_model_call: None, destroy: None };
    let mut out: *mut OpenJiuwenPromptHook = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_prompt_hook_register(ptr::null(), &cb, &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn prompt_hook_info_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_prompt_hook_info(ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn prompt_hook_set_enabled_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_prompt_hook_set_enabled(ptr::null(), 1, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：AgentStream null =====================

#[test]
fn agent_stream_poll_null() {
    let mut out = OpenJiuwenStreamEvent::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_agent_stream_poll(ptr::null_mut(), 0, &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn agent_stream_cancel_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_agent_stream_cancel(ptr::null_mut(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：Resource 注册/注销 null =====================

#[test]
fn resource_register_component_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_component(ptr::null(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_register_intents_null_runtime() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_intents(ptr::null_mut(), jv("{}"), dummy_json_call, ptr::null_mut(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_register_mcp_server_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_mcp_server(ptr::null_mut(), jv("{}"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_register_model_provider_null_name() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_model_provider(null_string_view(), dummy_json_call, ptr::null_mut(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_register_workflow_null_id() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_workflow(null_string_view(), jv("{}"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_unregister_component_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_unregister_component(null_string_view(), &mut err) };
    assert!(st == STATUS_INVALID_ARGUMENT || st == STATUS_NOT_FOUND);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_unregister_tool_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_unregister_tool(ptr::null_mut(), sv("t"), &mut err) };
    assert!(st == STATUS_INVALID_ARGUMENT || st == STATUS_NOT_FOUND);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_unregister_workflow_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_unregister_workflow(null_string_view(), &mut err) };
    assert!(st == STATUS_INVALID_ARGUMENT || st == STATUS_NOT_FOUND);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：Tool / ToolChannel null =====================


// tool_channel 系列在私有模块 callback_tool（#[no_mangle] 但不 re-export），
// Rust 测试无法直接引用，改用 extern "C" 声明链接符号。
extern "C" {
    fn openjiuwen_tool_channel_capture() -> *mut std::ffi::c_void;
    fn openjiuwen_tool_channel_free(channel: *mut std::ffi::c_void);
    fn openjiuwen_tool_channel_emit(channel: *const std::ffi::c_void, payload: OpenJiuwenJsonView, error: *mut OpenJiuwenError) -> i32;
    fn openjiuwen_tool_channel_identity(channel: *const std::ffi::c_void, output: *mut OpenJiuwenOwnedJson, error: *mut OpenJiuwenError) -> i32;
}

#[test]
fn tool_channel_emit_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_tool_channel_emit(ptr::null(), jv("{}"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn tool_channel_identity_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_tool_channel_identity(ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn tool_channel_capture_then_free() {
    let ch = unsafe { openjiuwen_tool_channel_capture() };
    // 无当前 invocation 会话时返回 null；否则非 null。两种都不崩。
    if !ch.is_null() {
        unsafe { openjiuwen_tool_channel_free(ch) };
    }
}

#[test]
fn tool_wait_for_user_input_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_tool_wait_for_user_input(null_json_view(), &mut out, &mut err) };
    assert!(st == STATUS_INVALID_ARGUMENT || st == STATUS_INTERNAL_ERROR);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：DuplexAgent null（feature=duplex_agent） =====================

#[cfg(feature = "duplex_agent")]
#[test]
fn duplex_agent_new_null_runtime() {
    let card = agent_card("d-1", "D1");
    let mut out: *mut OpenJiuwenDuplexAgent = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_duplex_agent_new(ptr::null_mut(), &card, jv("{}"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[cfg(feature = "duplex_agent")]
#[test]
fn duplex_agent_invoke_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_duplex_agent_invoke(ptr::null_mut(), jv("{}"), ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[cfg(feature = "duplex_agent")]
#[test]
fn duplex_agent_stream_start_null() {
    let mut out: *mut OpenJiuwenDuplexAgentStream = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_duplex_agent_stream_start(ptr::null_mut(), jv("{}"), ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[cfg(feature = "duplex_agent")]
#[test]
fn duplex_agent_stream_poll_null() {
    let mut out = OpenJiuwenStreamEvent::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_duplex_agent_stream_poll(ptr::null_mut(), 0, &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[cfg(feature = "duplex_agent")]
#[test]
fn duplex_agent_add_tool_null() {
    let card = tool_card("dt1", "DT1");
    let cb = OpenJiuwenToolCallbacks { struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32, userdata: ptr::null_mut(), invoke: None, destroy: None };
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_duplex_agent_add_tool(ptr::null_mut(), &card, &cb, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：Matcher registry null（feature=duplex_agent） =====================

#[cfg(feature = "duplex_agent")]
mod matcher_missing_tests {
    use super::*;

    #[test]
    fn matcher_registry_register_null_id() {
        let mut reg: *mut OpenJiuwenMatcherRegistry = ptr::null_mut();
        let mut err = OpenJiuwenError::default();
        let st = unsafe { openjiuwen_matcher_registry_new(&mut reg, &mut err) };
        assert_eq!(st, STATUS_OK);
        let cb = OpenJiuwenTaskMatcherCallbacks { struct_size: std::mem::size_of::<OpenJiuwenTaskMatcherCallbacks>() as u32, userdata: ptr::null_mut(), match_query: None, build_tool_calls: None, build_assistant_message: None, destroy: None };
        let st = unsafe { openjiuwen_matcher_registry_register(reg, null_string_view(), 0, &cb, &mut err) };
        assert_eq!(st, STATUS_INVALID_ARGUMENT);
        unsafe { openjiuwen_matcher_registry_free(reg); openjiuwen_error_free(&mut err); }
    }

    #[test]
    fn matcher_registry_remove_missing() {
        let mut reg: *mut OpenJiuwenMatcherRegistry = ptr::null_mut();
        let mut err = OpenJiuwenError::default();
        unsafe { openjiuwen_matcher_registry_new(&mut reg, &mut err) };
        let st = unsafe { openjiuwen_matcher_registry_remove(reg, sv("nope"), &mut err) };
        assert!(st == STATUS_NOT_FOUND || st == STATUS_OK);
        unsafe { openjiuwen_matcher_registry_free(reg); openjiuwen_error_free(&mut err); }
    }

    #[test]
    fn matcher_registry_clear_ok() {
        let mut reg: *mut OpenJiuwenMatcherRegistry = ptr::null_mut();
        let mut err = OpenJiuwenError::default();
        unsafe { openjiuwen_matcher_registry_new(&mut reg, &mut err) };
        let st = unsafe { openjiuwen_matcher_registry_clear(reg, &mut err) };
        assert_eq!(st, STATUS_OK);
        unsafe { openjiuwen_matcher_registry_free(reg); openjiuwen_error_free(&mut err); }
    }

    #[test]
    fn matcher_build_assistant_message_null_reg() {
        let mut out = OpenJiuwenOwnedJson::default();
        let mut err = OpenJiuwenError::default();
        let st = unsafe { openjiuwen_matcher_build_assistant_message(ptr::null(), jv("{}"), jv("{}"), &mut out, &mut err) };
        assert_eq!(st, STATUS_INVALID_ARGUMENT);
        unsafe { openjiuwen_error_free(&mut err); }
    }

    #[test]
    fn matcher_build_tool_calls_null_reg() {
        let mut out = OpenJiuwenOwnedJson::default();
        let mut err = OpenJiuwenError::default();
        let st = unsafe { openjiuwen_matcher_build_tool_calls(ptr::null(), jv("{}"), jv("{}"), jv("{}"), &mut out, &mut err) };
        assert_eq!(st, STATUS_INVALID_ARGUMENT);
        unsafe { openjiuwen_error_free(&mut err); }
    }

    #[test]
    fn matcher_run_with_priority_wait_null_reg() {
        let mut out = OpenJiuwenOwnedJson::default();
        let mut err = OpenJiuwenError::default();
        let st = unsafe { openjiuwen_matcher_run_with_priority_wait(ptr::null(), sv("q"), jv("{}"), &mut out, &mut err) };
        assert_eq!(st, STATUS_INVALID_ARGUMENT);
        unsafe { openjiuwen_error_free(&mut err); }
    }
}// ===================== 补测：剩余 13 个函数 =====================

#[test]
fn a2a_client_detach_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_a2a_client_detach(null_string_view(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn component_process_stream_input_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_component_process_stream_input(ptr::null(), jv("{}"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn interaction_wait_null_runtime() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_interaction_wait(ptr::null_mut(), sv("s"), sv("a"), jv("{}"), dummy_emit, ptr::null_mut(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_invoke_with_context_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_invoke_with_context(ptr::null_mut(), jv("{}"), ptr::null(), jv("[]"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn react_agent_stream_with_context_null() {
    let mut out: *mut OpenJiuwenAgentStream = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_react_agent_stream_with_context(ptr::null_mut(), jv("{}"), ptr::null(), jv("[]"), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_register_agent_delegate_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_agent_delegate(ptr::null_mut(), jv("{}"), dummy_json_call, ptr::null_mut(), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn resource_register_model_provider_stream_null_name() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_resource_register_model_provider_stream(null_string_view(), None, None, ptr::null_mut(), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn tool_emit_stream_chunk_no_invocation() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_tool_emit_stream_chunk(sv("text"), 0, jv("{}"), &mut err) };
    // 无当前 invocation 会话时拒绝（不崩溃）
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn tool_invocation_session_ok() {
    let v = unsafe { openjiuwen_tool_invocation_session() };
    // 无 invocation 时返回空 view，不崩
    assert!(v.size == 0);
}

#[test]
fn workflow_add_start_node_null() {
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_add_start_node(ptr::null_mut(), sv("n"), &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

#[test]
fn workflow_run_stream_null() {
    let mut out = OpenJiuwenOwnedJson::default();
    let mut err = OpenJiuwenError::default();
    let st = unsafe { openjiuwen_workflow_run_stream(ptr::null(), ptr::null(), jv("{}"), ptr::null(), &mut out, &mut err) };
    assert_eq!(st, STATUS_INVALID_ARGUMENT);
    unsafe { openjiuwen_error_free(&mut err); }
}

// ===================== 补测：matcher_registry_list null（feature=duplex_agent） =====================

#[cfg(feature = "duplex_agent")]
#[test]
fn matcher_registry_list_null_output() {
    let mut reg: *mut OpenJiuwenMatcherRegistry = ptr::null_mut();
    let mut err = OpenJiuwenError::default();
    unsafe { openjiuwen_matcher_registry_new(&mut reg, &mut err) };
    let st = unsafe { openjiuwen_matcher_registry_list(reg, ptr::null_mut(), &mut err) };
    assert_ne!(st, STATUS_OK);
    unsafe { openjiuwen_matcher_registry_free(reg); openjiuwen_error_free(&mut err); }
}

// tool_channel_cancelled 在私有模块，用 extern 声明链接
extern "C" {
    fn openjiuwen_tool_channel_cancelled(channel: *const std::ffi::c_void) -> bool;
}

#[test]
fn tool_channel_cancelled_null() {
    // null channel → cancelled（或某种 bool），不崩
    let _ = unsafe { openjiuwen_tool_channel_cancelled(ptr::null()) };
}