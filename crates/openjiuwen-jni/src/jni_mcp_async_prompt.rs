//! Bridge demo `setDelegateResumeHintTemplate` (Java) into the Rust duplex
//! ability-manager prompt config.
//!
//! Demo calls `DuplexReActAgent.setDelegateResumeHintTemplate(template)`. The
//! Java prompt-config DTO was deleted (the Java-side kwargs path that carried
//! `_mcp_async_task_prompts` is dead — rust owns mcp.task); this native pushes
//! the template straight into the Rust `DuplexAbilityManager` prompt config so
//! `McpInputRespRail` builds the resume hint with the demo's customized text.

use jni::objects::{JObject, JString};
use jni::JNIEnv;

use openjiuwen_core::extension::a2a::agent_registry::get_duplex_react_agent;

/// Register `setDelegateResumeHintTemplate` on [`JniDuplexReActAgent`].
pub fn register_mcp_async_prompt_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: jni::strings::JNIString::from("setDelegateResumeHintTemplate"),
        sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
        fn_ptr: duplex_native_set_delegate_resume_hint_template as *mut std::ffi::c_void,
    }];
    if let Err(e) = env.register_native_methods("com/openjiuwen/jni/JniDuplexReActAgent", &methods)
    {
        log::error!(
            "Failed to register setDelegateResumeHintTemplate native: {}",
            e
        );
    }
}

#[no_mangle]
pub extern "system" fn duplex_native_set_delegate_resume_hint_template(
    mut env: JNIEnv,
    obj: JObject,
    template: JString,
) {
    let agent_id = crate::helpers::get_field_string(&mut env, &obj, "agentId");
    let Some(agent) = get_duplex_react_agent(&agent_id) else {
        log::warn!(
            "[BARGE-ATTR] setDelegateResumeHintTemplate miss agentId={}",
            agent_id
        );
        return;
    };
    if template.is_null() {
        log::warn!(
            "[BARGE-ATTR] setDelegateResumeHintTemplate null template agentId={}",
            agent_id
        );
        return;
    }
    let Ok(jstr) = env.get_string(&template) else {
        log::warn!(
            "[BARGE-ATTR] setDelegateResumeHintTemplate read failed agentId={}",
            agent_id
        );
        return;
    };
    let text: String = jstr.into();
    match agent.set_delegate_resume_hint_template_shared(text) {
        Ok(()) => log::info!(
            "[BARGE-ATTR] setDelegateResumeHintTemplate installed agentId={}",
            agent_id
        ),
        Err(e) => log::warn!(
            "[BARGE-ATTR] setDelegateResumeHintTemplate rejected agentId={}: {}",
            agent_id,
            e
        ),
    }
}
