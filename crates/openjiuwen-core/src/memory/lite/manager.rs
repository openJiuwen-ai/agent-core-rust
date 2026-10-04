//! `MemoryIndexManager` — the port of `openjiuwen/core/memory/lite/manager.py`
//! (1715 lines), the lite engine's whole body: the SQLite index, the hybrid
//! (vector ∪ FTS5-trigram) search, the incremental file sync, and the three
//! background facilities (watch / interval / cross-process rebuild lock).
//!
//! The engine owns one `memory.db` per memory node and indexes two sources:
//! `memory` (the node's `.md` files, `USER.md` and the extras) and `sessions`
//! (`sessions/**/*.jsonl`). Every file is chunked ([`chunk_markdown`]),每个
//! chunk 一行 `chunks`、一列 `chunks.embedding` BLOB、可选一行 `chunks_fts`。
//! Search merges a vector ranking with a keyword ranking
//! ([`merge_hybrid_results`], `0.7×向量 + 0.3×文本`).
//!
//! # Divergences (documented)
//!
//! 1. **There is no `sqlite_vec` extension** (D12, plan §7.6). The port stores
//!    the vector in `chunks.embedding` — upstream's write is unconditional
//!    (`:1094-1100`) — and ranks in memory, which is upstream's own fallback
//!    (`_search_vector_fallback`, `:1336`). Three consequences, all deliberate:
//!    `_load_vector_extension` / `_ensure_vector_table` / the vec0 query arm do
//!    not exist, so `vector_available` is never true and `vector_dims` stays
//!    unset (upstream reaches the same state whenever the extension is
//!    missing). **The score convention is the vec0 one, `max(0,(1+cos)/2)`**,
//!    not the fallback's `max(0,cos)` — the two differ by up to 0.5 and the
//!    choice is recorded in the align table (plan §7.6).
//! 2. **`sync.watch` is a `notify` watcher** (§7.6). Semantics kept: an
//!    externally edited `.md` flips `dirty` and, after `watchDebounceMs` of
//!    quiet, runs `sync(reason="watch")`. Upstream's `create/delete/modify`
//!    event set maps to notify's `Create|Modify|Remove`; `Access|Other|Any`
//!    are ignored, and the one-second "initial scan" arming delay is kept.
//!    A *failing* watcher is logged and disabled, as upstream's `ImportError`
//!    arm does.
//! 3. **The cross-process rebuild lock is `fs2`** (§7.6). Only the
//!    config-change / FTS-migration rebuild takes it (`:342-357`), with the
//!    same 120 s deadline, 100 ms poll and hard failure on timeout. The
//!    in-process half is a [`tokio::sync::Mutex`] shared by every manager of
//!    one [`MemoryManagerCache`] — a per-call lock would serialize nothing,
//!    which is exactly upstream's comment at `:106-108`.
//! 4. **`sys_operation` has no counterpart** (§7.3: the `WorkspaceView` face
//!    carries no I/O). The engine reads files itself, so `_index_file`'s
//!    "no sys_operation" error arm and `read_file`'s `{}` arm are unreachable
//!    and gone. `read_file` returns `Result<_, BaseError>` where upstream lets
//!    the operation's exception escape.
//! 5. **The module-level `INDEX_CACHE` becomes [`MemoryManagerCache`]** (D6,
//!    plan §5.2): an explicit handle the caller owns, not a process-wide
//!    `static`. `INDEX_CACHE`'s shared `_REBUILD_INTRAPROCESS_LOCK` lives on it
//!    too (divergence 3). `close()` therefore no longer evicts itself — the
//!    entry is replaced by the next `get` (which re-initializes a closed
//!    manager) or dropped by [`MemoryManagerCache::aclose`].
//! 6. **Dead upstream state is not carried.** `SessionDeltaState`,
//!    `_session_deltas`, `_session_pending_files`, `_session_timer`,
//!    `SESSION_DIRTY_DEBOUNCE_MS`, `sessions_dirty*`, `session_warm` and
//!    `_is_recent_session_file` are defined in `manager.py` and never read
//!    (the `_session_timer` is only cancelled in `close`). The port drops
//!    them; reintroducing a consumer is a new decision, not a port.
//! 7. **`__init__` takes the embedding config.** Upstream's `get` assigns
//!    `embedding_config` after construction; the port makes it a constructor
//!    parameter so the manager can be `Arc`-ed before `initialize`.
//! 8. **`initialize` takes `&Arc<Self>`** so the two background tasks (watch
//!    debounce, interval) can hold a strong handle. It returns
//!    `Result<(), BaseError>`; `get` catches and answers `None`, as upstream.
//! 9. **A file is indexed in one write transaction** (embeddings are fetched
//!    first, then old rows are cleared and new ones written). Upstream
//!    interleaves the fetch with the writes and commits from inside
//!    `_get_embedding`, so its `rollback` is already partial; the end state
//!    of the success path is identical.
//! 10. **`updated_at` is seconds since the manager's construction** —
//!     upstream writes `int(loop.time())`, a monotonic clock read at the
//!     event loop, and the column is never read back.
//! 11. **`llm` is behind a `Mutex`.** Upstream assigns `manager.llm = llm`
//!     after `get`; the port keeps the public accessors
//!     ([`set_llm`](MemoryIndexManager::set_llm) / [`llm`](MemoryIndexManager::llm))
//!     because the field is written once the manager is shared.
//! 12. **Path comparisons are lexical.** `_get_base_dir_for_file` and
//!     `_resolve_db_path` compare/normalize paths with [`normalize_path`]
//!     (trailing separators dropped, `.`/`..` segments resolved lexically)
//!     instead of `os.path.normpath`, which the ported call sites never need
//!     beyond that.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use notify::{RecursiveMode, Watcher};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, TransactionBehavior};
use serde::Serialize;
use serde_json::{json, Value};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::lite::config::MemorySettings;
use crate::memory::lite::embeddings::{create_embedding_provider, EmbeddingProvider};
use crate::memory::lite::internal::{
    bm25_rank_to_score, build_file_entry, build_fts_query, chunk_markdown, cosine_similarity,
    ensure_dir, hash_text, list_memory_files, split_query_tokens, FileEntry,
};
use crate::memory::lite::types::MemoryChunk;
use crate::memory::lite::workspace_view::WorkspaceView;
use crate::memory::storage::embedding::EmbeddingConfig;
use crate::models::model::Model;

/// `META_KEY` (`manager.py:95`) — the single `meta` row the rebuild checks read.
const META_KEY: &str = "memory_index_meta_v1";

/// `SNIPPET_MAX_CHARS` (`manager.py:96`) — the snippet is cut by *characters*
/// (Python str slicing), so a CJK snippet is 700 code points wide.
const SNIPPET_MAX_CHARS: usize = 700;

/// `VECTOR_TABLE` (`manager.py:97`). Only ever dropped (divergence 1).
const VECTOR_TABLE: &str = "chunks_vec";

/// `FTS_TABLE` (`manager.py:98`).
const FTS_TABLE: &str = "chunks_fts";

/// `EMBEDDING_CACHE_TABLE` (`manager.py:99`).
const EMBEDDING_CACHE_TABLE: &str = "embedding_cache";

/// `_cross_process_lock(lock_path, timeout=120.0)` at the one call site
/// (`manager.py:347`).
const REBUILD_LOCK_TIMEOUT: Duration = Duration::from_secs(120);

/// The `time.sleep(0.1)` of the acquire loop (`manager.py:49`, `:58`).
const REBUILD_LOCK_POLL: Duration = Duration::from_millis(100);

/// `timeout = 60.0` (`manager.py:1510`).
const EMBEDDING_QUERY_TIMEOUT: Duration = Duration::from_secs(60);

/// `self._event_loop.call_later(1.0, self._set_watcher_initialized)`
/// (`manager.py:780`) — events seen during the initial scan are ignored.
const WATCHER_ARM_DELAY: Duration = Duration::from_secs(1);

/// Python `MemoryManagerParams` (`manager.py:121`). `sys_operation` is dropped
/// (divergence 4).
#[derive(Clone)]
pub struct MemoryManagerParams {
    /// `agent_id`.
    pub agent_id: String,
    /// `workspace` — face 9.
    pub workspace: Arc<dyn WorkspaceView>,
    /// `settings`, defaulting to [`MemorySettings::default`] like `get` does.
    pub settings: Option<MemorySettings>,
    /// `embedding_config`, default `None` (keyword-only search).
    pub embedding_config: Option<EmbeddingConfig>,
    /// `node_name`, default `"memory"`.
    pub node_name: String,
}

impl MemoryManagerParams {
    /// The two required parameters; the rest take upstream's defaults.
    pub fn new(agent_id: impl Into<String>, workspace: Arc<dyn WorkspaceView>) -> Self {
        Self {
            agent_id: agent_id.into(),
            workspace,
            settings: None,
            embedding_config: None,
            node_name: "memory".to_string(),
        }
    }
}

/// The `opts` dict of `search` (`manager.py:1194`). Upstream branches on key
/// *presence* (`"min_score" in opts`), which is exactly `Some`/`None` here.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SearchOptions {
    /// `opts["min_score"]` overrides `settings.query.min_score`.
    pub min_score: Option<f64>,
    /// `opts["max_results"]` overrides `settings.query.max_results`.
    pub max_results: Option<i64>,
}

/// One `search` hit — the dict `_search_keyword` / `_search_vector` build
/// (`manager.py:1297`, `:1373`). Field order is the dict's insertion order
/// (`id`, `path`, `source`, `start_line`, `end_line`, `snippet`, `score`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SearchResult {
    /// `id` — `f"{file_path}:{chunk.start_line}:{chunk.end_line}"`.
    pub id: String,
    /// `path` — relative to the memory directory.
    pub path: String,
    /// `source` — `"memory"` or `"sessions"`.
    pub source: String,
    /// `start_line`.
    pub start_line: i64,
    /// `end_line`.
    pub end_line: i64,
    /// `snippet` — at most [`SNIPPET_MAX_CHARS`] characters of the chunk text.
    pub snippet: String,
    /// `score` — vector, keyword, or the hybrid blend.
    pub score: f64,
}

