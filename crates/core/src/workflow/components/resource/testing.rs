//! Test doubles for the resource components' injected backends.
//!
//! [`MockLongTermMemory`] is the port of `MockMemory(LongTermMemory)`
//! (`test_workflow_with_memory.py:28-65`): it records every command it receives
//! and answers with scripted results or scripted errors. Both memory
//! components' test modules share it (the `condition::testing` arrangement).
//!
//! `knowledge_retrieval_comp`'s double stays next to its tests — it needs the
//! `KnowledgeBaseRequest` view, which no other module reads.

use std::sync::Mutex;

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::message::BaseMessage;

use super::long_term_memory::{
    AddMessagesRequest, AgentMemoryConfig, LongTermMemory, MemResult, MemorySearchRequest,
};

/// The `add_messages` command, flattened for assertions
/// (`test_workflow_with_memory.py:137`, `:46-49`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecordedWrite {
    pub messages: Vec<BaseMessage>,
    pub user_id: String,
    pub scope_id: String,
    pub session_id: String,
    pub timestamp: Option<DateTime<Utc>>,
    pub gen_mem: bool,
    pub gen_mem_with_history_msg_num: i64,
    pub agent_config: AgentMemoryConfig,
}

/// The `search_user_mem` / `search_user_history_summary` command, flattened for
/// assertions (`test_workflow_with_memory.py:152-153`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecordedSearch {
    pub query: String,
    pub num: i64,
    pub user_id: String,
    pub scope_id: String,
    pub threshold: f64,
}

/// `MockMemory` (`test_workflow_with_memory.py:28-65`).
#[derive(Default)]
pub(crate) struct MockLongTermMemory {
    add_messages_called: Mutex<bool>,
    add_messages_kwargs: Mutex<Option<RecordedWrite>>,
    add_messages_error: Mutex<Option<String>>,
    search_user_mem_result: Mutex<Vec<MemResult>>,
    search_user_mem_called: Mutex<bool>,
    search_user_mem_kwargs: Mutex<Option<RecordedSearch>>,
    search_user_mem_error: Mutex<Option<String>>,
    search_user_history_summary_result: Mutex<Vec<MemResult>>,
    search_user_history_summary_called: Mutex<bool>,
    search_user_history_summary_kwargs: Mutex<Option<RecordedSearch>>,
    search_user_history_summary_error: Mutex<Option<String>>,
}

impl MockLongTermMemory {
    pub(crate) fn add_messages_called(&self) -> bool {
        read(&self.add_messages_called)
    }

    pub(crate) fn add_messages_kwargs(&self) -> Option<RecordedWrite> {
        read(&self.add_messages_kwargs)
    }

    pub(crate) fn search_user_mem_called(&self) -> bool {
        read(&self.search_user_mem_called)
    }

    pub(crate) fn search_user_mem_kwargs(&self) -> Option<RecordedSearch> {
        read(&self.search_user_mem_kwargs)
    }

    pub(crate) fn search_user_history_summary_called(&self) -> bool {
        read(&self.search_user_history_summary_called)
    }

    /// `mock_memory.add_messages_error = Exception("…")`
    /// (`test_workflow_with_memory.py:47`). The double's error is an
    /// [`StatusCode::Error`] carrying the text as-is, mirroring what the
    /// component reads off it (the port interpolates `BaseError::message()`
    /// where Python interpolates `str(exception)`).
    pub(crate) fn fail_add_messages(&self, message: &str) {
        write(&self.add_messages_error, Some(message.to_string()));
    }

    /// `mock_memory.search_user_mem_error = Exception("…")`
    /// (`test_workflow_with_memory.py:226`).
    pub(crate) fn fail_search_user_mem(&self, message: &str) {
        write(&self.search_user_mem_error, Some(message.to_string()));
    }

    /// `mock_memory.search_user_mem_result = […]` (`:84`).
    pub(crate) fn set_search_user_mem_result(&self, results: Vec<MemResult>) {
        write(&self.search_user_mem_result, results);
    }

    /// `mock_memory.search_user_history_summary_result = […]` (`:85`).
    pub(crate) fn set_search_user_history_summary_result(&self, results: Vec<MemResult>) {
        write(&self.search_user_history_summary_result, results);
    }
}

fn read<T: Clone>(slot: &Mutex<T>) -> T {
    slot.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn write<T>(slot: &Mutex<T>, value: T) {
    *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = value;
}

/// The scripted failure, as `str(exception)` reads it.
fn scripted(slot: &Mutex<Option<String>>) -> Option<BaseError> {
    read(slot).map(|message| build_error(StatusCode::Error, message))
}

#[async_trait]
impl LongTermMemory for MockLongTermMemory {
    async fn add_messages(&self, request: AddMessagesRequest<'_>) -> Result<(), BaseError> {
        write(&self.add_messages_called, true);
        write(
            &self.add_messages_kwargs,
            Some(RecordedWrite {
                messages: request.messages.to_vec(),
                user_id: request.user_id.to_string(),
                scope_id: request.scope_id.to_string(),
                session_id: request.session_id.to_string(),
                timestamp: request.timestamp,
                gen_mem: request.gen_mem,
                gen_mem_with_history_msg_num: request.gen_mem_with_history_msg_num,
                agent_config: request.agent_config.clone(),
            }),
        );
        match scripted(&self.add_messages_error) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    async fn search_user_mem(
        &self,
        request: MemorySearchRequest<'_>,
    ) -> Result<Vec<MemResult>, BaseError> {
        write(&self.search_user_mem_called, true);
        write(&self.search_user_mem_kwargs, Some(record_search(&request)));
        match scripted(&self.search_user_mem_error) {
            Some(error) => Err(error),
            None => Ok(read(&self.search_user_mem_result)),
        }
    }

    async fn search_user_history_summary(
        &self,
        request: MemorySearchRequest<'_>,
    ) -> Result<Vec<MemResult>, BaseError> {
        write(&self.search_user_history_summary_called, true);
        write(
            &self.search_user_history_summary_kwargs,
            Some(record_search(&request)),
        );
        match scripted(&self.search_user_history_summary_error) {
            Some(error) => Err(error),
            None => Ok(read(&self.search_user_history_summary_result)),
        }
    }
}

fn record_search(request: &MemorySearchRequest<'_>) -> RecordedSearch {
    RecordedSearch {
        query: request.query.to_string(),
        num: request.num,
        user_id: request.user_id.to_string(),
        scope_id: request.scope_id.to_string(),
        threshold: request.threshold,
    }
}
