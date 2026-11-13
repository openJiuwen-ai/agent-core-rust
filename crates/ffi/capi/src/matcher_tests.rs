use super::*;
use std::sync::atomic::AtomicUsize;

fn sv(s: &str) -> OpenJiuwenStringView {
    OpenJiuwenStringView {
        data: s.as_ptr(),
        size: s.len(),
    }
}
fn jv(s: &str) -> OpenJiuwenJsonView {
    OpenJiuwenJsonView {
        data: s.as_ptr(),
        size: s.len(),
    }
}
unsafe fn take(out: &mut OpenJiuwenOwnedJson) -> Value {
    serde_json::from_slice(&take_owned_json(out)).unwrap()
}
struct Data {
    drops: Arc<AtomicUsize>,
    fail: bool,
}
unsafe extern "C" fn destroy(data: *mut c_void) {
    let data = Box::from_raw(data as *mut Data);
    data.drops.fetch_add(1, Ordering::SeqCst);
}
unsafe extern "C" fn query(
    data: *mut c_void,
    input: OpenJiuwenJsonView,
    out: *mut OpenJiuwenOwnedJson,
    _: *mut OpenJiuwenError,
) -> i32 {
    if (*(data as *mut Data)).fail {
        return -8;
    }
    let input = json_from_view(input).unwrap();
    write_json(out,&json!({"matched":input["query"]=="hit","matcher_id":"spoofed","priority":-100,"task_type":"tv_tool_direct","params":{"value":20}})).unwrap();
    0
}
unsafe extern "C" fn build(
    _: *mut c_void,
    input: OpenJiuwenJsonView,
    out: *mut OpenJiuwenOwnedJson,
    _: *mut OpenJiuwenError,
) -> i32 {
    let input = json_from_view(input).unwrap();
    write_json(out,&json!([{"id":"c1","name":"volume","arguments":{"value":input["result"]["params"]["value"]}}])).unwrap();
    0
}
unsafe extern "C" fn message(
    _: *mut c_void,
    input: OpenJiuwenJsonView,
    out: *mut OpenJiuwenOwnedJson,
    _: *mut OpenJiuwenError,
) -> i32 {
    let input = json_from_view(input).unwrap();
    write_json(
        out,
        &json!({"role":"assistant","content":"custom","tool_calls":input["tool_calls"]}),
    )
    .unwrap();
    0
}
unsafe fn register(
    reg: *mut OpenJiuwenMatcherRegistry,
    id: &str,
    priority: i32,
    fail: bool,
    custom: bool,
    drops: Arc<AtomicUsize>,
) {
    let callbacks = OpenJiuwenTaskMatcherCallbacks {
        struct_size: std::mem::size_of::<OpenJiuwenTaskMatcherCallbacks>() as u32,
        userdata: Box::into_raw(Box::new(Data { drops, fail })) as *mut _,
        match_query: Some(query),
        build_tool_calls: Some(build),
        build_assistant_message: if custom { Some(message) } else { None },
        destroy: Some(destroy),
    };
    assert_eq!(
        openjiuwen_matcher_registry_register(
            reg,
            sv(id),
            priority,
            &callbacks,
            std::ptr::null_mut()
        ),
        0
    );
}