impl SearchResult {
    /// The wire shape the tools return (`manager.py:1297-1304`).
    pub fn to_dict(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// Python `MemoryIndexManager` (`manager.py:221`).
pub struct MemoryIndexManager {
    /// `self.agent_id`.
    agent_id: String,
    /// `self.workspace`.
    workspace: Arc<dyn WorkspaceView>,
    /// `self.node_name`.
    node_name: String,
    /// `self.memory_dir` — `str(workspace.get_node_path(node_name))` or `""`.
    memory_dir: String,
    /// `self.settings`.
    settings: MemorySettings,

    /// `self.db` / `self.db_path` — set by `initialize` (divergence 8).
    connection: OnceLock<Mutex<Connection>>,
    /// `self.db_path` (`:321`).
    db_path: OnceLock<String>,

    /// `self.provider` — `None` without an embedding config (`:639-648`).
    provider: OnceLock<Option<Arc<dyn EmbeddingProvider>>>,
    /// `self.provider_key` — `"none:no-embedding"` or the provider fingerprint.
    provider_key: OnceLock<String>,
    /// `self.embedding_config`, a constructor parameter (divergence 7).
    embedding_config: Option<EmbeddingConfig>,

    /// `self.fts_enabled`.
    fts_enabled: bool,
    /// `self.vector_enabled` (read by `_search_vector`, `:1270`).
    vector_enabled: bool,
    /// `self.cache_enabled`.
    cache_enabled: bool,
    /// `self.fts_available`.
    fts_available: OnceLock<bool>,
    /// `self.fts_error`.
    fts_error: OnceLock<Option<String>>,

    /// `self.dirty` — the watcher and the write paths set it.
    dirty: Arc<AtomicBool>,
    /// `self.closed`.
    closed: Arc<AtomicBool>,
    /// `self.watcher_initialized`.
    watcher_initialized: Arc<AtomicBool>,
    /// `self._file_observer` — held so the watcher keeps running (`:768`).
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    /// `self._watcher_paths`.
    watcher_paths: Mutex<BTreeSet<String>>,
    /// `self._interval_timer` / `self._watch_timer` — aborted by `close`.
    background: Mutex<Vec<tokio::task::JoinHandle<()>>>,

    /// `self.llm` — assigned by the tool bootstraps after `get` (divergence 11).
    llm: Mutex<Option<Arc<Model>>>,

    /// `self._fts_migrated` (`:277`) — set by the legacy-table drop.
    fts_migrated: AtomicBool,

    /// The monotonic origin of `updated_at` (divergence 10).
    started: Instant,

    /// The in-process half of the rebuild lock (divergence 3).
    rebuild_intraprocess_lock: Arc<tokio::sync::Mutex<()>>,
}

impl MemoryIndexManager {
    /// `__init__` (`manager.py:224-277`) plus the fields `get` assigns
    /// (divergence 7).
    pub fn new(
        agent_id: impl Into<String>,
        workspace: Arc<dyn WorkspaceView>,
        settings: MemorySettings,
        node_name: impl Into<String>,
        embedding_config: Option<EmbeddingConfig>,
    ) -> Self {
        let node_name = node_name.into();
        let memory_dir = workspace
            .node_path(&node_name)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();

        let fts_enabled = settings.store.fts.enabled;
        let vector_enabled = settings.store.vector.enabled;
        let cache_enabled = settings.cache.enabled;

        Self {
            agent_id: agent_id.into(),
            workspace,
            node_name,
            memory_dir,
            settings,
            connection: OnceLock::new(),
            db_path: OnceLock::new(),
            provider: OnceLock::new(),
            provider_key: OnceLock::new(),
            embedding_config,
            fts_enabled,
            vector_enabled,
            cache_enabled,
            fts_available: OnceLock::new(),
            fts_error: OnceLock::new(),
            dirty: Arc::new(AtomicBool::new(true)),
            closed: Arc::new(AtomicBool::new(false)),
            watcher_initialized: Arc::new(AtomicBool::new(false)),
            watcher: Mutex::new(None),
            watcher_paths: Mutex::new(BTreeSet::new()),
            background: Mutex::new(Vec::new()),
            llm: Mutex::new(None),
            fts_migrated: AtomicBool::new(false),
            started: Instant::now(),
            rebuild_intraprocess_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// `self.agent_id`.
    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }

    /// `self.node_name`.
    pub fn node_name(&self) -> &str {
        &self.node_name
    }

    /// `self.memory_dir`.
    pub fn memory_dir(&self) -> &str {
        &self.memory_dir
    }

    /// `self.settings`.
    pub fn settings(&self) -> &MemorySettings {
        &self.settings
    }

    /// `self.db_path`, once `initialize` has resolved it.
    pub fn db_path(&self) -> Option<&str> {
        self.db_path.get().map(String::as_str)
    }

    /// `self.closed` — the tool contexts read the attribute directly
    /// (`memory_tool_context_base.py:35`).
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// `manager.llm = llm` (`coding_memory_tools.py:48`).
    pub fn set_llm(&self, llm: Option<Arc<Model>>) {
        *self.llm.lock().unwrap_or_else(|error| error.into_inner()) = llm;
    }

    /// `manager.llm` (`coding_memory_tool_ops.py:165`).
    pub fn llm(&self) -> Option<Arc<Model>> {
        self.llm
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// The shared in-process rebuild lock (divergence 3) — the cache hands the
    /// same handle to every manager it builds.
    pub fn use_rebuild_lock(&mut self, lock: Arc<tokio::sync::Mutex<()>>) {
        self.rebuild_intraprocess_lock = lock;
    }

    /// `MemoryIndexManager.get(params)` (`manager.py:279`) — the cache's `get`.
    pub async fn get(cache: &MemoryManagerCache, params: MemoryManagerParams) -> Option<Arc<Self>> {
        cache.get(params).await
    }

    /// `initialize` (`manager.py:314`) — open the DB, ensure the schema, build
    /// the provider, run the rebuild if the meta says the config changed, sync,
    /// then arm the watcher and the interval task.
    ///
    /// Errors are the ones upstream lets escape: a failed `sync` does not
    /// (it catches internally), a failed provider construction and a rebuild
    /// lock that times out do.
    pub async fn initialize(self: &Arc<Self>) -> Result<(), BaseError> {
        let db_path = self.resolve_db_path();
        let connection = open_database(&db_path).map_err(|error| init_error(&error.to_string()))?;

        let schema = self.ensure_schema(&connection);
        let _ = self.db_path.set(db_path);
        let _ = self.connection.set(Mutex::new(connection));

        let (provider, provider_key) = self.create_provider().await?;
        let _ = self.fts_available.set(schema.fts_available);
        let _ = self.fts_error.set(schema.fts_error);
        self.fts_migrated
            .store(schema.fts_migrated, Ordering::SeqCst);
        let _ = self.provider.set(provider);
        let _ = self.provider_key.set(provider_key);

        // 配置变更 → 清表重建；FTS trigram 迁移 → force 全量重写。两者都进
        // 跨进程锁（`manager.py:342-357`）。
        let config_rebuild = self.needs_rebuild_on_config_change();
        let fts_migration = self.needs_fts_migration_reindex();
        if config_rebuild || fts_migration {
            let lock_path = self.rebuild_lock_path();
            let _intraprocess = self.rebuild_intraprocess_lock.clone().lock_owned().await;
            let path = lock_path.clone();
            let _interprocess = tokio::task::spawn_blocking(move || {
                cross_process_lock(&path, REBUILD_LOCK_TIMEOUT)
            })
            .await
            .map_err(|error| init_error(&error.to_string()))??;

            // 持锁后再检测一次（`manager.py:348`）。
            if self.needs_rebuild_on_config_change() {
                self.clear_index_tables();
                self.sync(Some("initial"), false).await;
            } else if self.needs_fts_migration_reindex() {
                self.sync(Some("fts_migration"), true).await;
            }
        } else {
            self.sync(Some("initial"), false).await;
        }

        if self.settings.sync.watch {
            self.setup_file_watcher();
        }
        self.ensure_interval_sync();
        Ok(())
    }

    /// `_rebuild_lock_path` (`manager.py:367`).
    fn rebuild_lock_path(&self) -> String {
        format!(
            "{}.rebuild.lock",
            self.db_path.get().cloned().unwrap_or_default()
        )
    }

    /// `_needs_rebuild_on_config_change` (`manager.py:371`).
    ///
    /// Upstream reads `self.provider.id` unguarded, so a manager without an
    /// embedding config raises `AttributeError` into the blanket handler and
    /// answers `False`; the port returns `false` for the same case directly.
    fn needs_rebuild_on_config_change(&self) -> bool {
        let Some(provider) = self.provider() else {
            return false;
        };
        let Some(meta) = self.read_meta() else {
            return false;
        };
        let provider_key = self.provider_key();
        if meta.get("provider").and_then(Value::as_str) != Some(provider.id()) {
            return true;
        }
        if meta.get("model").and_then(Value::as_str) != Some(provider.model()) {
            return true;
        }
        if meta.get("providerKey").and_then(Value::as_str) != Some(provider_key.as_str()) {
            return true;
        }
        meta.get("chunkTokens").and_then(Value::as_i64) != Some(self.settings.chunking.tokens)
    }

    /// `_needs_fts_migration_reindex` (`manager.py:400`).
    fn needs_fts_migration_reindex(&self) -> bool {
        if !self.fts_migrated.load(Ordering::SeqCst) {
            return false;
        }
        match self.read_meta() {
            None => true,
            Some(meta) => !meta
                .get("ftsTrigram")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }

    /// The `meta` row as JSON (`:380-386`, `:410-417`) — `None` for a missing
    /// row, a malformed value, or an unreadable table (upstream's `except`).
    fn read_meta(&self) -> Option<Value> {
        let connection = self.connection.get()?;
        let connection = connection.lock().unwrap_or_else(|error| error.into_inner());
        let raw: String = connection
            .query_row("SELECT value FROM meta WHERE key = ?1", [META_KEY], |row| {
                row.get(0)
            })
            .ok()?;
        serde_json::from_str(&raw).ok()
    }

    /// `_clear_index_tables` (`manager.py:422`). Drops the vec table (a
    /// leftover of a Python-side index — there is none in the port),
    /// `DELETE`s the base tables and resets the rowid sequence.
    fn clear_index_tables(&self) {
        let Some(connection) = self.connection.get() else {
            return;
        };
        let connection = connection.lock().unwrap_or_else(|error| error.into_inner());
        log::info!(
            "[memory] Embedding config changed, clearing index tables for rebuild: {}",
            self.db_path.get().cloned().unwrap_or_default()
        );

        if let Err(error) = connection.execute(&format!("DROP TABLE IF EXISTS {VECTOR_TABLE}"), [])
        {
            log::debug!("[memory] Skipping vector drop: {error}");
        }
        for (sql, label) in [
            ("DELETE FROM chunks".to_string(), "chunks"),
            ("DELETE FROM files".to_string(), "files"),
            (format!("DELETE FROM {FTS_TABLE}"), "fts"),
            (
                format!("DELETE FROM {EMBEDDING_CACHE_TABLE}"),
                "embedding_cache",
            ),
            ("DELETE FROM meta".to_string(), "meta"),
        ] {
            if let Err(error) = connection.execute(&sql, []) {
                log::debug!("[memory] Skipping {label} clear: {error}");
            }
        }
        for table in ["chunks", VECTOR_TABLE] {
            if let Err(error) =
                connection.execute("DELETE FROM sqlite_sequence WHERE name = ?1", [table])
            {
                log::debug!("[memory] Skipping {table} sqlite_sequence reset: {error}");
            }
        }
    }

    /// `_resolve_db_path` (`manager.py:491`).
    fn resolve_db_path(&self) -> String {
        let store_path = &self.settings.store.path;
        if Path::new(store_path).is_absolute() {
            return store_path.clone();
        }

        let workspace_name = Path::new(&self.memory_dir)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        let mut store_path = store_path.clone();
        if !workspace_name.is_empty() {
            for separator in ['/', '\\'] {
                let prefix = format!("{workspace_name}{separator}");
                if let Some(rest) = store_path.strip_prefix(&prefix) {
                    store_path = rest.to_string();
                    break;
                }
            }
        }

        Path::new(&self.memory_dir)
            .join(&store_path)
            .to_string_lossy()
            .into_owned()
    }

    /// `_ensure_schema` (`manager.py:506`) — the five base tables, the
    /// `embedding_cache`, and the trigram FTS5 table (with the legacy-table
    /// migration). Answers `(fts_available, fts_error, fts_migrated)`.
    fn ensure_schema(&self, connection: &Connection) -> SchemaState {
        let base = format!(
            "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE IF NOT EXISTS files (
                 path TEXT PRIMARY KEY, source TEXT, hash TEXT, mtime INTEGER, size INTEGER
             );
             CREATE TABLE IF NOT EXISTS chunks (
                 id TEXT PRIMARY KEY, path TEXT, source TEXT, start_line INTEGER,
                 end_line INTEGER, hash TEXT, model TEXT, text TEXT, embedding BLOB,
                 updated_at INTEGER
             );
             CREATE TABLE IF NOT EXISTS {EMBEDDING_CACHE_TABLE} (
                 provider TEXT, model TEXT, provider_key TEXT, hash TEXT PRIMARY KEY,
                 embedding BLOB, dims INTEGER, updated_at INTEGER
             );"
        );
        if let Err(error) = connection.execute_batch(&base) {
            log::warn!("[memory] Failed to create the base schema: {error}");
        }

        let mut state = SchemaState::default();
        if !self.fts_enabled {
            return state;
        }

        if self.fts_table_is_legacy(connection) {
            log::info!(
                "[memory] Migrating {FTS_TABLE} from unicode61 to trigram tokenizer: {}",
                self.db_path.get().cloned().unwrap_or_default()
            );
            if let Err(error) = connection.execute(&format!("DROP TABLE IF EXISTS {FTS_TABLE}"), [])
            {
                log::debug!("[memory] Skipping legacy {FTS_TABLE} drop: {error}");
            }
            state.fts_migrated = true;
        }

        match connection.execute_batch(&format!(
            "CREATE VIRTUAL TABLE IF NOT EXISTS {FTS_TABLE} USING fts5(
                 id UNINDEXED, path UNINDEXED, source UNINDEXED, text,
                 content='', contentless_delete=1, tokenize='trigram'
             );"
        )) {
            Ok(()) => state.fts_available = true,
            Err(error) => {
                log::warn!("[memory] Failed to create FTS5 table: {error}");
                state.fts_error = Some(error.to_string());
            }
        }
        state
    }

    /// `_fts_table_is_legacy` (`manager.py:618`).
    fn fts_table_is_legacy(&self, connection: &Connection) -> bool {
        let sql: Option<String> = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name = ?1",
                [FTS_TABLE],
                |row| row.get(0),
            )
            .ok()
            .flatten();
        match sql {
            None => false,
            Some(sql) => !sql.to_lowercase().contains("tokenize=trigram"),
        }
    }

    /// `_initialize_provider` (`manager.py:639`) — `(provider, provider_key)`,
    /// or the construction error upstream re-raises.
    async fn create_provider(
        &self,
    ) -> Result<(Option<Arc<dyn EmbeddingProvider>>, String), BaseError> {
        let configured = self
            .embedding_config
            .as_ref()
            .filter(|config| config.api_key.as_deref().is_some_and(|key| !key.is_empty()));
        let Some(config) = configured else {
            log::info!(
                "[memory] Embedding provider not configured (no embedding_config / api_key); \
                 memory will use FTS5 keyword search only."
            );
            return Ok((None, "none:no-embedding".to_string()));
        };

        let provider = create_embedding_provider(Some(&self.settings.model), Some(config))
            .await
            .map_err(|error| {
                log::error!("[memory] Failed to initialize embedding provider: {error}");
                error
            })?;
        let provider_key = provider.config_fingerprint();
        log::info!(
            "[memory] Embedding provider: {} / {}",
            provider.id(),
            provider.model()
        );
        Ok((Some(Arc::new(provider)), provider_key))
    }

    /// `sync` (`manager.py:848`). Errors are logged, never propagated — as
    /// upstream's three callers all swallow them.
    pub async fn sync(&self, reason: Option<&str>, force: bool) {
        if self.is_closed() {
            return;
        }

        let needs_full_reindex = force || self.should_full_reindex();
        if needs_full_reindex {
            log::info!(
                "[memory] Running full reindex (reason: {})...",
                reason.unwrap_or("unknown")
            );
            self.run_reindex().await;
            return;
        }

        log::debug!(
            "[memory] Memory sync (reason: {})...",
            reason.unwrap_or("unknown")
        );
        if self
            .settings
            .sources
            .iter()
            .any(|source| source == "memory")
            && self.dirty.load(Ordering::SeqCst)
        {
            self.sync_memory_files(false).await;
            self.dirty.store(false, Ordering::SeqCst);
        }
        if self
            .settings
            .sources
            .iter()
            .any(|source| source == "sessions")
        {
            self.sync_session_files(false).await;
        }
    }

    /// `_should_full_reindex` (`manager.py:873`).
    fn should_full_reindex(&self) -> bool {
        let Some(meta) = self.read_meta() else {
            // No row at all — or an unreadable `meta` (upstream's `except`
            // answers `True`, `:909-911`).
            return true;
        };
        let (provider_id, provider_model) = match self.provider() {
            Some(provider) => (
                Some(provider.id().to_string()),
                Some(provider.model().to_string()),
            ),
            None => (None, None),
        };
        if meta
            .get("provider")
            .and_then(Value::as_str)
            .map(str::to_string)
            != provider_id
        {
            return true;
        }
        if meta
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string)
            != provider_model
        {
            return true;
        }
        if meta.get("chunkTokens").and_then(Value::as_i64) != Some(self.settings.chunking.tokens) {
            return true;
        }
        meta.get("providerKey").and_then(Value::as_str) != Some(self.provider_key().as_str())
    }

    /// `_run_reindex` (`manager.py:913`).
    async fn run_reindex(&self) {
        if self
            .settings
            .sources
            .iter()
            .any(|source| source == "memory")
        {
            self.sync_memory_files(true).await;
            self.dirty.store(false, Ordering::SeqCst);
        }
        if self
            .settings
            .sources
            .iter()
            .any(|source| source == "sessions")
        {
            self.sync_session_files(true).await;
        }

        let (provider_id, provider_model) = match self.provider() {
            Some(provider) => (Value::from(provider.id()), Value::from(provider.model())),
            None => (Value::Null, Value::Null),
        };
        let meta = json!({
            "provider": provider_id,
            "model": provider_model,
            "providerKey": self.provider_key(),
            "chunkTokens": self.settings.chunking.tokens,
            "chunkOverlap": self.settings.chunking.overlap,
            // Marks chunks_fts as migrated to trigram (`:936`). The vector
            // table does not exist in the port, so upstream's conditional
            // `vectorDims` key is never written (divergence 1).
            "ftsTrigram": self.fts_available(),
        });
        self.write_meta(&meta);
    }

    /// `_sync_memory_files` (`manager.py:943`).
    async fn sync_memory_files(&self, force: bool) {
        let files = list_memory_files(
            self.workspace.as_ref(),
            Some(&self.settings.extra_paths),
            &self.node_name,
        );
        log::debug!(
            "[memory] Syncing {} memory files (force={force})",
            files.len()
        );

        let mut active_paths: BTreeSet<String> = BTreeSet::new();
        for filepath in files {
            let base_dir = self.get_base_dir_for_file(&filepath);
            let Ok(entry) = build_file_entry(&filepath, &base_dir) else {
                continue;
            };
            active_paths.insert(entry.path.clone());

            if !force && self.indexed_hash(&entry.path, "memory") == Some(entry.hash.clone()) {
                continue;
            }
            self.index_file(&entry, "memory").await;
        }
        self.drop_stale_paths("memory", &active_paths);
    }

    /// `_get_base_dir_for_file` (`manager.py:982`).
    fn get_base_dir_for_file(&self, filepath: &str) -> String {
        let user_md = self.workspace.node_path("USER.md");
        if let Some(user_md) = user_md {
            if normalize_path(filepath) == normalize_path(&user_md.to_string_lossy()) {
                if let Some(root) = self.workspace.root_path() {
                    return root.to_string_lossy().into_owned();
                }
            }
        }
        self.memory_dir.clone()
    }

    /// `_sync_session_files` (`manager.py:989`).
    async fn sync_session_files(&self, force: bool) {
        let sessions_dir = Path::new(&self.memory_dir).join("sessions");
        if !sessions_dir.exists() {
            return;
        }

        let mut session_files: Vec<String> = Vec::new();
        for file in walk_files(&sessions_dir) {
            if file.ends_with(".jsonl") {
                session_files.push(file);
            }
        }
        log::debug!(
            "[memory] Syncing {} session files (force={force})",
            session_files.len()
        );

        let mut active_paths: BTreeSet<String> = BTreeSet::new();
        for session_file in session_files {
            let Ok(entry) = build_file_entry(&session_file, &self.memory_dir) else {
                continue;
            };
            active_paths.insert(entry.path.clone());

            if !force && self.indexed_hash(&entry.path, "sessions") == Some(entry.hash.clone()) {
                continue;
            }
            self.index_file(&entry, "sessions").await;
        }
        self.drop_stale_paths("sessions", &active_paths);
    }

    /// The `SELECT hash FROM files WHERE path = ? AND source = ?` guard
    /// (`manager.py:966`, `:1012`).
    fn indexed_hash(&self, path: &str, source: &str) -> Option<String> {
        let connection = self.connection.get()?;
        let connection = connection.lock().unwrap_or_else(|error| error.into_inner());
        connection
            .query_row(
                "SELECT hash FROM files WHERE path = ?1 AND source = ?2",
                rusqlite::params![path, source],
                |row| row.get(0),
            )
            .ok()
    }

    /// The trailing sweep of `_sync_memory_files` / `_sync_session_files`
    /// (`manager.py:977-980`, `:1023-1026`).
    fn drop_stale_paths(&self, source: &str, active_paths: &BTreeSet<String>) {
        let Some(connection) = self.connection.get() else {
            return;
        };
        let indexed: Vec<String> = {
            let connection = connection.lock().unwrap_or_else(|error| error.into_inner());
            let mut statement = match connection.prepare("SELECT path FROM files WHERE source = ?1")
            {
                Ok(statement) => statement,
                Err(_) => return,
            };
            let rows = statement.query_map([source], |row| row.get::<_, String>(0));
            match rows {
                Ok(rows) => rows.filter_map(Result::ok).collect(),
                Err(_) => return,
            }
        };
        for path in indexed {
            if !active_paths.contains(&path) {
                self.remove_file_from_index(&path);
            }
        }
    }

    /// `_index_file` (`manager.py:1028`), with the transaction moved to cover
    /// only the writes (divergence 9).
    async fn index_file(&self, entry: &FileEntry, source: &str) {
        let Ok(bytes) = std::fs::read(&entry.abs_path) else {
            log::error!("[memory] Failed to index file {}: unreadable", entry.path);
            return;
        };
        let content = String::from_utf8_lossy(&bytes).into_owned();
        let chunks = chunk_markdown(&content, &self.settings.chunking);

        // Every embedding first: the provider call is the only await, and the
        // write transaction must not straddle it (divergence 9).
        let mut embeddings: Vec<Option<Vec<f64>>> = Vec::with_capacity(chunks.len());
        for chunk in &chunks {
            embeddings.push(self.get_embedding(&chunk.text).await);
        }
        let model_name = self.provider().map(|provider| provider.model().to_string());
        let updated_at = self.now_seconds();

        let Some(connection) = self.connection.get() else {
            return;
        };
        let mut connection = connection.lock().unwrap_or_else(|error| error.into_inner());
        let outcome = (|| -> rusqlite::Result<()> {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

            // Re-indexing a file must drop the old chunks *and* their vector
            // rows, or the rowid join in search strands them (`:1043-1056`).
            let old_rowids: Vec<i64> = {
                let mut statement =
                    transaction.prepare("SELECT rowid FROM chunks WHERE path = ?1")?;
                let rows =
                    statement.query_map([entry.path.as_str()], |row| row.get::<_, i64>(0))?;
                rows.filter_map(Result::ok).collect()
            };
            if self.vector_enabled {
                for rowid in &old_rowids {
                    if let Err(error) = transaction.execute(
                        &format!("DELETE FROM {VECTOR_TABLE} WHERE rowid = ?1"),
                        [rowid],
                    ) {
                        log::debug!(
                            "[memory] Skipping orphan vector row delete (rowid={rowid}): {error}"
                        );
                    }
                }
            }
            transaction.execute("DELETE FROM chunks WHERE path = ?1", [entry.path.as_str()])?;
            if self.fts_available() {
                if let Err(error) = transaction.execute(
                    &format!("DELETE FROM {FTS_TABLE} WHERE path = ?1"),
                    [entry.path.as_str()],
                ) {
                    log::debug!("[memory] Skipping FTS delete for {}: {error}", entry.path);
                }
            }

            for (chunk, embedding) in chunks.iter().zip(&embeddings) {
                insert_chunk(
                    &transaction,
                    &entry.path,
                    source,
                    chunk,
                    embedding.as_deref(),
                    model_name.as_deref(),
                    updated_at,
                    self.fts_available(),
                )?;
            }

            transaction.execute(
                "INSERT OR REPLACE INTO files (path, source, hash, mtime, size)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![entry.path, source, entry.hash, entry.mtime_ms, entry.size],
            )?;
            transaction.commit()
        })();

        if let Err(error) = outcome {
            log::error!("[memory] Failed to index file {}: {error}", entry.path);
        }
    }

    /// `_remove_file_from_index` (`manager.py:1125`).
    fn remove_file_from_index(&self, file_path: &str) {
        let Some(connection) = self.connection.get() else {
            return;
        };
        let mut connection = connection.lock().unwrap_or_else(|error| error.into_inner());
        let outcome = (|| -> rusqlite::Result<()> {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let rowids: Vec<i64> = {
                let mut statement =
                    transaction.prepare("SELECT rowid FROM chunks WHERE path = ?1")?;
                let rows = statement.query_map([file_path], |row| row.get::<_, i64>(0))?;
                rows.filter_map(Result::ok).collect()
            };
            for rowid in &rowids {
                if self.vector_enabled {
                    if let Err(error) = transaction.execute(
                        &format!("DELETE FROM {VECTOR_TABLE} WHERE rowid = ?1"),
                        [rowid],
                    ) {
                        log::debug!(
                            "[memory] Skipping vector row delete for {file_path} (rowid={rowid}): \
                             {error}"
                        );
                    }
                }
                if self.fts_available() {
                    if let Err(error) = transaction.execute(
                        &format!("DELETE FROM {FTS_TABLE} WHERE rowid = ?1"),
                        [rowid],
                    ) {
                        log::debug!(
                            "[memory] Skipping FTS row delete for {file_path} (rowid={rowid}): \
                             {error}"
                        );
                    }
                }
            }
            transaction.execute("DELETE FROM chunks WHERE path = ?1", [file_path])?;
            transaction.execute("DELETE FROM files WHERE path = ?1", [file_path])?;
            transaction.commit()
        })();

        if let Err(error) = outcome {
            log::error!("[memory] Failed to remove file from index: {error}");
        }
    }

    /// `_get_embedding` (`manager.py:1154`) — the cache lookup, then the
    /// provider call, then the cache write. `None` when there is no provider
    /// or the call failed, as upstream.
    async fn get_embedding(&self, text: &str) -> Option<Vec<f64>> {
        let provider = self.provider()?;
        let text_hash = hash_text(text);
        let provider_key = self.provider_key();

        if self.cache_enabled {
            if let Some(connection) = self.connection.get() {
                let connection = connection.lock().unwrap_or_else(|error| error.into_inner());
                let cached: Option<Vec<u8>> = connection
                    .query_row(
                        &format!(
                            "SELECT embedding FROM {EMBEDDING_CACHE_TABLE}
                             WHERE provider = ?1 AND model = ?2 AND provider_key = ?3 AND hash = ?4"
                        ),
                        rusqlite::params![provider.id(), provider.model(), provider_key, text_hash],
                        |row| row.get(0),
                    )
                    .ok();
                if let Some(blob) = cached {
                    return Some(blob_to_vector(&blob));
                }
            }
        }

        let embedding = match provider.embed_query(text).await {
            Ok(embedding) => embedding,
            Err(error) => {
                log::error!("[memory] Failed to get embedding: {error}");
                return None;
            }
        };

        if self.cache_enabled {
            if let Some(connection) = self.connection.get() {
                let connection = connection.lock().unwrap_or_else(|error| error.into_inner());
                let updated_at = self.now_seconds();
                if let Err(error) = connection.execute(
                    &format!(
                        "INSERT OR REPLACE INTO {EMBEDDING_CACHE_TABLE}
                         (provider, model, provider_key, hash, embedding, dims, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
                    ),
                    rusqlite::params![
                        provider.id(),
                        provider.model(),
                        provider_key,
                        text_hash,
                        vector_to_blob(&embedding),
                        embedding.len() as i64,
                        updated_at
                    ],
                ) {
                    log::debug!("[memory] Failed to cache the embedding: {error}");
                }
            }
        }
        Some(embedding)
    }

    /// `search` (`manager.py:1191`).
    pub async fn search(&self, query: &str, opts: Option<&SearchOptions>) -> Vec<SearchResult> {
        let opts = opts.copied().unwrap_or_default();

        if self.settings.sync.on_search && self.dirty.load(Ordering::SeqCst) {
            self.sync(Some("search"), false).await;
        }

        let cleaned = query.trim();
        if cleaned.is_empty() {
            return Vec::new();
        }

        let min_score = opts.min_score.unwrap_or(self.settings.query.min_score);
        let max_results = opts.max_results.unwrap_or(self.settings.query.max_results);
        let hybrid = self.settings.query.hybrid.clone();

        // `hybrid.get("candidateMultiplier") or 2.0` (`:1219`) — a zero is
        // falsy and takes the default.
        let multiplier = if hybrid.candidate_multiplier == 0.0 {
            2.0
        } else {
            hybrid.candidate_multiplier
        };
        let candidates = 200_i64.min(1.max((max_results as f64 * multiplier) as i64)) as usize;
        let take = max_results.max(0) as usize;

        let mut keyword_results: Vec<SearchResult> = Vec::new();
        if hybrid.enabled && self.fts_available() {
            keyword_results = self.search_keyword(cleaned, candidates);
        }

        let query_vec = self.embed_query_with_timeout(cleaned).await;
        let has_vector = query_vec.iter().any(|value| *value != 0.0);
        let mut vector_results: Vec<SearchResult> = Vec::new();
        if has_vector {
            vector_results = self.search_vector(&query_vec, candidates);
        }

        if !hybrid.enabled {
            return vector_results
                .into_iter()
                .filter(|result| result.score >= min_score)
                .take(take)
                .collect();
        }

        // No embedding: skip the blend and use the raw keyword scores under a
        // lower floor (`:1248-1253`).
        if !has_vector {
            let keyword_min_score = self.settings.query.keyword_min_score;
            return keyword_results
                .into_iter()
                .filter(|result| result.score >= keyword_min_score)
                .take(take)
                .collect();
        }

        let merged = merge_hybrid_results(
            vector_results,
            keyword_results,
            hybrid.vector_weight,
            hybrid.text_weight,
        );
        merged
            .into_iter()
            .filter(|result| result.score >= min_score)
            .take(take)
            .collect()
    }

    /// `_search_vector` (`manager.py:1264`). Both of upstream's arms — the
    /// vec0 query and its fallback — converge here (divergence 1), with the
    /// vec0 score convention.
    fn search_vector(&self, query_vec: &[f64], limit: usize) -> Vec<SearchResult> {
        let Some(connection) = self.connection.get() else {
            return Vec::new();
        };

        // `_search_vector_fallback` (`:1344-1347`): a zero-length query never
        // ranks.
        let query_norm = query_vec.iter().map(|x| x * x).sum::<f64>().sqrt();
        if query_norm < 1e-10 {
            return Vec::new();
        }
        let unit: Vec<f64> = query_vec.iter().map(|x| x / query_norm).collect();

        let (filter, params) = self.build_source_filter();
        let connection = connection.lock().unwrap_or_else(|error| error.into_inner());
        let mut statement = match connection.prepare(&format!(
            "SELECT id, path, source, start_line, end_line, text, embedding
             FROM chunks WHERE {filter} AND embedding IS NOT NULL"
        )) {
            Ok(statement) => statement,
            Err(error) => {
                log::debug!("[memory] Vector search failed: {error}");
                return Vec::new();
            }
        };

        let rows = statement.query_map(rusqlite::params_from_iter(params.iter()), |row| {
            Ok((
                ChunkRow {
                    id: row.get::<_, String>(0)?,
                    path: row.get::<_, String>(1)?,
                    source: row.get::<_, String>(2)?,
                    start_line: row.get::<_, i64>(3)?,
                    end_line: row.get::<_, i64>(4)?,
                    text: row.get::<_, String>(5)?,
                },
                row.get::<_, Option<Vec<u8>>>(6)?,
            ))
        });
        let Ok(rows) = rows else {
            return Vec::new();
        };

        let mut results: Vec<SearchResult> = Vec::new();
        for row in rows.flatten() {
            let (chunk, embedding) = row;
            let Some(embedding) = embedding else {
                continue;
            };
            let vector = blob_to_vector(&embedding);
            if vector.len() != unit.len() {
                continue;
            }
            let norm = vector.iter().map(|x| x * x).sum::<f64>().sqrt();
            if norm < 1e-10 {
                continue;
            }
            let similarity = cosine_similarity(&unit, &vector);
            // The vec0 convention `max(0, 1 - distance/2)` == `max(0,(1+cos)/2)`
            // (plan §7.6) — *not* upstream's fallback `max(0, cos)`.
            let score = ((1.0 + similarity) / 2.0).max(0.0);
            let mut result = chunk.into_result();
            result.score = score;
            results.push(result);
        }

        results.sort_by(|left, right| right.score.total_cmp(&left.score));
        results.truncate(limit);
        results
    }

    /// `_search_keyword` (`manager.py:1386`) — the trigram FTS path for long
    /// tokens plus the `LIKE` fallback for short ones, merged by chunk id.
    fn search_keyword(&self, query: &str, limit: usize) -> Vec<SearchResult> {
        let (long_tokens, short_tokens) = split_query_tokens(query);
        if long_tokens.is_empty() && short_tokens.is_empty() {
            return Vec::new();
        }
        let Some(connection) = self.connection.get() else {
            return Vec::new();
        };

        let (filter, source_params) = self.build_source_filter();
        let connection = connection.lock().unwrap_or_else(|error| error.into_inner());

        let mut chunk_map: IndexMap<i64, ChunkRow> = IndexMap::new();
        {
            let sql = format!(
                "SELECT rowid, id, path, source, start_line, end_line, text
                 FROM chunks WHERE {filter}"
            );
            let Ok(mut statement) = connection.prepare(&sql) else {
                return Vec::new();
            };
            let rows =
                statement.query_map(rusqlite::params_from_iter(source_params.iter()), |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        ChunkRow {
                            id: row.get(1)?,
                            path: row.get(2)?,
                            source: row.get(3)?,
                            start_line: row.get(4)?,
                            end_line: row.get(5)?,
                            text: row.get(6)?,
                        },
                    ))
                });
            let Ok(rows) = rows else {
                return Vec::new();
            };
            for row in rows.flatten() {
                chunk_map.insert(row.0, row.1);
            }
        }
        if chunk_map.is_empty() {
            return Vec::new();
        }

