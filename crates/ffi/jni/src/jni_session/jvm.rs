//! JNI 会话共用的线程附着、引用和结果交付。
use super::*;
use jni::objects::JValue;
use std::sync::OnceLock;

static JAVA: OnceLock<(jni::JavaVM, GlobalRef)> = OnceLock::new();

pub(super) struct JavaRef {
    pub(super) inner: GlobalRef,
}

impl Drop for JavaRef {
    fn drop(&mut self) {
        // 最后一个引用可能由仅负责计时的 Tokio 线程释放。先附着该线程，
        // 避免每销毁一个回调都由 jni 临时附着再分离。
        if let Some((vm, _)) = JAVA.get() {
            let _ = vm.attach_current_thread_as_daemon();
        }
    }
}

pub(super) fn initialize(env: &mut JNIEnv, class: &JClass) -> jni::errors::Result<()> {
    let _ = JAVA.set((env.get_java_vm()?, env.new_global_ref(class)?));
    Ok(())
}

pub(super) fn java<T>(
    call: impl FnOnce(&mut JNIEnv, &JClass) -> jni::errors::Result<T>,
) -> BridgeResult<T> {
    let (vm, class) = JAVA.get().ok_or("missing session JVM")?;
    let mut env = vm
        .attach_current_thread_as_daemon()
        .map_err(|e| e.to_string())?;
    let class: &JClass = class.as_obj().into();
    env.with_local_frame(24, |env| call(env, class))
        .map_err(|error| {
            let _ = env.exception_clear();
            format!("session callback: {error}")
        })
}

// 仅在独立的阻塞任务入口处理复用线程上遗留的异常。同步 JNI 调用仍由调用方处理异常。
pub(super) fn finish_on_worker(out: Arc<JavaRef>, result: BridgeResult<Value>) {
    if let Some(env) = JAVA.get().and_then(|(vm, _)| vm.get_env().ok()) {
        if env.exception_check().unwrap_or(false) {
            match env.exception_clear() {
                Ok(()) => log::warn!("交付双工会话回执前已清理异步线程遗留的 Java 异常"),
                Err(error) => log::warn!("清理异步线程遗留异常失败: {error}"),
            }
        }
    }
    finish(out, result);
}

pub(super) fn finish(out: Arc<JavaRef>, result: BridgeResult<Value>) {
    let success = result.is_ok();
    let text = match result {
        Ok(value) => value.to_string(),
        Err(reason) => reason,
    };
    let result = java(|env, class| {
        let body = JObject::from(env.new_string(text)?);
        env.call_static_method(
            class,
            "finish",
            "(Ljava/util/concurrent/CompletableFuture;ZLjava/lang/String;)V",
            &[
                JValue::Object(out.inner.as_obj()),
                JValue::Bool(success.into()),
                JValue::Object(&body),
            ],
        )?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("Java 异步结果交付失败: {error}");
    }
}
