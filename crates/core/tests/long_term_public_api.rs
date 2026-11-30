#![cfg(feature = "memory-longterm")]

use std::pin::Pin;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::memory::long_term::{
    LongTermMemory, MemoryEngineConfig, MemoryEvent, MemoryEventPayload, MemoryEventSink,
    MemoryType, UpdateMemRequest, UserMemPageRequest,
};
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
    ModelClientConfig, ModelRequestConfig,
};
use openjiuwen_core::store::kv::{BaseKVStore, InProcessRedisClient};
use openjiuwen_core::store::{
    BaseDbStore, BaseMemoryIndex, BaseMessageStore, BaseVectorStore, Embedding,
    InMemoryVectorStore, MemoryDoc, MemoryIndexListRequest, MemoryIndexSearchRequest,
    SimpleMemoryIndex, StorageCodec,
};

struct ExternalMemoryIndex;

#[async_trait]
impl BaseMemoryIndex for ExternalMemoryIndex {
    fn set_storage_codec(&self, _codec: Arc<dyn StorageCodec>) {}

    fn set_embedding_model(&self, _model: Arc<dyn Embedding>) {}

    async fn add_memories(
        &self,
        _user_id: &str,
        _scope_id: &str,
        _memories: &[MemoryDoc],
    ) -> Result<(), BaseError> {
        Ok(())
    }

    async fn update_memories(
        &self,
        _user_id: &str,
        _scope_id: &str,
        _memories: &[MemoryDoc],
    ) -> Result<(), BaseError> {
        Ok(())
    }

    async fn delete_memories(
        &self,
        _user_id: &str,
        _scope_id: &str,
        _ids: &[String],
    ) -> Result<(), BaseError> {
        Ok(())
    }

    async fn delete_by_user_and_scope(
        &self,
        _user_id: &str,
        _scope_id: &str,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    async fn search(
        &self,
        _request: MemoryIndexSearchRequest<'_>,
    ) -> Result<Vec<(MemoryDoc, f64)>, BaseError> {
        Ok(Vec::new())
    }

    async fn get_by_id(
        &self,
        _user_id: &str,
        _scope_id: &str,
        _mem_id: &str,
    ) -> Result<Option<MemoryDoc>, BaseError> {
        Ok(None)
    }

    async fn list_memories(
        &self,
        _request: MemoryIndexListRequest<'_>,
    ) -> Result<Vec<MemoryDoc>, BaseError> {
        Ok(Vec::new())
    }

    async fn list_user_scopes(&self) -> Result<Vec<(String, String)>, BaseError> {
        Ok(Vec::new())
    }
}

struct StubModelClient;

#[async_trait]
impl BaseModelClient for StubModelClient {
    async fn invoke(
        &self,
        _model: &str,
        _messages: &[BaseMessage],
        _tools: Option<&[openjiuwen_core::tools::ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        Ok(AssistantMessage::new(""))
    }

    fn stream(
        &self,
        _model: &str,
        _messages: &[BaseMessage],
        _tools: Option<&[openjiuwen_core::tools::ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        Box::pin(futures::stream::empty())
    }
}

fn stub_model() -> Model {
    Model::with_client(
        Box::new(StubModelClient),
        ModelClientConfig::new("OpenAI", "test-key", "http://localhost"),
        Some(ModelRequestConfig::new("test-model")),
    )
}

#[test]
fn memory_backend_spi_is_reachable_outside_the_crate() {
    let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::new());
    let vector: Arc<dyn BaseVectorStore> = Arc::new(InMemoryVectorStore::new());
    let _default_index: Arc<dyn BaseMemoryIndex> =
        Arc::new(SimpleMemoryIndex::new(Arc::clone(&kv), vector));

    // 从外部 crate 编译所有存储扩展点，包括 register_store 和 builder
    // 接受的可选数据库与消息存储。
    let _: Option<Arc<dyn BaseDbStore>> = None;
    let _: Option<Arc<dyn BaseMessageStore>> = None;
    let _: MemoryEngineConfig = MemoryEngineConfig::default();
}

#[tokio::test]
async fn backend_agnostic_builder_accepts_a_custom_memory_index() {
    let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::new());
    let memory = LongTermMemory::builder()
        .kv_store(kv)
        .memory_index(Arc::new(ExternalMemoryIndex))
        .model(stub_model())
        .build()
        .await
        .expect("all required dependencies are supplied");

    assert!(memory
        .get_variables(
            openjiuwen_core::memory::long_term::VariableNames::All,
            "user-1",
            "scope-1",
        )
        .await
        .is_ok());
}

#[tokio::test]
async fn low_level_injection_surface_is_public_too() {
    let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::new());
    let mut memory = LongTermMemory::new();
    memory.set_memory_index(Arc::new(ExternalMemoryIndex));
    memory
        .register_store(kv, None, None, None)
        .await
        .expect("public low-level registration should assemble managers");
    memory.set_base_llm(stub_model());
}