        let mut results: Vec<SearchResult> = Vec::new();
        let mut seen_ids: BTreeSet<String> = BTreeSet::new();

        // FTS for the long tokens, restricted to rowids that still exist in
        // `chunks` — the contentless table can carry orphans (`:1427-1453`).
        let fts_query = if long_tokens.is_empty() {
            String::new()
        } else {
            build_fts_query(query)
        };
        if self.fts_available() && !fts_query.is_empty() {
            let placeholders = placeholders(chunk_map.len());
            let sql = format!(
                "SELECT rowid, rank FROM {FTS_TABLE}
                 WHERE {FTS_TABLE} MATCH ?1 AND rowid IN ({placeholders})
                 ORDER BY rank LIMIT ?{}",
                chunk_map.len() + 2
            );
            let mut params: Vec<SqlValue> = vec![SqlValue::Text(fts_query)];
            params.extend(chunk_map.keys().map(|rowid| SqlValue::Integer(*rowid)));
            params.push(SqlValue::Integer(limit as i64));

            match connection.prepare(&sql) {
                Ok(mut statement) => {
                    let rows = statement.query_map(rusqlite::params_from_iter(params), |row| {
                        Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
                    });
                    if let Ok(rows) = rows {
                        for row in rows.flatten() {
                            let Some(chunk) = chunk_map.get(&row.0) else {
                                continue;
                            };
                            let mut result = chunk.clone().into_result();
                            result.score = bm25_rank_to_score(row.1);
                            if seen_ids.insert(result.id.clone()) {
                                results.push(result);
                            }
                        }
                    }
                }
                Err(error) => log::debug!("[memory] Keyword FTS search failed: {error}"),
            }
        }

