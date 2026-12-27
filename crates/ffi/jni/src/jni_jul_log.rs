//! Dual logger: env_logger (stderr) + JUL bridge into the demo `run*.log`.
//!
//! Pure-Java ReactLoop / ModelCallLoggingRail write `[LLM-*]` / `[CHECKPOINT-*]`
//! via JUL. The Rust core used `log` → stderr only, so first-class HTML tabs
//! (SA-LLM / Navi-LLM / A2A) stayed empty. This installs a `log::Log` that
//! keeps stderr and mirrors first-class markers into
//! `com.openjiuwen.core.common.logging.JniJulLogBridge`.

use jni::objects::{JObject, JValue};
use log::{Level, Log, Metadata, Record};
use std::sync::atomic::Ordering;

const BRIDGE_CLASS: &str = "com/openjiuwen/core/common/logging/JniJulLogBridge";

struct DualLogger {
    inner: env_logger::Logger,
}

impl Log for DualLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.inner.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        self.inner.log(record);
        if !self.inner.enabled(record.metadata()) || record.level() > Level::Info {
            return;
        }
        let msg = format!("{}", record.args());
        if let Some(jul_target) = classify_jul_target(&msg) {
            forward_to_jul(jul_target, record.level(), &msg);
        }
    }

    fn flush(&self) {
        self.inner.flush();
    }
}

/// First-class parser tags only (keeps JUL volume comparable to Java core).
///
/// Tags must be listed here or the record is dropped before it reaches
/// `run*.log`, even though rust emitted it. Java's gold run carries
/// `[TOOL-CALL]` / `[EXECUTOR]`, so omitting them made the rust logs look as
/// if tool dispatch and task routing never happened.
fn classify_jul_target(msg: &str) -> Option<&'static str> {
    if msg.contains("[LLM-") || msg.contains("Before request chat model") {
        Some("openjiuwen.llm")
    } else if msg.contains("[TOOL-CALL]") {
        Some("openjiuwen.tool")
    } else if msg.contains("[CHECKPOINT-")
        || msg.contains("[BARGE-")
        || msg.contains("[LATE-MERGE]")
        || msg.contains("[duplex-turn]")
        || msg.contains("[RAIL-LINK]")
        || msg.contains("[DEFERRED-SETTLE]")
        || msg.contains("RustA2aExecutor:")
        || msg.contains("Dispatched local U*d")
    {
        Some("openjiuwen.agent")
    } else if msg.contains("[EXECUTOR]") {
        Some("openjiuwen.controller")
    } else if msg.contains("[A2A-") {
        Some("openjiuwen.common")
    } else {
        None
    }
}

fn forward_to_jul(target: &str, level: Level, message: &str) {
    let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
    if vm_ptr.is_null() {
        return;
    }
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
        return;
    };
    // Tokio 工作线程与进程同寿命，普通永久挂接会让独立 JVM 在主线程退出后仍保持运行。
    let Ok(mut env) = vm.attach_current_thread_as_daemon() else {
        return;
    };
    let level_name = match level {
        Level::Error => "ERROR",
        Level::Warn => "WARN",
        Level::Info => "INFO",
        Level::Debug | Level::Trace => "DEBUG",
    };
    // 复用的线程不会在每条日志后自动清理 JNI 局部引用。
    let result = env.with_local_frame(16, |env| -> jni::errors::Result<()> {
        let class = crate::helpers::find_class(env, BRIDGE_CLASS)?;
        let target = JObject::from(env.new_string(target)?);
        let level = JObject::from(env.new_string(level_name)?);
        let message = JObject::from(env.new_string(message)?);
        env.call_static_method(
            class,
            "log",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&target),
                JValue::Object(&level),
                JValue::Object(&message),
            ],
        )?;
        Ok(())
    });
    if result.is_err() {
        let _ = env.exception_clear();
    }
}

/// Install dual stderr+JUL logger. Call from `JNI_OnLoad` **after**
/// [`crate::JVM_RAW`] is set, and **instead of**
/// [`openjiuwen_core::common::logging::init`] (first logger wins).
pub fn install() {
    let inner =
        env_logger::Builder::from_env(env_logger::Env::default().filter_or("RUST_LOG", "debug"))
            .build();
    let max_level = inner.filter();
    if log::set_boxed_logger(Box::new(DualLogger { inner })).is_ok() {
        log::set_max_level(max_level);
        log::info!("openjiuwen-jni JUL dual logger installed");
    } else {
        // Another backend already won — keep whatever is installed.
        let _ = openjiuwen_core::common::logging::init();
        log::warn!("openjiuwen-jni JUL dual logger skipped (logger already set)");
    }
}
