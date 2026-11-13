//! T3 全链路：真实 ReActAgent + MemoryRail + PluginMemoryProvider + 真实记忆插件动态库（host 档）。
//!
//! ```text
//! # 1. 在 jiuwen-memory 编插件
//! cargo build -p jiuwen-memory-host-jiuwen-core-plugin-for-mem0
//! # 2. 在 jiuwen-core 跑本例
//! cargo run -p openjiuwen-core --example memory_plugin_e2e
//! ```
//!
//! 插件路径：优先读环境变量 `JIUWEN_MEMORY_PLUGIN`；没设时用默认位置
//! `<jiuwen-core 同级>/jiuwen-memory/target/debug/libjiuwen_memory_mem0.{dylib,so,dll}`。
//!
//! 判据：第二次提问时，**发给 agent 大模型的 messages** 里有 `<memory-context>` 且含 "Rust"。
//! 记忆用的模型走 host 档回调（插件 → `MemoryHostServices` → 这里的桩模型），不联网。

use std::pin::Pin;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::{
    agents::{AgentCard, BaseAgent, MemoryRail, ReActAgent},
    common::exception::BaseError,
    memory::external::{MemoryModelSource, MemoryPurpose, MemoryRuntime, PluginMemoryProvider},
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig,
    },
    tools::ToolInfo,
};
use serde_json::json;

type Chunks = Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>;

/// agent 的大模型：记下每次收到的 messages，直接作答。
struct RecordingLlm {
    seen: Arc<Mutex<Vec<Vec<String>>>>,
}

#[async_trait]
impl BaseModelClient for RecordingLlm {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.seen
            .lock()
            .unwrap()
            .push(messages.iter().map(BaseMessage::content_str).collect());
        Ok(AssistantMessage::new("好的。"))
    }
    fn stream(&self, _: &str, _: &[BaseMessage], _: Option<&[ToolInfo]>) -> Chunks {
        Box::pin(futures::stream::empty())
    }
}

/// 记忆引擎用的桩模型：抽取返回固定事实，语义合并返回"新增"。
struct MemoryStub;

#[async_trait]
impl BaseModelClient for MemoryStub {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        let prompt: String = messages.iter().map(BaseMessage::content_str).collect();
        let reply = if prompt.contains("准备写入的新事实") {
            json!({"event": "add"})
        } else {
            json!({"facts": [{"text": "用户叫王建国，偏好 Rust", "kind": "fact", "importance": 0.7}]})
        };
        Ok(AssistantMessage::new(&reply.to_string()))
    }
    fn stream(&self, _: &str, _: &[BaseMessage], _: Option<&[ToolInfo]>) -> Chunks {
        Box::pin(futures::stream::empty())
    }
}

/// 只给抽取与合并模型；精排等用途返回 None，插件跳过那一步。
struct StubSource(Arc<Model>);

impl MemoryModelSource for StubSource {
    fn model_for(&self, purpose: MemoryPurpose) -> Option<(Arc<Model>, String)> {
        matches!(purpose, MemoryPurpose::Extract | MemoryPurpose::Relation)
            .then(|| (Arc::clone(&self.0), "stub".to_string()))
    }
}

fn model(client: impl BaseModelClient + 'static) -> Model {
    Model::with_client(Box::new(client), ModelClientConfig::new("demo", "", ""), None)
}

/// 插件动态库路径：环境变量优先，否则用与 jiuwen-core 同级的 jiuwen-memory 默认产物。
fn plugin_path() -> Result<std::path::PathBuf, String> {
    let file = format!(
        "{}jiuwen_memory_mem0{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let (path, source) = match std::env::var("JIUWEN_MEMORY_PLUGIN") {
        Ok(value) if !value.trim().is_empty() => (std::path::PathBuf::from(value.trim()), "环境变量 JIUWEN_MEMORY_PLUGIN"),
        _ => (
            // CARGO_MANIFEST_DIR = jiuwen-core/crates/core
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../jiuwen-memory/target/debug")
                .join(&file),
            "默认位置",
        ),
    };
    if path.is_file() {
        return Ok(path);
    }
    Err(format!(
        "找不到记忆插件（来源：{source}）：{}\n\
         先在 jiuwen-memory 执行：cargo build -p jiuwen-memory-host-jiuwen-core-plugin-for-mem0\n\
         或用 JIUWEN_MEMORY_PLUGIN=<{file} 的绝对路径> 指定（与 cargo run 写在同一行，或先 export）",
        path.display()
    ))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dylib = plugin_path()?;
    println!("插件：{}", dylib.display());

    // 临时目录里放 plugin.json / .openjiuwen.json，以及记忆的数据目录。
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let dir = std::env::temp_dir().join(format!("jiuwen-mem-e2e-{nanos}"));
    let data_root = dir.join("user-1");
    std::fs::create_dir_all(&data_root)?;
    std::fs::write(
        dir.join("plugin.json"),
        json!({"plugins": {"installs": {"memory": {"jiuwen_memory_mem0": {
            "installPath": dylib, "version": "0.1.0", "description": "jiuwen-memory mem0 (host)"
        }}}}})
        .to_string(),
    )?;
    std::fs::write(
        dir.join(".openjiuwen.json"),
        json!({"plugins": {"memory": "jiuwen_memory_mem0"}}).to_string(),
    )?;

    let provider = Arc::new(PluginMemoryProvider::from_openjiuwen_dir(&dir).await?);
    let runtime = MemoryRuntime {
        data_root: Some(data_root.clone()),
        host_models: Some(Arc::new(StubSource(Arc::new(model(MemoryStub))))),
        ..Default::default()
    };

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut agent = ReActAgent::new(AgentCard::new("mem-e2e", "Memory e2e", ""));
    agent.set_llm(Some(model(RecordingLlm { seen: seen.clone() })));
    agent
        .register_rail(Box::new(MemoryRail::with_runtime(
            provider, "user-1", "scope-1", "session-1", runtime,
        )))
        .await?;

    // 第一次：说一件该记住的事 → AfterInvoke 进写队列
    agent
        .invoke(json!({"query": "我叫王建国，偏好 Rust", "conversation_id": "session-1"}), None)
        .await?;
    // drain：等后台抽取落盘（不 sleep）
    agent.agent_callback_manager().drain().await?;

    let on_disk = std::fs::read_to_string(data_root.join("modules/memory/memory.md"))?;
    assert!(on_disk.contains("王建国"), "extraction did not reach disk:\n{on_disk}");
    println!("① 落盘 ✓  {}", data_root.join("modules/memory/memory.md").display());

    // 第二次：问它 → BeforeModelCall 召回并注入
    agent
        .invoke(json!({"query": "王建国用什么语言？", "conversation_id": "session-1"}), None)
        .await?;
    let last = seen.lock().unwrap().last().cloned().unwrap_or_default();
    let injected = last
        .iter()
        .find(|text| text.contains("<memory-context>"))
        .ok_or("no <memory-context> reached the model request")?;
    assert!(injected.contains("Rust"), "injection lacks the fact:\n{injected}");
    println!("② 注入 ✓  {}", injected.lines().find(|l| l.contains("Rust")).unwrap_or_default().trim());

    let _ = std::fs::remove_dir_all(&dir);
    println!("T3 通过：agent → rail hook → 插件 → 记忆引擎 → 下一轮注入");
    Ok(())
}