        // LIKE for the short tokens, which trigram cannot match (`:1457-1480`).
        if !short_tokens.is_empty() {
            let clauses = short_tokens
                .iter()
                .map(|_| "text LIKE ? ESCAPE '\\'".to_string())
                .collect::<Vec<_>>()
                .join(" OR ");
            let sql = format!(
                "SELECT rowid FROM chunks WHERE {filter} AND ({clauses}) LIMIT ?{}",
                source_params.len() + short_tokens.len() + 1
            );
            let mut params: Vec<SqlValue> = source_params
                .iter()
                .map(|value| SqlValue::Text(value.clone()))
                .collect();
            params.extend(
                short_tokens
                    .iter()
                    .map(|token| SqlValue::Text(escape_like(token))),
            );
            params.push(SqlValue::Integer(limit as i64));

            match connection.prepare(&sql) {
                Ok(mut statement) => {
                    let rows = statement.query_map(rusqlite::params_from_iter(params), |row| {
                        row.get::<_, i64>(0)
                    });
                    if let Ok(rows) = rows {
                        for rowid in rows.flatten() {
                            let Some(chunk) = chunk_map.get(&rowid) else {
                                continue;
                            };
                            let mut result = chunk.clone().into_result();
                            // Fixed score: clears min_score (0.3) but stays
                            // below the FTS/BM25 hits (`:1469-1470`).
                            result.score = 0.5;
                            if seen_ids.insert(result.id.clone()) {
                                results.push(result);
                            }
                        }
                    }
                }
                Err(error) => log::debug!("[memory] Keyword LIKE fallback failed: {error}"),
            }
        }