#[test]
fn priority_build_defaults_and_stale_registration() {
    unsafe {
        let mut reg = std::ptr::null_mut();
        let mut out = OpenJiuwenOwnedJson::default();
        let drops = Arc::new(AtomicUsize::new(0));
        assert_eq!(
            openjiuwen_matcher_registry_new(&mut reg, std::ptr::null_mut()),
            0
        );
        register(reg, "low", 10, false, false, drops.clone());
        register(reg, "first", 1, false, false, drops.clone());
        register(reg, "same", 1, false, false, drops.clone());
        let context = r#"{"session_id":"matcher-priority","extra":{"screen":"home"}}"#;
        assert_eq!(
            openjiuwen_matcher_run_with_priority_wait(
                reg,
                sv("hit"),
                jv(context),
                &mut out,
                std::ptr::null_mut()
            ),
            0
        );
        let result = take(&mut out);
        assert_eq!(result["matcher_id"], "first");
        assert_eq!(result["priority"], 1);
        let result = result.to_string();
        let task =
            r#"{"session_id":"matcher-priority","task_id":"r1","task_type":"tv_tool_direct"}"#;
        assert_eq!(
            openjiuwen_matcher_build_tool_calls(
                reg,
                jv(&result),
                jv(context),
                jv(task),
                &mut out,
                std::ptr::null_mut()
            ),
            0
        );
        let calls = take(&mut out);
        assert_eq!(calls[0]["arguments"], r#"{"value":20}"#);
        let calls = calls.to_string();
        assert_eq!(
            openjiuwen_matcher_build_assistant_message(
                reg,
                jv(&result),
                jv(&calls),
                &mut out,
                std::ptr::null_mut()
            ),
            0
        );
        let assistant = take(&mut out);
        assert_eq!(assistant["role"], "assistant");
        assert!(assistant["content"].is_null());
        register(reg, "first", 1, false, true, drops.clone());
        assert_eq!(
            openjiuwen_matcher_build_tool_calls(
                reg,
                jv(&result),
                jv(context),
                jv(task),
                &mut out,
                std::ptr::null_mut()
            ),
            STATUS_NOT_FOUND
        );
        assert_eq!(
            openjiuwen_matcher_run_with_priority_wait(
                reg,
                sv("miss"),
                jv(context),
                &mut out,
                std::ptr::null_mut()
            ),
            0
        );
        assert_eq!(take(&mut out)["matched"], false);
        openjiuwen_matcher_registry_free(reg);
        // 全部 spawn_blocking 已完成时，所有注册状态仅释放一次。
        assert_eq!(drops.load(Ordering::SeqCst), 4);
    }
}

#[test]
fn callback_errors_and_custom_assistant_are_explicit() {
    unsafe {
        let mut reg = std::ptr::null_mut();
        let mut out = OpenJiuwenOwnedJson::default();
        let mut error = OpenJiuwenError::default();
        let drops = Arc::new(AtomicUsize::new(0));
        openjiuwen_matcher_registry_new(&mut reg, &mut error);
        register(reg, "fail", 0, true, false, drops.clone());
        assert_eq!(
            openjiuwen_matcher_run_with_priority_wait(
                reg,
                sv("hit"),
                jv(r#"{"session_id":"errors"}"#),
                &mut out,
                &mut error
            ),
            STATUS_CALLBACK_ERROR
        );
        assert!(out.data.is_null());
        clear_error(&mut error);
        openjiuwen_matcher_registry_clear(reg, &mut error);
        register(reg, "custom", 0, false, true, drops.clone());
        assert_eq!(
            openjiuwen_matcher_run_with_priority_wait(
                reg,
                sv("hit"),
                jv(r#"{"session_id":"errors"}"#),
                &mut out,
                &mut error
            ),
            0
        );
        let result = take(&mut out).to_string();
        assert_eq!(
            openjiuwen_matcher_build_assistant_message(
                reg,
                jv(&result),
                jv("[]"),
                &mut out,
                &mut error
            ),
            0
        );
        assert_eq!(take(&mut out)["content"], "custom");
        assert_eq!(
            openjiuwen_matcher_registry_list(reg, &mut out, &mut error),
            0
        );
        assert_eq!(take(&mut out).as_array().unwrap().len(), 1);
        openjiuwen_matcher_registry_remove(reg, sv("custom"), &mut error);
        openjiuwen_matcher_registry_free(reg);
        assert_eq!(drops.load(Ordering::SeqCst), 2);
        clear_error(&mut error);
    }
}

#[test]
fn failed_registration_retains_userdata_and_rejects_bad_context() {
    unsafe {
        let mut reg = std::ptr::null_mut();
        let mut out = OpenJiuwenOwnedJson::default();
        openjiuwen_matcher_registry_new(&mut reg, std::ptr::null_mut());
        let drops = Arc::new(AtomicUsize::new(0));
        let data = Box::into_raw(Box::new(Data {
            drops: drops.clone(),
            fail: false,
        }));
        let callbacks = OpenJiuwenTaskMatcherCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenTaskMatcherCallbacks>() as u32,
            userdata: data as *mut _,
            match_query: None,
            build_tool_calls: Some(build),
            build_assistant_message: None,
            destroy: Some(destroy),
        };
        assert_eq!(
            openjiuwen_matcher_registry_register(
                reg,
                sv("bad"),
                0,
                &callbacks,
                std::ptr::null_mut()
            ),
            STATUS_INVALID_ARGUMENT
        );
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(Box::from_raw(data));
        assert_eq!(
            openjiuwen_matcher_run_with_priority_wait(
                reg,
                sv("hit"),
                jv("{}"),
                &mut out,
                std::ptr::null_mut()
            ),
            STATUS_INVALID_ARGUMENT
        );
        openjiuwen_matcher_registry_free(reg);
    }
}

#[test]
fn removal_defers_destroy_until_inflight_callback_finishes() {
    unsafe {
        struct Blocking {
            started: std::sync::mpsc::Sender<()>,
            release: Mutex<std::sync::mpsc::Receiver<()>>,
            destroyed: std::sync::mpsc::Sender<()>,
        }
        unsafe extern "C" fn wait(
            data: *mut c_void,
            _: OpenJiuwenJsonView,
            out: *mut OpenJiuwenOwnedJson,
            _: *mut OpenJiuwenError,
        ) -> i32 {
            let data = &*(data as *const Blocking);
            if data.started.send(()).is_err() {
                return -1;
            }
            if data
                .release
                .lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(5))
                .is_err()
            {
                return -1;
            }
            write_json(out, &json!({"matched":false})).unwrap();
            0
        }
        unsafe extern "C" fn drop_blocking(data: *mut c_void) {
            let data = Box::from_raw(data as *mut Blocking);
            let _ = data.destroyed.send(());
        }
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (destroy_tx, destroy_rx) = std::sync::mpsc::channel();
        let mut reg = std::ptr::null_mut();
        openjiuwen_matcher_registry_new(&mut reg, std::ptr::null_mut());
        let cb = OpenJiuwenTaskMatcherCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenTaskMatcherCallbacks>() as u32,
            userdata: Box::into_raw(Box::new(Blocking {
                started: started_tx,
                release: Mutex::new(release_rx),
                destroyed: destroy_tx,
            })) as *mut _,
            match_query: Some(wait),
            build_tool_calls: Some(build),
            build_assistant_message: None,
            destroy: Some(drop_blocking),
        };
        assert_eq!(
            openjiuwen_matcher_registry_register(reg, sv("blocking"), 1, &cb, std::ptr::null_mut()),
            0
        );
        let address = reg as usize;
        let thread = std::thread::spawn(move || {
            let mut out = OpenJiuwenOwnedJson::default();
            let rc = openjiuwen_matcher_run_with_priority_wait(
                address as *const _,
                sv("hit"),
                jv(r#"{"session_id":"inflight"}"#),
                &mut out,
                std::ptr::null_mut(),
            );
            free_owned_json(&mut out);
            rc
        });
        started_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(
            openjiuwen_matcher_registry_remove(reg, sv("blocking"), std::ptr::null_mut()),
            0
        );
        assert!(matches!(
            destroy_rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        release_tx.send(()).unwrap();
        assert_eq!(thread.join().unwrap(), 0);
        destroy_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        openjiuwen_matcher_registry_free(reg);
    }
}
