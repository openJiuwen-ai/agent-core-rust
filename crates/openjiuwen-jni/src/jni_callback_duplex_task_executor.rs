//! JNI wrapper: Java {@code JniDuplexTaskExecutor} → rust {@code DuplexTaskExecutor}.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use async_trait::async_trait;
use jni::objects::{GlobalRef, JString, JValue};
use openjiuwen_core::controller::modules::task_executor::{CancelCheckResult, PauseCheckResult};
use openjiuwen_core::controller::modules::task_manager::AsyncTaskManager;
use openjiuwen_core::controller::schema::controller_output::ControllerOutputChunk;
use openjiuwen_core::controller::task::TaskFilter;
use openjiuwen_core::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor;
use openjiuwen_core::session::agent_session::TaskScopedAgentSessionApi;

pub struct JniDuplexTaskExecutorBridge {
    executor_ref: Arc<GlobalRef>,
    task_manager: Arc<AsyncTaskManager>,
}

impl JniDuplexTaskExecutorBridge {
    pub fn new(executor_ref: GlobalRef, task_manager: Arc<AsyncTaskManager>) -> Self {
        Self {
            executor_ref: Arc::new(executor_ref),
            task_manager,
        }
    }

    fn call_execute_ability(&self, task_id: &str, session_id: &str, task_json: &str) -> String {
        Self::call_string3(
            &self.executor_ref,
            "executeAbility",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            task_id,
            session_id,
            task_json,
        )
    }

    fn call_string2(&self, method: &str, task_id: &str, session_id: &str) -> String {
        Self::call_string2_static(
            &self.executor_ref,
            method,
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            task_id,
            session_id,
        )
    }

    fn call_bool2(&self, method: &str, task_id: &str, session_id: &str) -> bool {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return false;
        }
        let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
            return false;
        };
        let Ok(mut env) = vm.attach_current_thread_permanently() else {
            return false;
        };
        let Ok(j_task) = env.new_string(task_id) else {
            return false;
        };
        let Ok(j_session) = env.new_string(session_id) else {
            return false;
        };
        let result = env.call_method(
            self.executor_ref.as_obj(),
            method,
            "(Ljava/lang/String;Ljava/lang/String;)Z",
            &[
                JValue::Object(&j_task.into()),
                JValue::Object(&j_session.into()),
            ],
        );
        match result {
            Ok(jv) => jv.z().unwrap_or(false),
            Err(e) => {
                log::error!("JniDuplexTaskExecutor.{} failed: {}", method, e);
                let _ = env.exception_clear();
                false
            }
        }
    }

    fn call_string2_static(
        executor_ref: &GlobalRef,
        method: &str,
        sig: &str,
        a: &str,
        b: &str,
    ) -> String {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return String::new();
        }
        let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
            return String::new();
        };
        let Ok(mut env) = vm.attach_current_thread_permanently() else {
            return String::new();
        };
        let Ok(j_a) = env.new_string(a) else {
            return String::new();
        };
        let Ok(j_b) = env.new_string(b) else {
            return String::new();
        };
        let result = env.call_method(
            executor_ref.as_obj(),
            method,
            sig,
            &[
                JValue::Object(&j_a.into()),
                JValue::Object(&j_b.into()),
            ],
        );
        match result {
            Ok(jv) => match jv.l() {
                Ok(obj) => {
                    let js = JString::from(obj);
                    env.get_string(&js).map(|s| s.into()).unwrap_or_default()
                }
                Err(_) => String::new(),
            },
            Err(e) => {
                log::error!("JniDuplexTaskExecutor.{} failed: {}", method, e);
                let _ = env.exception_clear();
                String::new()
            }
        }
    }

    fn call_string3(
        executor_ref: &GlobalRef,
        method: &str,
        sig: &str,
        a: &str,
        b: &str,
        c: &str,
    ) -> String {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return String::new();
        }
        let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
            return String::new();
        };
        let Ok(mut env) = vm.attach_current_thread_permanently() else {
            return String::new();
        };
        let Ok(j_a) = env.new_string(a) else {
            return String::new();
        };
        let Ok(j_b) = env.new_string(b) else {
            return String::new();
        };
        let Ok(j_c) = env.new_string(c) else {
            return String::new();
        };
        let result = env.call_method(
            executor_ref.as_obj(),
            method,
            sig,
            &[
                JValue::Object(&j_a.into()),
                JValue::Object(&j_b.into()),
                JValue::Object(&j_c.into()),
            ],
        );
        match result {
            Ok(jv) => match jv.l() {
                Ok(obj) => {
                    let js = JString::from(obj);
                    env.get_string(&js).map(|s| s.into()).unwrap_or_default()
                }
                Err(_) => String::new(),
            },
            Err(e) => {
                log::error!("JniDuplexTaskExecutor.{} failed: {}", method, e);
                let _ = env.exception_clear();
                String::new()
            }
        }
    }

    fn parse_can_result(raw: &str) -> (bool, String) {
        let v: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
        let can = v.get("can").and_then(|x| x.as_bool()).unwrap_or(false);
        let reason = v
            .get("reason")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        (can, reason)
    }
}

#[async_trait]
impl DuplexTaskExecutor for JniDuplexTaskExecutorBridge {
    async fn execute_ability(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<Vec<ControllerOutputChunk>, String> {
        let session_id = session.session_id().to_string();
        let task_json = match self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
        {
            Ok(tasks) if !tasks.is_empty() => {
                serde_json::to_string(&tasks[0]).unwrap_or_else(|_| "{}".into())
            }
            _ => "{}".to_string(),
        };
        let result_str = tokio::task::block_in_place(|| {
            self.call_execute_ability(task_id, &session_id, &task_json)
        });
        serde_json::from_str(&result_str).map_err(|e| {
            format!(
                "JniDuplexTaskExecutor.executeAbility bad JSON for task {}: {}",
                task_id, e
            )
        })
    }

    async fn can_pause(&self, task_id: &str, session_id: &str) -> PauseCheckResult {
        let raw = tokio::task::block_in_place(|| self.call_string2("canPause", task_id, session_id));
        let (can, reason) = Self::parse_can_result(&raw);
        PauseCheckResult::new(can, reason)
    }

    async fn pause(&self, task_id: &str, session_id: &str) -> bool {
        tokio::task::block_in_place(|| self.call_bool2("pause", task_id, session_id))
    }

    async fn can_cancel(&self, task_id: &str, session_id: &str) -> CancelCheckResult {
        let raw =
            tokio::task::block_in_place(|| self.call_string2("canCancel", task_id, session_id));
        let (can, reason) = Self::parse_can_result(&raw);
        CancelCheckResult::new(can, reason)
    }

    async fn cancel(&self, task_id: &str, session_id: &str) -> bool {
        tokio::task::block_in_place(|| self.call_bool2("cancel", task_id, session_id))
    }
}