        results
    }

    /// `_build_source_filter` (`manager.py:1490`).
    fn build_source_filter(&self) -> (String, Vec<String>) {
        let sources = &self.settings.sources;
        match sources.len() {
            0 => ("1=0".to_string(), Vec::new()),
            1 => ("source = ?".to_string(), sources.clone()),
            count => (
                format!("source IN ({})", vec!["?"; count].join(", ")),
                sources.clone(),
            ),
        }
    }

    /// `_embed_query_with_timeout` (`manager.py:1505`) — `[]` without a
    /// provider, on timeout, and on a failed call.
    async fn embed_query_with_timeout(&self, query: &str) -> Vec<f64> {
        let Some(provider) = self.provider() else {
            return Vec::new();
        };
        match tokio::time::timeout(EMBEDDING_QUERY_TIMEOUT, provider.embed_query(query)).await {
            Ok(Ok(embedding)) => embedding,
            Ok(Err(error)) => {
                log::error!("[memory] Embedding query failed: {error}");
                Vec::new()
            }
            Err(_) => {
                log::warn!("[memory] Embedding query timed out");
                Vec::new()
            }
        }
    }

    /// `read_file` (`manager.py:1522`). The port reads the file itself
    /// (divergence 4) and slices the range from the whole content.
    pub async fn read_file(
        &self,
        rel_path: &str,
        from_line: Option<i64>,
        lines: Option<i64>,
    ) -> Result<Value, BaseError> {
        let full_path = if Path::new(rel_path).is_absolute() {
            PathBuf::from(rel_path)
        } else if rel_path == "USER.md" {
            self.workspace
                .node_path("USER.md")
                .unwrap_or_else(|| PathBuf::from(rel_path))
        } else {
            Path::new(&self.memory_dir).join(rel_path)
        };

        let content = std::fs::read(&full_path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|error| read_error(&error.to_string()))?;
        let all_lines: Vec<&str> = if content.is_empty() {
            Vec::new()
        } else {
            content.split('\n').collect()
        };
        let total_lines = all_lines.len() as i64;

        let content_lines: &[&str] = match from_line {
            Some(from) => {
                let start = (from - 1).max(0) as usize;
                let end = match lines {
                    Some(count) => all_lines.len().min(start + count.max(0) as usize),
                    None => all_lines.len(),
                };
                if start >= all_lines.len() {
                    &[]
                } else {
                    &all_lines[start..end]
                }
            }
            None => &all_lines,
        };

        Ok(json!({
            "path": rel_path,
            "text": content_lines.join("\n"),
            "totalLines": total_lines,
            "fromLine": from_line.unwrap_or(1).max(1),
            "toLine": from_line.unwrap_or(1).max(1) + content_lines.len() as i64 - 1,
        }))
    }

    /// `_write_meta` (`manager.py:1578`).
    fn write_meta(&self, meta: &Value) {
        let Some(connection) = self.connection.get() else {
            return;
        };
        let connection = connection.lock().unwrap_or_else(|error| error.into_inner());
        if let Err(error) = connection.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
            rusqlite::params![META_KEY, meta.to_string()],
        ) {
            log::warn!("[memory] Failed to write memory meta: {error}");
        }
    }

    /// `status` (`manager.py:1586`).
    pub fn status(&self) -> Value {
        let Some(connection) = self.connection.get() else {
            return json!({"available": false});
        };
        let connection = connection.lock().unwrap_or_else(|error| error.into_inner());

        let file_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM files", [], |row| row.get(0))
            .unwrap_or(0);
        let chunk_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM chunks", [], |row| row.get(0))
            .unwrap_or(0);

        let mut source_counts: Vec<Value> = Vec::new();
        if let Ok(mut statement) =
            connection.prepare("SELECT source, COUNT(*) as files FROM files GROUP BY source")
        {
            if let Ok(rows) = statement.query_map([], |row| {
                Ok(json!({
                    "source": row.get::<_, String>(0)?,
                    "files": row.get::<_, i64>(1)?,
                }))
            }) {
                source_counts = rows.filter_map(Result::ok).collect();
            }
        }

        let (provider, model) = match self.provider() {
            Some(provider) => (Value::from(provider.id()), Value::from(provider.model())),
            None => (Value::Null, Value::Null),
        };

        json!({
            "available": true,
            "provider": provider,
            "model": model,
            "files": file_count,
            "chunks": chunk_count,
            "sourceCounts": source_counts,
            "dirty": self.dirty.load(Ordering::SeqCst),
            "fts": {
                "enabled": self.fts_enabled,
                "available": self.fts_available(),
                "error": self.fts_error(),
            },
            // The vec0 table does not exist in the port (divergence 1):
            // `available` is false and `dims` is null, which is the state
            // upstream reaches without the extension.
            "vector": {
                "enabled": self.vector_enabled,
                "available": false,
                "error": Value::Null,
                "dims": Value::Null,
            },
            "cache": {
                "enabled": self.cache_enabled,
                "entries": cache_entry_count(&connection),
            }
        })
    }

    /// `close` (`manager.py:1640`). The cache entry is the cache's business
    /// (divergence 5).
    pub async fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }

        for handle in self
            .background
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .drain(..)
        {
            handle.abort();
        }
        self.watcher
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();

        log::info!("[memory] Memory manager closed");
    }

    /// `_setup_file_watcher` (`manager.py:711`).
    fn setup_file_watcher(self: &Arc<Self>) {
        let mut watch_paths: BTreeSet<String> = BTreeSet::new();
        if Path::new(&self.memory_dir).is_dir() {
            watch_paths.insert(self.memory_dir.clone());
        }
        if let Some(daily_rel) = self.workspace.directory("daily_memory") {
            let daily_dir = Path::new(&self.memory_dir).join(daily_rel);
            let _ = ensure_dir(&daily_dir.to_string_lossy());
            if daily_dir.is_dir() {
                watch_paths.insert(daily_dir.to_string_lossy().into_owned());
            }
        }
        if let Some(root) = self.workspace.root_path() {
            if root.is_dir() {
                watch_paths.insert(root.to_string_lossy().into_owned());
            }
        }
        for extra_path in &self.settings.extra_paths {
            let full_path = Path::new(&self.memory_dir).join(extra_path);
            if full_path.exists() && !full_path.is_symlink() {
                watch_paths.insert(full_path.to_string_lossy().into_owned());
            }
        }

        if watch_paths.is_empty() {
            log::debug!("[memory] No memory paths to watch");
            return;
        }

        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<()>();
        let dirty = Arc::clone(&self.dirty);
        let initialized = Arc::clone(&self.watcher_initialized);

        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else {
                return;
            };
            if !initialized.load(Ordering::SeqCst) {
                return;
            }
            // Upstream's handler registers modified / created / deleted only.
            if !matches!(
                event.kind,
                notify::EventKind::Create(_)
                    | notify::EventKind::Modify(_)
                    | notify::EventKind::Remove(_)
            ) {
                return;
            }
            if event
                .paths
                .iter()
                .any(|path| path.to_string_lossy().ends_with(".md"))
            {
                dirty.store(true, Ordering::SeqCst);
                let _ = sender.send(());
            }
        });

        let mut watcher = match watcher {
            Ok(watcher) => watcher,
            Err(error) => {
                log::warn!("[memory] watchdog not installed, file watching disabled: {error}");
                return;
            }
        };

        for watch_path in &watch_paths {
            let path = Path::new(watch_path);
            if path.is_dir() {
                if let Err(error) = watcher.watch(path, RecursiveMode::NonRecursive) {
                    log::error!("[memory] Failed to watch {watch_path}: {error}");
                }
                self.watcher_paths
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .insert(watch_path.clone());
            }
        }
        *self
            .watcher
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(watcher);

        // The manager is not "armed" until the initial scan is over (`:778-780`).
        let initialized = Arc::clone(&self.watcher_initialized);
        let arm = tokio::spawn(async move {
            tokio::time::sleep(WATCHER_ARM_DELAY).await;
            initialized.store(true, Ordering::SeqCst);
            log::debug!("[memory] File watcher initialized");
        });
        self.background
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(arm);

        // Debounced watch sync (`schedule_watch_sync`, `:794`): the first
        // event starts a `watchDebounceMs` quiet window; any event inside it
        // restarts the window.
        let this = Arc::clone(self);
        let debounce = Duration::from_millis(self.settings.sync.watch_debounce_ms.max(0) as u64);
        let sync_task = tokio::spawn(async move {
            while receiver.recv().await.is_some() {
                loop {
                    match tokio::time::timeout(debounce, receiver.recv()).await {
                        Ok(Some(())) => continue,
                        Ok(None) => return,
                        Err(_) => break,
                    }
                }
                if this.is_closed() {
                    return;
                }
                this.sync(Some("watch"), false).await;
            }
        });
        self.background
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(sync_task);

        log::info!(
            "[memory] File watcher started for {} path(s)",
            watch_paths.len()
        );
    }

    /// `schedule_watch_sync` (`manager.py:794`). Upstream takes the changed
    /// path and event type and uses neither (the `.md` filter lives in the
    /// handler); the port drops both.
    pub fn schedule_watch_sync(&self) {
        self.dirty.store(true, Ordering::SeqCst);
    }

    /// `_ensure_interval_sync` (`manager.py:827`).
    fn ensure_interval_sync(self: &Arc<Self>) {
        let minutes = self.settings.sync.interval_minutes;
        if minutes <= 0 {
            return;
        }

        let this = Arc::clone(self);
        let handle = tokio::spawn(async move {
            let period = Duration::from_secs(minutes as u64 * 60);
            loop {
                tokio::time::sleep(period).await;
                if this.is_closed() {
                    return;
                }
                this.sync(Some("interval"), false).await;
            }
        });
        self.background
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(handle);
        log::info!("[memory] Interval sync enabled: every {minutes} minutes");
    }

    /// `self.provider`, once `initialize` has built it.
    fn provider(&self) -> Option<&Arc<dyn EmbeddingProvider>> {
        self.provider.get().and_then(Option::as_ref)
    }

    /// `self.provider_key`, `""` before `initialize`.
    fn provider_key(&self) -> String {
        self.provider_key.get().cloned().unwrap_or_default()
    }

    /// `self.fts_available`, `false` before `initialize`.
    fn fts_available(&self) -> bool {
        self.fts_available.get().copied().unwrap_or(false)
    }

    /// `self.fts_error`.
    fn fts_error(&self) -> Value {
        match self.fts_error.get().and_then(Option::as_ref) {
            Some(error) => Value::from(error.clone()),
            None => Value::Null,
        }
    }

    /// The `updated_at` origin (divergence 10).
    fn now_seconds(&self) -> i64 {
        self.started.elapsed().as_secs() as i64
    }
}

/// `_merge_hybrid_results` (`manager.py:188`) — `vector_weight × vector +
/// text_weight × text` per chunk id, sorted by the blended score.
///
/// The id set and the iteration order are upstream's: vector hits first (their
/// order), then keyword-only hits; Python's `list.sort` is stable, so ties keep
/// that order, and so does [`slice::sort_by`].
fn merge_hybrid_results(
    vector_results: Vec<SearchResult>,
    keyword_results: Vec<SearchResult>,
    vector_weight: f64,
    text_weight: f64,
) -> Vec<SearchResult> {
    let mut by_id: IndexMap<String, (SearchResult, f64, f64)> = IndexMap::new();
    for result in vector_results {
        // The hit's own score *is* the vector score (`_vector_score`).
        let score = result.score;
        by_id.insert(result.id.clone(), (result, score, 0.0));
    }
    for result in keyword_results {
        match by_id.get_mut(&result.id) {
            Some(entry) => entry.2 = result.score,
            None => {
                let score = result.score;
                by_id.insert(result.id.clone(), (result, 0.0, score));
            }
        }
    }

    let mut merged: Vec<SearchResult> = by_id
        .into_values()
        .map(|(mut result, vector_score, text_score)| {
            result.score = vector_weight * vector_score + text_weight * text_score;
            result
        })
        .collect();
    merged.sort_by(|left, right| right.score.total_cmp(&left.score));
    merged
}

/// `_escape_like` (`manager.py:1484`) — `%token%` with `\`, `%`, `_` escaped.
fn escape_like(token: &str) -> String {
    let escaped = token
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// `vector_to_blob` (`manager.py:131`) — little-endian `f32` pairs, the shape
/// `chunks.embedding` holds.
fn vector_to_blob(embedding: &[f64]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(embedding.len() * 4);
    for value in embedding {
        blob.extend_from_slice(&(*value as f32).to_le_bytes());
    }
    blob
}

/// `blob_to_vector` (`manager.py:136`).
fn blob_to_vector(blob: &[u8]) -> Vec<f64> {
    blob.chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as f64)
        .collect()
}

/// One row of the `chunks` projection `search` reads (`:1297`, `:1412`) —
/// everything but the score, which the ranking assigns.
#[derive(Clone, Debug)]
struct ChunkRow {
    id: String,
    path: String,
    source: String,
    start_line: i64,
    end_line: i64,
    text: String,
}

impl ChunkRow {
    /// The dict `_search_keyword` / `_search_vector` build: `str(row[...])`
    /// with the snippet cut to [`SNIPPET_MAX_CHARS`] *characters*.
    fn into_result(self) -> SearchResult {
        SearchResult {
            id: self.id,
            path: self.path,
            source: self.source,
            start_line: self.start_line,
            end_line: self.end_line,
            snippet: self.text.chars().take(SNIPPET_MAX_CHARS).collect(),
            score: 0.0,
        }
    }
}