#[tokio::test]
async fn builder_rejects_missing_model_before_building_the_engine() {
    let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::new());
    let result = LongTermMemory::builder()
        .kv_store(kv)
        .memory_index(Arc::new(ExternalMemoryIndex))
        .build()
        .await;
    let error = match result {
        Ok(_) => panic!("model is required for a fully configured engine"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("model"));
}

#[tokio::test]
async fn builder_rejects_missing_stores_and_invalid_configuration() {
    let error = LongTermMemory::builder().build().await.err().unwrap();
    assert!(error.to_string().contains("kv_store"));
    let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::new());
    let error = LongTermMemory::builder()
        .kv_store(kv.clone())
        .model(stub_model())
        .build()
        .await
        .err()
        .unwrap();
    assert!(error.to_string().contains("memory_index"));

    let config = MemoryEngineConfig {
        crypto_key: vec![0; 16],
        ..Default::default()
    };
    let error = LongTermMemory::builder()
        .kv_store(kv)
        .memory_index(Arc::new(ExternalMemoryIndex))
        .model(stub_model())
        .config(config)
        .build()
        .await
        .err()
        .unwrap();
    assert_eq!(error.code(), 158001);
}

#[tokio::test]
async fn builder_accepts_a_model_from_engine_configuration() {
    let config = MemoryEngineConfig {
        default_model_cfg: Some(ModelRequestConfig::new("test-model")),
        default_model_client_cfg: Some(ModelClientConfig::new(
            "openai",
            "test-key",
            "http://127.0.0.1:1/v1",
        )),
        ..Default::default()
    };
    LongTermMemory::builder()
        .kv_store(Arc::new(InProcessRedisClient::new()))
        .memory_index(Arc::new(ExternalMemoryIndex))
        .config(config)
        .build()
        .await
        .expect("configured model construction must not require a live service");
}

struct StubEmbedding;

#[async_trait]
impl Embedding for StubEmbedding {
    async fn embed_query(&self, _text: &str) -> Result<Vec<f64>, BaseError> {
        Ok(vec![1.0, 0.0])
    }

    async fn embed_documents(
        &self,
        texts: &[String],
        _batch_size: Option<i64>,
    ) -> Result<Vec<Vec<f64>>, BaseError> {
        Ok(vec![vec![1.0, 0.0]; texts.len()])
    }

    fn dimension(&self) -> i64 {
        2
    }
}

#[derive(Default)]
struct RecordingSink(Mutex<Vec<MemoryEvent>>);

#[async_trait]
impl MemoryEventSink for RecordingSink {
    async fn emit(&self, event: MemoryEvent, _payload: MemoryEventPayload) {
        self.0.lock().unwrap().push(event);
    }
}

#[tokio::test]
async fn public_default_index_embedding_codec_and_event_sink_work_together() {
    let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::new());
    let index = Arc::new(SimpleMemoryIndex::new(
        kv.clone(),
        Arc::new(InMemoryVectorStore::new()),
    ));
    let mut memory = LongTermMemory::builder()
        .kv_store(kv)
        .memory_index(index.clone())
        .embedding(Arc::new(StubEmbedding))
        .model(stub_model())
        .config(MemoryEngineConfig {
            crypto_key: vec![7; 32],
            ..Default::default()
        })
        .build()
        .await
        .unwrap();
    let sink = Arc::new(RecordingSink::default());
    memory.set_event_sink(sink.clone());
    let id = "012345678901234567890123";
    index
        .add_memories(
            "user",
            "scope",
            &[MemoryDoc {
                id: id.to_string(),
                text: "original".to_string(),
                type_: "user_profile".to_string(),
                ..Default::default()
            }],
        )
        .await
        .unwrap();
    assert_eq!(memory.user_mem_total_num("user", "scope").await.unwrap(), 1);
    let page = memory
        .get_user_mem_by_page(UserMemPageRequest {
            user_id: "user",
            scope_id: "scope",
            page_size: 10,
            page_idx: 1,
            memory_type: MemoryType::Unknown,
        })
        .await
        .unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].content, "original");
    memory
        .update_mem_by_id(UpdateMemRequest {
            mem_id: id,
            user_id: "user",
            scope_id: "scope",
            memory: "updated",
        })
        .await
        .unwrap();
    assert_eq!(
        index
            .get_by_id("user", "scope", id)
            .await
            .unwrap()
            .unwrap()
            .text,
        "updated"
    );
    memory.delete_mem_by_id(id, "user", "scope").await.unwrap();
    assert_eq!(memory.user_mem_total_num("user", "scope").await.unwrap(), 0);
    assert_eq!(
        *sink.0.lock().unwrap(),
        vec![MemoryEvent::Updated, MemoryEvent::Deleted]
    );
}