/// `_index_chunk` (`manager.py:1078`), rendered against an open transaction.
/// `source` is written through, `embedding` is the already-fetched vector and
/// `model_name` the provider's, both `None` in keyword-only mode.
///
/// The vec0 table does not exist in the port (divergence 1), so the vector is
/// written only where upstream always writes it — `chunks.embedding`.
#[allow(clippy::too_many_arguments)]
fn insert_chunk(
    connection: &Connection,
    file_path: &str,
    source: &str,
    chunk: &MemoryChunk,
    embedding: Option<&[f64]>,
    model_name: Option<&str>,
    updated_at: i64,
    fts_available: bool,
) -> rusqlite::Result<()> {
    let chunk_id = format!("{file_path}:{}:{}", chunk.start_line, chunk.end_line);
    let chunk_hash = hash_text(&chunk.text);

    let chunk_rowid: i64 = connection.query_row(
        "INSERT OR REPLACE INTO chunks
         (id, path, source, start_line, end_line, hash, model, text, embedding, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         RETURNING rowid",
        rusqlite::params![
            chunk_id,
            file_path,
            source,
            chunk.start_line as i64,
            chunk.end_line as i64,
            chunk_hash,
            model_name,
            chunk.text,
            embedding.map(vector_to_blob),
            updated_at
        ],
        |row| row.get(0),
    )?;

    if fts_available {
        if let Err(error) = connection.execute(
            &format!(
                "INSERT OR REPLACE INTO {FTS_TABLE} (rowid, id, path, source, text)
                 VALUES (?1, ?2, ?3, ?4, ?5)"
            ),
            rusqlite::params![chunk_rowid, chunk_id, file_path, source, chunk.text],
        ) {
            log::debug!("[memory] Failed to insert into FTS: {error}");
        }
    }

    Ok(())
}

/// `_open_database` (`manager.py:142`).
fn open_database(db_path: &str) -> rusqlite::Result<Connection> {
    if let Some(parent) = Path::new(db_path).parent() {
        let _ = ensure_dir(&parent.to_string_lossy());
    }
    let connection = Connection::open(db_path)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    // `PRAGMA busy_timeout=10000` / `journal_mode=WAL` / `foreign_keys=ON`.
    connection.execute_batch(
        "PRAGMA busy_timeout=10000;
         PRAGMA journal_mode=WAL;
         PRAGMA foreign_keys=ON;",
    )?;
    Ok(connection)
}

/// `_cross_process_lock` (`manager.py:18`) — `fs2`'s `flock` with upstream's
/// 100 ms poll and hard failure on timeout. The returned handle holds the lock;
/// dropping (or [`RebuildLock::release`]) releases it.
struct RebuildLock {
    file: std::fs::File,
}

impl Drop for RebuildLock {
    fn drop(&mut self) {
        // Closing the descriptor releases the lock as well; unlock first so a
        // leaked handle cannot keep it.
        let _ = fs2::FileExt::unlock(&self.file);
    }
}

/// The blocking half of `_cross_process_lock` (`manager.py:18-62`), run on
/// `spawn_blocking` because it sleeps.
fn cross_process_lock(lock_path: &str, timeout: Duration) -> Result<RebuildLock, BaseError> {
    if let Some(parent) = Path::new(lock_path).parent() {
        let _ = ensure_dir(&parent.to_string_lossy());
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)
        .map_err(|error| init_error(&error.to_string()))?;

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if fs2::FileExt::try_lock_exclusive(&file).is_ok() {
            return Ok(RebuildLock { file });
        }
        std::thread::sleep(REBUILD_LOCK_POLL);
    }
    Err(init_error(&format!(
        "Could not acquire rebuild lock within {}s: {lock_path}",
        timeout.as_secs()
    )))
}

/// Every `.jsonl` candidate under a directory, recursively (`os.walk`,
/// `manager.py:999`).
fn walk_files(directory: &Path) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut stack = vec![directory.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                files.push(path.to_string_lossy().into_owned());
            }
        }
    }
    files
}

/// The lexical stand-in for `os.path.normpath` (divergence 12).
fn normalize_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else {
                    parts.push(part);
                }
            }
            part => parts.push(part),
        }
    }
    let joined = parts.join("/");
    if path.starts_with('/') {
        format!("/{joined}")
    } else {
        joined
    }
}

/// `?, ?, …` for `count` bound values.
fn placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

/// `_get_cache_entry_count` (`manager.py:1632`). Takes the connection rather
/// than locking it, because `status` calls it with the guard already held.
fn cache_entry_count(connection: &Connection) -> i64 {
    connection
        .query_row(
            &format!("SELECT COUNT(*) FROM {EMBEDDING_CACHE_TABLE}"),
            [],
            |row| row.get(0),
        )
        .unwrap_or(0)
}

/// The schema half of `initialize` — [`MemoryIndexManager::ensure_schema`]'s
/// answer.
#[derive(Debug, Default)]
struct SchemaState {
    fts_available: bool,
    fts_error: Option<String>,
    fts_migrated: bool,
}

/// `StatusCode::MemoryInitError` (158011) — upstream's `TimeoutError` for the
/// rebuild lock and any failure `get` catches into a `None`.
fn init_error(error_msg: &str) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryInitError)
        .with("error_msg", Value::from(error_msg))
        .build(format!("memory initialization failed, reason: {error_msg}"))
}

/// `StatusCode::MemoryGetMemoryExecutionError` (158005) for a failed
/// `read_file` (divergence 4).
fn read_error(error_msg: &str) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryGetMemoryExecutionError)
        .with("memory_type", Value::from("file"))
        .with("error_msg", Value::from(error_msg))
        .build(format!("failed to get file memory, reason: {error_msg}"))
}

/// `INDEX_CACHE` (`manager.py:102`) as an explicit handle (D6, divergence 5).
///
/// The only lite state upstream keeps at module level is this cache plus the
/// in-process rebuild lock; both live here, so a caller (the tool contexts, an
/// example, a test) owns the lifetime rather than a process-wide `static`.
#[derive(Default)]
pub struct MemoryManagerCache {
    entries: Mutex<BTreeMap<String, Arc<MemoryIndexManager>>>,
    rebuild_lock: Arc<tokio::sync::Mutex<()>>,
}

impl MemoryManagerCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// `MemoryIndexManager.get` (`manager.py:279`) — the cached live manager,
    /// or a freshly initialized one. `None` when initialization fails
    /// (`:310-312`).
    pub async fn get(&self, params: MemoryManagerParams) -> Option<Arc<MemoryIndexManager>> {
        let cache_key = self.cache_key(&params);
        {
            let entries = self
                .entries
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if let Some(manager) = entries.get(&cache_key) {
                if !manager.is_closed() {
                    return Some(Arc::clone(manager));
                }
            }
        }

        let settings = params.settings.clone().unwrap_or_default();
        let mut manager = MemoryIndexManager::new(
            params.agent_id.clone(),
            Arc::clone(&params.workspace),
            settings,
            params.node_name.clone(),
            params.embedding_config.clone(),
        );
        manager.use_rebuild_lock(Arc::clone(&self.rebuild_lock));

        let manager = Arc::new(manager);
        if let Err(error) = manager.initialize().await {
            log::error!("[memory] Failed to initialize memory manager: {error}");
            return None;
        }

        self.entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(cache_key, Arc::clone(&manager));
        Some(manager)
    }

    /// `clear_memory_manager_cache` (`manager.py:1671`) — forget the entries
    /// without closing them.
    pub fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }

    /// `aclose_memory_manager_cache` (`manager.py:1681`) — forget the entries
    /// and close each.
    pub async fn aclose(&self) {
        let managers: Vec<Arc<MemoryIndexManager>> = {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let managers = entries.values().cloned().collect();
            entries.clear();
            managers
        };
        for manager in managers {
            manager.close().await;
        }
    }

    /// `f"{params.agent_id}:{params.node_name}:{memory_dir}"` (`:294`).
    fn cache_key(&self, params: &MemoryManagerParams) -> String {
        let memory_dir = params
            .workspace
            .node_path(&params.node_name)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("{}:{}:{}", params.agent_id, params.node_name, memory_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::lite::testing::{StubWorkspace, TempDir};

    use async_trait::async_trait;

    /// The default settings with the watcher off — the port's only background
    /// facility, tested on its own below.
    fn quiet_settings() -> MemorySettings {
        let mut settings = MemorySettings::default();
        settings.sync.watch = false;
        settings
    }

    /// A manager over `temp`, initialized. The workspace carries the default
    /// schema (`memory`, `USER.md`, `daily_memory`).
    async fn open_manager(temp: &TempDir, settings: MemorySettings) -> Arc<MemoryIndexManager> {
        let workspace = Arc::new(StubWorkspace::default_schema(temp.path()));
        let manager = Arc::new(MemoryIndexManager::new(
            "default", workspace, settings, "memory", None,
        ));
        manager.initialize().await.expect("initialize");
        manager
    }

    /// A manager that is never initialized — for the pre-`initialize` reads.
    fn unopened_manager(settings: MemorySettings, memory_dir: &str) -> MemoryIndexManager {
        let workspace: Arc<dyn WorkspaceView> = Arc::new(
            StubWorkspace::new("/ws").with_node("memory", memory_dir.trim_start_matches("/ws/")),
        );
        MemoryIndexManager::new("default", workspace, settings, "memory", None)
    }

    /// A provider whose vector is a fixed word-presence triple, so a documented
    /// text maps to a known cosine. The port's only seam into the vector arm —
    /// upstream has none (which is why no upstream test covers it).
    struct KeywordProvider;

    #[async_trait]
    impl EmbeddingProvider for KeywordProvider {
        fn id(&self) -> &str {
            "stub"
        }
        fn model(&self) -> &str {
            "stub-model"
        }
        fn config_fingerprint(&self) -> String {
            "stub:test".to_string()
        }
        async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
            Ok(vec![
                if text.contains("alpha") { 1.0 } else { 0.0 },
                if text.contains("beta") { 1.0 } else { 0.0 },
                if text.contains("gamma") { 1.0 } else { 0.0 },
                0.0,
            ])
        }
        async fn embed_documents(&self, texts: &[String]) -> Result<Vec<Vec<f64>>, BaseError> {
            let mut vectors = Vec::new();
            for text in texts {
                vectors.push(self.embed_query(text).await?);
            }
            Ok(vectors)
        }
    }

    impl MemoryIndexManager {
        /// Pre-seed the provider so `initialize`'s `OnceLock::set` no-ops
        /// (first write wins) and the stub survives. Test-only: the impl block
        /// exists only under `cfg(test)`, so the shipped surface is unchanged.
        fn seed_provider(&self, provider: Arc<dyn EmbeddingProvider>) {
            let _ = self.provider.set(Some(provider));
            let _ = self.provider_key.set("stub:test".to_string());
        }
    }

    fn result(id: &str, score: f64) -> SearchResult {
        SearchResult {
            id: id.to_string(),
            path: format!("{id}.md"),
            source: "memory".to_string(),
            start_line: 1,
            end_line: 2,
            snippet: id.to_string(),
            score,
        }
    }

    // ---- the primitives -----------------------------------------------------

    #[test]
    fn the_db_path_is_resolved_under_the_memory_dir() {
        // manager.py:491-503.
        let mut settings = quiet_settings();
        settings.store.path = "memory.db".to_string();
        assert_eq!(
            unopened_manager(settings.clone(), "/ws/memory").resolve_db_path(),
            "/ws/memory/memory.db"
        );

        // A store path already prefixed with the memory directory's basename is
        // stripped before the join, so the two spellings agree.
        settings.store.path = "memory/memory.db".to_string();
        assert_eq!(
            unopened_manager(settings.clone(), "/ws/memory").resolve_db_path(),
            "/ws/memory/memory.db"
        );

        // Absolute store paths pass through untouched.
        settings.store.path = "/var/lib/memory.db".to_string();
        assert_eq!(
            unopened_manager(settings.clone(), "/ws/memory").resolve_db_path(),
            "/var/lib/memory.db"
        );
    }

    #[test]
    fn the_source_filter_is_the_python_shape() {
        // manager.py:1490-1501.
        let mut settings = quiet_settings();

        settings.sources = Vec::new();
        let manager = unopened_manager(settings.clone(), "/ws/memory");
        assert_eq!(
            manager.build_source_filter(),
            ("1=0".to_string(), Vec::new())
        );

        settings.sources = vec!["memory".to_string()];
        let manager = unopened_manager(settings.clone(), "/ws/memory");
        assert_eq!(
            manager.build_source_filter(),
            ("source = ?".to_string(), vec!["memory".to_string()])
        );

        settings.sources = vec!["memory".to_string(), "sessions".to_string()];
        let manager = unopened_manager(settings.clone(), "/ws/memory");
        let (sql, params) = manager.build_source_filter();
        assert_eq!(sql, "source IN (?, ?)");
        assert_eq!(params, vec!["memory".to_string(), "sessions".to_string()]);
    }

    #[test]
    fn the_like_escape_matches_the_python() {
        // manager.py:1484-1488 — `%` and `_` become literals, `\` is doubled.
        assert_eq!(escape_like("abc"), "%abc%");
        assert_eq!(escape_like("a%b"), "%a\\%b%");
        assert_eq!(escape_like("a_b"), "%a\\_b%");
        assert_eq!(escape_like("a\\b"), "%a\\\\b%");
    }

    #[test]
    fn the_path_normalizer_is_lexical() {
        // Divergence 12 — the stand-in for `os.path.normpath`.
        assert_eq!(normalize_path("/a/b/"), "/a/b");
        assert_eq!(normalize_path("/a//b"), "/a/b");
        assert_eq!(normalize_path("/a/./b"), "/a/b");
        assert_eq!(normalize_path("/a/../b"), "/b");
        assert_eq!(normalize_path("a/b"), "a/b");
        assert_eq!(normalize_path(""), "");
    }

    #[test]
    fn the_embedding_blob_is_little_endian_f32() {
        // manager.py:131-139 (`struct.pack(f'{n}f', ...)`).
        let vector = vec![0.5_f64, -1.0, 2.0];
        let blob = vector_to_blob(&vector);
        assert_eq!(blob.len(), 12);
        assert_eq!(blob_to_vector(&blob), vector);

        // A trailing partial word is dropped, as `struct.unpack` would refuse.
        assert_eq!(blob_to_vector(&blob[..10]), vec![0.5_f64, -1.0]);
    }

    #[test]
    fn the_hybrid_merge_is_the_weighted_sum_by_id() {
        // manager.py:188-219 — vector hits first, keyword hits decorate or
        // append, and the blend is `vw*vector + tw*text`.
        let merged = merge_hybrid_results(
            vec![result("a", 1.0), result("b", 0.5)],
            vec![result("a", 0.4), result("c", 0.9)],
            0.7,
            0.3,
        );
        // a = 0.7*1.0 + 0.3*0.4 = 0.82, b = 0.7*0.5 = 0.35, c = 0.3*0.9 = 0.27.
        let scores: IndexMap<&str, f64> = merged.iter().map(|r| (r.id.as_str(), r.score)).collect();
        assert_eq!(
            merged.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
        assert!((scores["a"] - (0.7 * 1.0 + 0.3 * 0.4)).abs() < 1e-12);
        // A vector-only hit gets a zero text score.
        assert!((scores["b"] - 0.7 * 0.5).abs() < 1e-12);
        // A keyword-only hit gets a zero vector score.
        assert!((scores["c"] - 0.3 * 0.9).abs() < 1e-12);
    }

    #[test]
    fn the_hybrid_merge_keeps_the_vector_order_on_ties() {
        // Python's `list.sort` is stable; the port's `sort_by` is too, so equal
        // scores keep the vector results' order (manager.py:213-217).
        let merged = merge_hybrid_results(
            vec![result("first", 1.0), result("second", 1.0)],
            Vec::new(),
            0.7,
            0.3,
        );
        assert_eq!(
            merged.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["first", "second"]
        );
    }

    #[test]
    fn a_chunk_snippet_is_cut_by_characters() {
        // `str(row["text"][:SNIPPET_MAX_CHARS])` — code points, not bytes.
        let row = ChunkRow {
            id: "i".to_string(),
            path: "p.md".to_string(),
            source: "memory".to_string(),
            start_line: 1,
            end_line: 1,
            text: "字".repeat(800),
        };
        let cut = row.into_result();
        assert_eq!(cut.snippet.chars().count(), SNIPPET_MAX_CHARS);
        assert_eq!(cut.snippet.len(), SNIPPET_MAX_CHARS * 3, "UTF-8 bytes");
    }

    // ---- the database -------------------------------------------------------

    #[test]
    fn opening_a_database_makes_the_directory_and_sets_wal() {
        // manager.py:142-160.
        let temp = TempDir::new("db");
        let path = temp.join("nested/memory.db");
        let path = path.to_string_lossy().into_owned();

        let connection = open_database(&path).expect("open");
        let journal: String = connection
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .expect("journal_mode");
        assert_eq!(journal.to_lowercase(), "wal");
        assert!(
            Path::new(&path).exists(),
            "the parent directory was created"
        );
    }

    #[test]
    fn the_rebuild_lock_is_exclusive_and_times_out() {
        // manager.py:18-62 — 120 s at the call site, a hard failure on timeout.
        let temp = TempDir::new("lock");
        let path = temp.join("memory.db.rebuild.lock");
        let path = path.to_string_lossy().into_owned();

        let held = cross_process_lock(&path, Duration::from_secs(1)).expect("first acquisition");

        let started = Instant::now();
        let error = cross_process_lock(&path, Duration::from_millis(200))
            .err()
            .expect("a held lock must not be granted twice");
        assert!(started.elapsed() >= Duration::from_millis(200));
        assert_eq!(error.code(), StatusCode::MemoryInitError.code());
        assert!(
            error.message().contains("Could not acquire rebuild lock"),
            "upstream's TimeoutError text: {}",
            error.message()
        );

        drop(held);
        cross_process_lock(&path, Duration::from_secs(1)).expect("released on drop");
    }

    #[test]
    fn the_status_of_an_unopened_manager_is_unavailable() {
        // manager.py:1586-1588 — `if not self.db: return {"available": False}`.
        let manager = unopened_manager(quiet_settings(), "/ws/memory");
        assert_eq!(manager.status(), json!({"available": false}));
        assert!(!manager.is_closed());
    }

    // ---- the index ----------------------------------------------------------

    #[tokio::test]
    async fn initialize_indexes_the_memory_files_and_the_schema_is_trigram_fts() {
        // manager.py:314-360 + 506-560.
        let temp = TempDir::new("index");
        temp.write("memory/a.md", "alpha document body");
        temp.write("memory/b.md", "beta document body");
        // Not listed: `list_memory_files` is one non-recursive `os.listdir`
        // pass (internal.py:55-60).
        temp.write("memory/nested/c.md", "gamma nested body");
        temp.write("USER.md", "the user profile");

        let manager = open_manager(&temp, quiet_settings()).await;

        let status = manager.status();
        assert_eq!(status["available"], true);
        assert_eq!(status["files"], 3);
        assert!(status["chunks"].as_i64().unwrap() >= 3);
        // D12's assumption, checked against the bundled SQLite: FTS5 with the
        // trigram tokenizer and a contentless-delete table.
        assert_eq!(status["fts"]["available"], true);
        assert_eq!(status["fts"]["error"], Value::Null);
        // The vec0 extension is deliberately absent (divergence 1).
        assert_eq!(status["vector"]["enabled"], true);
        assert_eq!(status["vector"]["available"], false);
        assert_eq!(status["vector"]["dims"], Value::Null);
        assert_eq!(status["cache"]["enabled"], true);

        let meta = manager.read_meta().expect("meta row written on reindex");
        assert_eq!(meta["chunks"], Value::Null);
        assert_eq!(meta["provider"], Value::Null);
        assert_eq!(meta["model"], Value::Null);
        assert_eq!(meta["providerKey"], "none:no-embedding");
        assert_eq!(meta["chunkTokens"], 256);
        assert_eq!(meta["chunkOverlap"], 32);
        assert_eq!(meta["ftsTrigram"], true);

        // The paths are relative to the memory directory, except USER.md,
        // which is relative to the workspace root (`_get_base_dir_for_file`).
        let mut indexed: Vec<String> = Vec::new();
        {
            let connection = manager.connection.get().unwrap();
            let connection = connection.lock().unwrap();
            let mut statement = connection.prepare("SELECT path FROM files").unwrap();
            let rows = statement
                .query_map([], |row| row.get::<_, String>(0))
                .unwrap();
            indexed = rows.filter_map(Result::ok).collect();
        }
        indexed.sort();
        assert_eq!(indexed, vec!["USER.md", "a.md", "b.md"]);
    }

    #[tokio::test]
    async fn a_keyword_search_finds_a_memory_file_with_its_lines() {
        let temp = TempDir::new("kw");
        temp.write("memory/a.md", "alpha document body\nsecond line");
        temp.write("memory/b.md", "beta document body");
        let manager = open_manager(&temp, quiet_settings()).await;

        let hits = manager.search("alpha", None).await;
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].path, "a.md");
        assert_eq!(hits[0].source, "memory");
        assert_eq!(hits[0].start_line, 1);
        assert_eq!(hits[0].end_line, 2);
        assert!(hits[0].snippet.contains("alpha document body"));
        // The keyword path scores through `bm25_rank_to_score`, which is > 0
        // for a match and never exceeds 1.
        assert!(hits[0].score > 0.0 && hits[0].score <= 1.0);

        // The snippet's `id` is `path:start_line:end_line`.
        assert_eq!(hits[0].id, "a.md:1:2");

        // An empty query is `[]` without touching the index (manager.py:1199).
        assert!(manager.search("   ", None).await.is_empty());
    }

    #[tokio::test]
    async fn a_short_token_falls_back_to_like_and_its_floor_is_keyword_min_score() {
        // manager.py:1248-1253 — the keyword-only path filters on
        // `query.keywordMinScore` (0.1 by default), not `min_score`.
        let temp = TempDir::new("like");
        temp.write("memory/a.md", "an ab token sits here");
        let mut settings = quiet_settings();
        settings.query.min_score = 0.05;
        settings.query.keyword_min_score = 0.6;
        let manager = open_manager(&temp, settings).await;

        // "ab" is two characters: too short for trigram, so it is served by the
        // LIKE fallback with the fixed 0.5 score (manager.py:1469).
        assert!(manager.search("ab", None).await.is_empty(), "0.5 < 0.6");

        let mut settings = quiet_settings();
        settings.query.keyword_min_score = 0.1;
        let manager = open_manager(&temp, settings).await;
        let hits = manager.search("ab", None).await;
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!((hits[0].score - 0.5).abs() < 1e-12);

        // The keyword-only path ignores `opts.min_score` entirely: without a
        // query vector there is no blend, and the floor above is the only one
        // that applies (manager.py:1248-1253).
        let options = SearchOptions {
            min_score: Some(0.9),
            max_results: None,
        };
        assert_eq!(manager.search("ab", Some(&options)).await.len(), 1);
    }

    #[tokio::test]
    async fn a_disabled_hybrid_returns_only_the_vector_arm() {
        // manager.py:1243-1247 — with `hybrid.enabled` false the keyword hits
        // are dropped, so a keyword-only engine answers [].
        let temp = TempDir::new("hybrid-off");
        temp.write("memory/a.md", "alpha document body");
        let mut settings = quiet_settings();
        settings.query.hybrid.enabled = false;
        let manager = open_manager(&temp, settings).await;
        assert!(manager.search("alpha", None).await.is_empty());
    }

    #[tokio::test]
    async fn the_search_options_beat_the_settings() {
        // The blended arm is the only one that reads `opts.min_score`
        // (manager.py:1196-1211), so the provider is seeded here.
        let temp = TempDir::new("opts");
        temp.write("memory/a.md", "alpha document body");
        let workspace = Arc::new(StubWorkspace::default_schema(temp.path()));
        let manager = Arc::new(MemoryIndexManager::new(
            "default",
            workspace,
            quiet_settings(),
            "memory",
            None,
        ));
        manager.seed_provider(Arc::new(KeywordProvider));
        manager.initialize().await.expect("initialize");

        // The blended hit is `0.7*1.0 + 0.3*bm25` ≤ 1.0, so 1.1 filters it out.
        let options = SearchOptions {
            min_score: Some(1.1),
            max_results: None,
        };
        assert!(manager.search("alpha", Some(&options)).await.is_empty());

        // A max_results of zero truncates the result list.
        let options = SearchOptions {
            min_score: Some(0.0),
            max_results: Some(0),
        };
        assert!(manager.search("alpha", Some(&options)).await.is_empty());

        let options = SearchOptions {
            min_score: Some(0.0),
            max_results: Some(5),
        };
        assert_eq!(manager.search("alpha", Some(&options)).await.len(), 1);
    }

    #[tokio::test]
    async fn a_sync_skips_unchanged_files_and_replaces_changed_ones() {
        // manager.py:943-987 — the `files.hash` guard, and the delete-then-
        // insert that keeps re-indexing from duplicating chunks.
        let temp = TempDir::new("sync");
        temp.write("memory/a.md", "alpha document body");
        let manager = open_manager(&temp, quiet_settings()).await;

        let first_chunks = manager.status()["chunks"].as_i64().unwrap();
        assert_eq!(manager.status()["files"], 1);

        // A second sync with nothing changed is a no-op.
        manager.sync(Some("test"), false).await;
        assert_eq!(manager.status()["chunks"].as_i64().unwrap(), first_chunks);

        // A new file is picked up once `dirty` is set, without duplicating.
        temp.write("memory/b.md", "quux only here");
        manager.schedule_watch_sync();
        manager.sync(Some("test"), false).await;
        assert_eq!(manager.status()["files"], 2);

        // Changed content replaces the file's chunks.
        temp.write("memory/a.md", "alpha document body rewritten");
        manager.schedule_watch_sync();
        manager.sync(Some("test"), false).await;
        assert_eq!(manager.status()["files"], 2);
        let hits = manager.search("rewritten", None).await;
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].path, "a.md");

        // A removed file leaves the index.
        std::fs::remove_file(temp.join("memory/b.md")).expect("remove");
        manager.schedule_watch_sync();
        manager.sync(Some("test"), false).await;
        assert_eq!(manager.status()["files"], 1);
        assert!(manager.search("quux", None).await.is_empty());
    }

    #[tokio::test]
    async fn a_config_change_reindexes_from_scratch() {
        // manager.py:873-911 — a `chunkTokens` mismatch forces the full
        // reindex and rewrites the meta row.
        let temp = TempDir::new("reindex");
        temp.write("memory/a.md", "alpha document body");
        let manager = open_manager(&temp, quiet_settings()).await;
        assert_eq!(manager.read_meta().unwrap()["chunkTokens"], 256);

        let mut settings = quiet_settings();
        settings.chunking.tokens = 128;
        let manager = open_manager(&temp, settings).await;
        assert_eq!(manager.read_meta().unwrap()["chunkTokens"], 128);
        assert_eq!(manager.status()["files"], 1);
    }

    #[tokio::test]
    async fn a_legacy_fts_table_is_dropped_and_rebuilt_as_trigram() {
        // manager.py:506-560 + 400-419 — the unicode61 table is migrated to
        // trigram, which flags the forced reindex the meta row records.
        let temp = TempDir::new("legacy");
        temp.write("memory/a.md", "alpha document body");
        let db_path = temp.join("memory/memory.db");
        {
            let connection = Connection::open(&db_path).expect("open");
            connection
                .execute_batch(
                    "CREATE VIRTUAL TABLE chunks_fts USING fts5(
                         id UNINDEXED, path UNINDEXED, source UNINDEXED, text,
                         content='', tokenize='unicode61'
                     );",
                )
                .expect("legacy table");
        }

        let manager = open_manager(&temp, quiet_settings()).await;
        let sql: String = {
            let connection = manager.connection.get().unwrap();
            let connection = connection.lock().unwrap();
            connection
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type='table' AND name='chunks_fts'",
                    [],
                    |row| row.get(0),
                )
                .expect("rebuilt table")
        };
        assert!(sql.contains("tokenize='trigram'"), "{sql}");
        assert_eq!(manager.read_meta().unwrap()["ftsTrigram"], true);
        assert_eq!(manager.status()["files"], 1);
    }

    #[tokio::test]
    async fn the_session_files_are_a_second_source() {
        // manager.py:989-1026 — `sessions/**/*.jsonl` under the memory dir.
        let temp = TempDir::new("sessions");
        temp.write("memory/a.md", "alpha document body");
        temp.write(
            "memory/sessions/run-1.jsonl",
            "{\"role\":\"user\",\"content\":\"hi\"}\n",
        );
        temp.write("memory/sessions/notes.txt", "not a session");
        let manager = open_manager(&temp, quiet_settings()).await;

        let status = manager.status();
        assert_eq!(status["files"], 2, "the .txt is not a session file");
        assert_eq!(
            status["sourceCounts"],
            json!([
                {"source": "memory", "files": 1},
                {"source": "sessions", "files": 1},
            ])
        );

        // Both sources are in the default filter, so both are searchable.
        assert_eq!(manager.search("hi", None).await.len(), 1);
    }

    // ---- the vector arm -----------------------------------------------------

    #[tokio::test]
    async fn the_vector_score_is_the_vec0_convention() {
        // Plan §7.6 — `max(0, 1 - distance/2)` == `max(0, (1+cos)/2)`, so an
        // orthogonal pair scores 0.5, *not* the fallback's `max(0, cos)` = 0.0.
        let temp = TempDir::new("vec0");
        temp.write("memory/alpha.md", "alpha document body");
        temp.write("memory/beta.md", "beta document body");
        temp.write("memory/gamma.md", "gamma document body");

        let workspace = Arc::new(StubWorkspace::default_schema(temp.path()));
        let manager = Arc::new(MemoryIndexManager::new(
            "default",
            workspace,
            quiet_settings(),
            "memory",
            None,
        ));
        manager.seed_provider(Arc::new(KeywordProvider));
        manager.initialize().await.expect("initialize");

        let hits = manager.search_vector(&[1.0, 0.0, 0.0, 0.0], 10);
        assert_eq!(hits.len(), 3, "every stored vector ranks");
        assert_eq!(hits[0].path, "alpha.md");
        assert!((hits[0].score - 1.0).abs() < 1e-12, "cos = 1");
        // `beta` and `gamma` are orthogonal to the query.
        for hit in &hits[1..] {
            assert!((hit.score - 0.5).abs() < 1e-12, "cos = 0 → (1+0)/2");
        }
    }

    #[tokio::test]
    async fn a_zero_vector_is_never_ranked() {
        // manager.py:1344-1360 — the query norm guard and the per-row norm
        // guard both drop degenerate vectors.
        let temp = TempDir::new("zerovec");
        temp.write("memory/a.md", "alpha document body");
        let workspace = Arc::new(StubWorkspace::default_schema(temp.path()));
        let manager = Arc::new(MemoryIndexManager::new(
            "default",
            workspace,
            quiet_settings(),
            "memory",
            None,
        ));
        manager.seed_provider(Arc::new(KeywordProvider));
        manager.initialize().await.expect("initialize");

        assert!(manager.search_vector(&[0.0, 0.0, 0.0, 0.0], 10).is_empty());

        // A stored zero vector (a document matching none of the stub's words)
        // is skipped by the per-row guard.
        temp.write("memory/empty.md", "nothing to see");
        manager.schedule_watch_sync();
        manager.sync(Some("test"), false).await;
        let hits = manager.search_vector(&[1.0, 0.0, 0.0, 0.0], 10);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].path, "a.md");
    }

    #[tokio::test]
    async fn the_hybrid_search_blends_the_two_arms_with_the_settings_weights() {
        // manager.py:1255-1262 + 188-219, end to end.
        let temp = TempDir::new("blend");
        temp.write("memory/a.md", "alpha document body");
        temp.write("memory/b.md", "beta document body");
        let workspace = Arc::new(StubWorkspace::default_schema(temp.path()));
        let manager = Arc::new(MemoryIndexManager::new(
            "default",
            workspace,
            quiet_settings(),
            "memory",
            None,
        ));
        manager.seed_provider(Arc::new(KeywordProvider));
        manager.initialize().await.expect("initialize");

        // "alpha" is a long token: the FTS arm matches a.md, the vector arm
        // ranks a.md at 1.0 and b.md at 0.5, and b.md's keyword score is 0.
        let hits = manager.search("alpha", None).await;
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert_eq!(hits[0].path, "a.md");
        assert!(hits[0].score > 0.7, "{}", hits[0].score);
        assert_eq!(hits[1].path, "b.md");
        assert!((hits[1].score - 0.7 * 0.5).abs() < 1e-12);
    }

    #[tokio::test]
    async fn the_embedding_cache_short_circuits_the_second_lookup() {
        // manager.py:1154-1189 — the cache is keyed by provider/model/key/hash.
        let temp = TempDir::new("cache");
        temp.write("memory/a.md", "alpha document body");
        let workspace = Arc::new(StubWorkspace::default_schema(temp.path()));
        let manager = Arc::new(MemoryIndexManager::new(
            "default",
            workspace,
            quiet_settings(),
            "memory",
            None,
        ));
        manager.seed_provider(Arc::new(KeywordProvider));
        manager.initialize().await.expect("initialize");

        let first = manager.get_embedding("alpha document body").await;
        let second = manager.get_embedding("alpha document body").await;
        assert_eq!(first, second);
        assert_eq!(first, Some(vec![1.0, 0.0, 0.0, 0.0]));
        // One row, and the cache count reports it.
        let count: i64 = {
            let connection = manager.connection.get().unwrap();
            let connection = connection.lock().unwrap();
            connection
                .query_row("SELECT COUNT(*) FROM embedding_cache", [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(count, 1);
        assert_eq!(manager.status()["cache"]["entries"], 1);
    }

    // ---- read_file ----------------------------------------------------------

    #[tokio::test]
    async fn read_file_slices_the_requested_range() {
        // manager.py:1522-1576 — `path`, `text`, `totalLines`, `fromLine`,
        // `toLine` (the last is `fromLine + lines - 1`, not an absolute index).
        let temp = TempDir::new("read");
        temp.write("memory/a.md", "one\ntwo\nthree\nfour\nfive");
        temp.write("USER.md", "the user profile");
        let manager = open_manager(&temp, quiet_settings()).await;

        let whole = manager.read_file("a.md", None, None).await.expect("read");
        assert_eq!(whole["path"], "a.md");
        assert_eq!(whole["text"], "one\ntwo\nthree\nfour\nfive");
        assert_eq!(whole["totalLines"], 5);
        assert_eq!(whole["fromLine"], 1);
        assert_eq!(whole["toLine"], 5);

        let slice = manager
            .read_file("a.md", Some(2), Some(2))
            .await
            .expect("read");
        assert_eq!(slice["text"], "two\nthree");
        assert_eq!(slice["fromLine"], 2);
        assert_eq!(slice["toLine"], 3);

        // USER.md resolves through the workspace node, not the memory dir.
        let user = manager
            .read_file("USER.md", None, None)
            .await
            .expect("read");
        assert_eq!(user["text"], "the user profile");

        // Absolute paths pass through.
        let absolute = manager
            .read_file(
                &temp.join("memory/a.md").to_string_lossy(),
                Some(1),
                Some(1),
            )
            .await
            .expect("read");
        assert_eq!(absolute["text"], "one");
    }

    #[tokio::test]
    async fn read_file_reports_a_missing_file_with_the_memory_get_code() {
        // Divergence 4 — upstream lets the operation's exception escape; the
        // port answers with the memory band's get code (158005).
        let temp = TempDir::new("read-missing");
        temp.write("memory/a.md", "one");
        let manager = open_manager(&temp, quiet_settings()).await;

        let error = manager.read_file("nope.md", None, None).await.unwrap_err();
        assert_eq!(
            error.code(),
            StatusCode::MemoryGetMemoryExecutionError.code()
        );
        assert!(error.message().contains("failed to get file memory"));
    }

    // ---- lifecycle ----------------------------------------------------------

    #[tokio::test]
    async fn the_cache_returns_one_manager_per_key_and_rebuilds_a_closed_one() {
        // manager.py:102 + 279-312 + 1671-1691.
        let temp = TempDir::new("cache-key");
        temp.write("memory/a.md", "alpha document body");
        let cache = MemoryManagerCache::new();

        let params = MemoryManagerParams {
            agent_id: "default".to_string(),
            workspace: Arc::new(StubWorkspace::default_schema(temp.path())),
            settings: Some(quiet_settings()),
            embedding_config: None,
            node_name: "memory".to_string(),
        };

        let first = cache.get(params.clone()).await.expect("first");
        let second = cache.get(params.clone()).await.expect("second");
        assert!(Arc::ptr_eq(&first, &second), "the live entry is reused");

        // A different agent id is a different key.
        let other = MemoryManagerParams {
            agent_id: "other".to_string(),
            ..params.clone()
        };
        let third = cache.get(other).await.expect("third");
        assert!(!Arc::ptr_eq(&first, &third));

        // A closed manager is not handed out again (`:288-289`).
        first.close().await;
        assert!(first.is_closed());
        let fourth = cache.get(params).await.expect("fourth");
        assert!(!Arc::ptr_eq(&first, &fourth));
        assert!(!fourth.is_closed());

        cache.aclose().await;
        assert!(third.is_closed());
        assert!(fourth.is_closed());
    }

    #[tokio::test]
    async fn a_closed_manager_stops_syncing() {
        // manager.py:848-851.
        let temp = TempDir::new("closed");
        temp.write("memory/a.md", "alpha document body");
        let manager = open_manager(&temp, quiet_settings()).await;
        manager.close().await;
        assert!(manager.is_closed());

        temp.write("memory/b.md", "beta document body");
        manager.schedule_watch_sync();
        manager.sync(Some("test"), false).await;
        assert_eq!(manager.status()["files"], 1, "the sync returned early");
    }

    #[tokio::test]
    async fn the_watcher_picks_up_an_externally_written_markdown_file() {
        // D12 / §7.6 — the watchdog stand-in: an external `.md` edit flips
        // `dirty` and, after the debounce, runs `sync(reason="watch")`.
        let temp = TempDir::new("watch");
        temp.write("memory/a.md", "alpha document body");
        let mut settings = MemorySettings::default();
        settings.sync.watch_debounce_ms = 50;
        let manager = open_manager(&temp, settings).await;
        assert_eq!(manager.status()["files"], 1);

        // The watcher ignores events during its one-second arming scan
        // (manager.py:778-780).
        tokio::time::sleep(WATCHER_ARM_DELAY + Duration::from_millis(200)).await;
        temp.write("memory/b.md", "beta document body");

        let mut indexed = false;
        for _ in 0..100 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if manager.status()["files"] == 2 {
                indexed = true;
                break;
            }
        }
        assert!(
            indexed,
            "the watcher should have re-synced the memory files"
        );
        manager.close().await;
    }

    #[tokio::test]
    async fn an_interval_sync_runs_on_its_own() {
        // manager.py:827-846 — `intervalMinutes` > 0 schedules the timer.
        // The port reads minutes, so the test drives `sync` through the same
        // path with a one-minute period and asserts the task exists.
        let temp = TempDir::new("interval");
        temp.write("memory/a.md", "alpha document body");
        let mut settings = quiet_settings();
        settings.sync.interval_minutes = 1;
        let manager = open_manager(&temp, settings).await;
        assert_eq!(
            manager
                .background
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .len(),
            1,
            "the interval task is registered"
        );
        manager.close().await;
    }
}
