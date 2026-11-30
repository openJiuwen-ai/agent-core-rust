//! Text-only versioned memory. SQLite journals file revisions before indexing;
//! only the current ready generation participates in recall.
pub mod codec;
pub mod reconcile;
use crate::runtime::{Cancellation, ErrorKind, Result, RuntimeError};
use async_trait::async_trait;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryScope {
    pub project: String,
    pub repo: Option<String>,
    pub branch: Option<String>,
    pub worktree: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryDocument {
    pub id: String,
    pub scope: MemoryScope,
    pub version: u64,
    pub category: String,
    pub content: String,
    pub deleted: bool,
    pub updated_at: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmbeddingIdentity {
    pub provider: String,
    pub model: String,
    pub dimension: usize,
}
#[async_trait]
pub trait EmbeddingProvider: Send + Sync {
    fn identity(&self) -> EmbeddingIdentity;
    async fn embed(&self, text: &[String], cancel: &Cancellation) -> Result<Vec<Vec<f32>>>;
}
/// Real OpenAI-compatible HTTP embeddings. Credentials are deliberately neither
/// Debug nor Serialize, and upstream error bodies never enter persisted errors.
pub struct HttpEmbeddingProvider {
    client: reqwest::Client,
    endpoint: String,
    api_key: String,
    identity: EmbeddingIdentity,
}
impl HttpEmbeddingProvider {
    pub fn new(endpoint: String, api_key: String, mut identity: EmbeddingIdentity) -> Result<Self> {
        let url = reqwest::Url::parse(&endpoint).map_err(|_| invalid("invalid embedding URL"))?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || identity.dimension == 0
        {
            return Err(invalid(
                "embedding endpoint must not contain credentials/query; dimension must be positive",
            ));
        }
        if url.scheme() != "https"
            && !(url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        {
            return Err(invalid("embedding endpoint requires HTTPS or loopback"));
        }
        identity.provider = format!("{}@{}", identity.provider, url);
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| provider_error())?;
        Ok(Self {
            client,
            endpoint,
            api_key,
            identity,
        })
    }
}
#[async_trait]
impl EmbeddingProvider for HttpEmbeddingProvider {
    fn identity(&self) -> EmbeddingIdentity {
        self.identity.clone()
    }
    async fn embed(&self, text: &[String], cancel: &Cancellation) -> Result<Vec<Vec<f32>>> {
        let request = async {
            let response = self
                .client
                .post(&self.endpoint)
                .bearer_auth(&self.api_key)
                .json(&serde_json::json!({"model": self.identity.model, "input": text}))
                .send()
                .await
                .map_err(|_| provider_error())?;
            if !response.status().is_success() {
                return Err(provider_error());
            }
            #[derive(Deserialize)]
            struct Item {
                index: usize,
                embedding: Vec<f32>,
            }
            #[derive(Deserialize)]
            struct Response {
                data: Vec<Item>,
            }
            let mut body: Response = response.json().await.map_err(|_| provider_error())?;
            body.data.sort_by_key(|v| v.index);
            if body.data.len() != text.len()
                || body.data.iter().enumerate().any(|(i, v)| i != v.index)
            {
                return Err(provider_error());
            }
            let vectors: Vec<_> = body.data.into_iter().map(|v| v.embedding).collect();
            validate_vectors(&vectors, text.len(), self.identity.dimension)?;
            Ok(vectors)
        };
        tokio::select! { biased; _ = cancel.cancelled() => Err(cancelled()), result = request => result }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecallHit {
    pub document_id: String,
    pub version: u64,
    pub chunk: usize,
    pub text: String,
    pub score: f32,
    pub source: String,
    pub scope: MemoryScope,
}
pub struct RecallRequest {
    pub scope: MemoryScope,
    pub query: String,
    pub top_k: usize,
    pub max_chars: usize,
    pub deadline: tokio::time::Instant,
    pub cancel: Cancellation,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexStatus {
    pub pending: usize,
    pub ready: usize,
    pub rebuild_required: usize,
}
#[async_trait]
pub trait MemoryService: Send + Sync {
    /// Optional source-directory synchronization before a run's recall. Services
    /// without a source directory explicitly report Unsupported.
    async fn synchronize(&self, _scope: &MemoryScope, _cancel: &Cancellation) -> Result<()> {
        Err(RuntimeError::new(
            ErrorKind::Unsupported,
            "memory service has no source directory",
        ))
    }

    async fn write(
        &self,
        scope: MemoryScope,
        category: String,
        content: String,
        cancel: &Cancellation,
    ) -> Result<MemoryDocument>;
    async fn edit(
        &self,
        scope: &MemoryScope,
        id: &str,
        expected_version: u64,
        content: String,
        cancel: &Cancellation,
    ) -> Result<MemoryDocument>;
    fn delete(&self, scope: &MemoryScope, id: &str, expected_version: u64) -> Result<()>;
    fn read(&self, scope: &MemoryScope, id: &str) -> Result<MemoryDocument>;
    async fn recall(&self, request: RecallRequest) -> Result<Vec<RecallHit>>;
    fn index_status(&self, scope: &MemoryScope) -> Result<IndexStatus>;
}
pub struct CodingMemory {
    conn: Mutex<rusqlite::Connection>,
    root: PathBuf,
    provider: Arc<dyn EmbeddingProvider>,
    max_chunks: usize,
}
fn invalid(s: &str) -> RuntimeError {
    RuntimeError::new(ErrorKind::InvalidInput, s)
}
fn storage() -> RuntimeError {
    RuntimeError::new(ErrorKind::Storage, "memory storage operation failed")
}
fn cancelled() -> RuntimeError {
    RuntimeError::new(ErrorKind::Cancelled, "memory operation cancelled")
}
fn provider_error() -> RuntimeError {
    RuntimeError {
        kind: ErrorKind::Provider,
        message: "embedding request failed or returned invalid vectors".into(),
        retriable: true,
    }
}
fn scope_key(scope: &MemoryScope) -> String {
    serde_json::to_string(scope).unwrap()
}
fn validate_vectors(v: &[Vec<f32>], count: usize, dim: usize) -> Result<()> {
    if v.len() != count
        || dim == 0
        || v.iter().any(|v| {
            v.len() != dim
                || v.iter().any(|x| !x.is_finite())
                || v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() == 0.0
        })
    {
        return Err(provider_error());
    }
    Ok(())
}
fn content_hash(text: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn source_conflict() -> RuntimeError {
    RuntimeError::new(
        ErrorKind::Conflict,
        "memory source changed or is missing; import the edited Markdown explicitly",
    )
}
fn chunks(text: &str) -> Vec<String> {
    text.chars()
        .collect::<Vec<_>>()
        .chunks(1000)
        .map(|c| c.iter().collect())
        .collect()
}
fn terms(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
impl CodingMemory {
    pub fn open(
        root: impl AsRef<Path>,
        provider: Arc<dyn EmbeddingProvider>,
        max_chunks: usize,
    ) -> Result<Self> {
        if max_chunks == 0 || provider.identity().dimension == 0 {
            return Err(invalid("memory limits must be positive"));
        }
        std::fs::create_dir_all(root.as_ref()).map_err(|_| storage())?;
        let conn = rusqlite::Connection::open(root.as_ref().join("index.sqlite"))
            .map_err(|_| storage())?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| storage())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS memory_documents(id TEXT PRIMARY KEY, scope TEXT NOT NULL, version INTEGER NOT NULL, data TEXT NOT NULL, status TEXT NOT NULL, embedding TEXT);
            CREATE TABLE IF NOT EXISTS memory_chunks(document_id TEXT NOT NULL, version INTEGER NOT NULL, chunk INTEGER NOT NULL, text TEXT NOT NULL, vector TEXT NOT NULL, PRIMARY KEY(document_id,version,chunk));
            CREATE TABLE IF NOT EXISTS memory_source_revisions(document_id TEXT NOT NULL, version INTEGER NOT NULL, hash TEXT NOT NULL, PRIMARY KEY(document_id,version));
            CREATE TABLE IF NOT EXISTS memory_chunk_cache(document_id TEXT NOT NULL, embedding TEXT NOT NULL, hash TEXT NOT NULL, text TEXT NOT NULL, vector TEXT NOT NULL, PRIMARY KEY(document_id,embedding,hash));
            CREATE INDEX IF NOT EXISTS memory_scope ON memory_documents(scope,status);").map_err(|_| storage())?;
        Ok(Self {
            conn: Mutex::new(conn),
            root: root.as_ref().to_path_buf(),
            provider,
            max_chunks,
        })
    }
    /// Page current revisions, including pending writes, for repair/UI. A failed
    /// initial embedding must not make the successfully journaled document lost.
    pub fn list(
        &self,
        scope: &MemoryScope,
        after_id: &str,
        limit: usize,
    ) -> Result<Vec<MemoryDocument>> {
        let conn = self.conn.lock().map_err(|_| storage())?;
        let mut statement = conn
            .prepare(
                "SELECT data FROM memory_documents WHERE scope=?1 AND id>?2 ORDER BY id LIMIT ?3",
            )
            .map_err(|_| storage())?;
        let rows = statement
            .query_map(
                params![scope_key(scope), after_id, limit.min(1000)],
                |row| row.get::<_, String>(0),
            )
            .map_err(|_| storage())?;
        rows.map(|row| serde_json::from_str(&row.map_err(|_| storage())?).map_err(|_| storage()))
            .collect()
    }
    fn revision(&self, document: &MemoryDocument, expected: u64) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| storage())?;
        let data = serde_json::to_string(document).map_err(|_| storage())?;
        let n = if expected == 0 { conn.execute("INSERT OR IGNORE INTO memory_documents VALUES (?1,?2,?3,?4,'pending',NULL)", params![document.id, scope_key(&document.scope), document.version, data]) }
        else { conn.execute("UPDATE memory_documents SET version=?3,data=?4,status='pending',embedding=NULL WHERE id=?1 AND scope=?2 AND version=?5", params![document.id, scope_key(&document.scope), document.version, data, expected]) }.map_err(|_| storage())?;
        if n != 1 {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "memory version conflict",
            ));
        }
        drop(conn);
        self.publish_revision(document)
    }
    fn source_path(&self, document: &MemoryDocument) -> Result<PathBuf> {
        // Imported identities must never become arbitrary filesystem paths.
        uuid::Uuid::parse_str(&document.id).map_err(|_| invalid("invalid memory id"))?;
        Ok(self
            .root
            .join(format!("{}-{}.md", document.id, document.version)))
    }
    fn markdown(document: &MemoryDocument) -> Result<String> {
        let mut metadata = serde_json::to_value(document).map_err(|_| storage())?;
        metadata.as_object_mut().unwrap().remove("content");
        metadata["content_hash"] = content_hash(&document.content).into();
        Ok(format!("---\n{}\n---\n{}", metadata, document.content))
    }
    fn parse_markdown(&self, markdown: &str) -> Result<MemoryDocument> {
        if markdown.len() > self.max_chunks.saturating_mul(4000).saturating_add(65536) {
            return Err(invalid("memory source exceeds size bound"));
        }
        let (header, body) = markdown
            .strip_prefix("---\n")
            .and_then(|s| s.split_once("\n---\n"))
            .ok_or_else(|| invalid("expected JSON frontmatter in Markdown"))?;
        let mut value: serde_json::Value =
            serde_json::from_str(header).map_err(|_| invalid("invalid memory frontmatter"))?;
        let object = value
            .as_object_mut()
            .ok_or_else(|| invalid("invalid memory frontmatter"))?;
        object.insert("content".into(), body.into());
        let document: MemoryDocument =
            serde_json::from_value(value).map_err(|_| invalid("invalid memory metadata"))?;
        self.source_path(&document)?;
        if document.version == 0
            || document.version > i64::MAX as u64
            || document.scope.project.is_empty()
            || (!document.deleted && document.content.trim().is_empty())
            || (document.deleted && !document.content.is_empty())
            || document.content.chars().count() > self.max_chunks.saturating_mul(1000)
        {
            return Err(invalid("invalid memory source"));
        }
        Ok(document)
    }
    fn source_matches(&self, document: &MemoryDocument) -> Result<bool> {
        let path = self.source_path(document)?;
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(storage()),
        };
        if !metadata.file_type().is_file()
            || metadata.len() > self.max_chunks.saturating_mul(4000).saturating_add(65536) as u64
        {
            return Ok(false);
        }
        use std::io::Read;
        let limit = self.max_chunks.saturating_mul(4000).saturating_add(65536) as u64;
        let mut source = String::new();
        std::fs::File::open(path)
            .map_err(|_| storage())?
            .take(limit + 1)
            .read_to_string(&mut source)
            .map_err(|_| storage())?;
        if source.len() as u64 > limit {
            return Ok(false);
        }
        let header = source
            .strip_prefix("---\n")
            .and_then(|s| s.split_once("\n---\n"));
        if let Some((header, body)) = header {
            if let Ok(metadata) = serde_json::from_str::<serde_json::Value>(header) {
                if let Some(hash) = metadata.get("content_hash") {
                    if hash.as_str() != Some(content_hash(body).as_str()) {
                        return Ok(false);
                    }
                }
            }
        }
        let parsed = match self.parse_markdown(&source) {
            Ok(parsed) => parsed,
            Err(_) => return Ok(false),
        };
        // Compare all metadata as well as content; old files without hashes remain valid.
        Ok(serde_json::to_value(parsed).map_err(|_| storage())?
            == serde_json::to_value(document).map_err(|_| storage())?)
    }
    fn record_source(&self, document: &MemoryDocument) -> Result<()> {
        self.conn
            .lock()
            .map_err(|_| storage())?
            .execute(
                "INSERT OR IGNORE INTO memory_source_revisions VALUES (?1,?2,?3)",
                params![
                    document.id,
                    document.version,
                    content_hash(&document.content)
                ],
            )
            .map_err(|_| storage())?;
        Ok(())
    }
    fn write_file(&self, document: &MemoryDocument) -> Result<()> {
        let target = self.source_path(document)?;
        if target.try_exists().map_err(|_| storage())? {
            return if self.source_matches(document)? {
                self.record_source(document)
            } else {
                Err(source_conflict())
            };
        }
        let published: bool = self.conn.lock().map_err(|_| storage())?.query_row(
            "SELECT EXISTS(SELECT 1 FROM memory_source_revisions WHERE document_id=?1 AND version=?2)",
            params![document.id, document.version], |r| r.get(0)).map_err(|_| storage())?;
        if published {
            return Err(source_conflict());
        }
        let content = Self::markdown(document)?;
        let temporary = self.root.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
        use std::io::Write;
        let result = (|| {
            {
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&temporary)
                    .map_err(|_| storage())?;
                file.write_all(content.as_bytes())
                    .and_then(|_| file.sync_all())
                    .map_err(|_| storage())?;
            }
            // Atomic no-clobber publication: a concurrent editor's file is never replaced.
            // The temp handle is closed first; Windows rejects hard_link on an open file.
            match std::fs::hard_link(&temporary, &target) {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    if !self.source_matches(document)? {
                        return Err(source_conflict());
                    }
                }
                Err(_) => return Err(storage()),
            }
            crate::services::workspace::sync_directory(&self.root).map_err(|_| storage())
        })();
        let _ = std::fs::remove_file(temporary);
        result?;
        self.record_source(document)
    }
    /// Explicitly import Rust JSON or Python line-frontmatter Markdown. Existing IDs require the current
    /// version and unchanged ownership/category. New IDs retain their source version.
    /// Caller supplies the authorized scope; frontmatter cannot expand it.
    pub async fn import_markdown(
        &self,
        scope: &MemoryScope,
        markdown: &str,
        cancel: &Cancellation,
    ) -> Result<MemoryDocument> {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        if markdown.len() > self.max_chunks.saturating_mul(4000).saturating_add(65536) {
            return Err(invalid("memory source exceeds size bound"));
        }
        let normalized = markdown.replace("\r\n", "\n");
        let markdown = normalized.as_str();
        // Python files have no Rust identity/version/scope. Import as a new
        // document in the caller's authorized scope; never trust source ownership.
        let header = markdown
            .trim_start()
            .strip_prefix("---\n")
            .and_then(|s| s.split_once("\n---"));
        if header.is_some_and(|(h, _)| !h.trim_start().starts_with('{')) {
            if markdown.len() > self.max_chunks.saturating_mul(4000).saturating_add(65536) {
                return Err(invalid("memory source exceeds size bound"));
            }
            let decoded = codec::PythonMemory::parse(markdown)?;
            return self
                .write(
                    scope.clone(),
                    decoded.category.clone(),
                    decoded.markdown()?,
                    cancel,
                )
                .await;
        }
        let mut imported = self.parse_markdown(markdown)?;
        if imported.deleted || &imported.scope != scope {
            return Err(invalid("memory import scope mismatch"));
        }
        match self.read_journal(scope, &imported.id) {
            Ok(current) => {
                if imported.version != current.version || imported.category != current.category {
                    return Err(source_conflict());
                }
                if imported.content == current.content && self.source_matches(&current)? {
                    self.index(&current, cancel).await?;
                    return Ok(current);
                }
                imported.version = current
                    .version
                    .checked_add(1)
                    .ok_or_else(|| invalid("version overflow"))?;
                imported.updated_at = Self::now();
                self.revision(&imported, current.version)?;
            }
            Err(error) if error.kind == ErrorKind::NotFound => {
                self.revision(&imported, 0)?;
            }
            Err(error) => return Err(error),
        }
        self.index(&imported, cancel).await?;
        Ok(imported)
    }
    pub async fn rebuild(
        &self,
        scope: &MemoryScope,
        id: &str,
        cancel: &Cancellation,
    ) -> Result<()> {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let document = self.read_journal(scope, id)?;
        let state: String = self
            .conn
            .lock()
            .map_err(|_| storage())?
            .query_row(
                "SELECT status FROM memory_documents WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| storage())?;
        if state == "ready" && !self.source_matches(&document)? {
            return Err(source_conflict());
        }
        self.index(&document, cancel).await
    }
    async fn index(&self, document: &MemoryDocument, cancel: &Cancellation) -> Result<()> {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        self.write_file(document)?;
        let text = chunks(&document.content);
        if text.len() > self.max_chunks {
            return Err(invalid("document exceeds index bound"));
        }
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let identity = self.provider.identity();
        let embedding = serde_json::to_string(&identity).map_err(|_| storage())?;
        let mut cached = HashMap::new();
        {
            let conn = self.conn.lock().map_err(|_| storage())?;
            let mut stmt = conn.prepare("SELECT hash,text,vector FROM memory_chunk_cache WHERE document_id=?1 AND embedding=?2 LIMIT ?3").map_err(|_| storage())?;
            let rows = stmt
                .query_map(params![document.id, embedding, self.max_chunks], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(|_| storage())?;
            for row in rows {
                let (hash, body, vector) = row.map_err(|_| storage())?;
                let vector: Vec<f32> = serde_json::from_str(&vector).map_err(|_| storage())?;
                validate_vectors(std::slice::from_ref(&vector), 1, identity.dimension)?;
                if hash != content_hash(&body) {
                    return Err(storage());
                }
                cached.insert(body, vector);
            }
        }
        let mut missing = Vec::new();
        let mut seen = HashSet::new();
        for body in &text {
            if !cached.contains_key(body) && seen.insert(body.clone()) {
                missing.push(body.clone());
            }
        }
        if !missing.is_empty() {
            let fresh = self.provider.embed(&missing, cancel).await?;
            validate_vectors(&fresh, missing.len(), identity.dimension)?;
            cached.extend(missing.into_iter().zip(fresh));
        }
        if self.provider.identity() != identity {
            return Err(provider_error());
        }
        let vectors: Vec<_> = text.iter().map(|body| cached[body].clone()).collect();
        if !self.source_matches(document)? {
            return Err(source_conflict());
        }
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let mut conn = self.conn.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        let n = tx.execute("UPDATE memory_documents SET status='ready',embedding=?3 WHERE id=?1 AND version=?2 AND status!='deleted'", params![document.id, document.version, embedding]).map_err(|_| storage())?;
        if n != 1 {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "document changed while embedding",
            ));
        }
        tx.execute(
            "DELETE FROM memory_chunks WHERE document_id=?1",
            [&document.id],
        )
        .map_err(|_| storage())?;
        tx.execute(
            "DELETE FROM memory_chunk_cache WHERE document_id=?1",
            [&document.id],
        )
        .map_err(|_| storage())?;
        for (i, (text, vector)) in text.iter().zip(vectors).enumerate() {
            tx.execute(
                "INSERT OR IGNORE INTO memory_chunk_cache VALUES (?1,?2,?3,?4,?5)",
                params![
                    document.id,
                    embedding,
                    content_hash(text),
                    text,
                    serde_json::to_string(&vector).unwrap()
                ],
            )
            .map_err(|_| storage())?;
            tx.execute(
                "INSERT INTO memory_chunks VALUES (?1,?2,?3,?4,?5)",
                params![
                    document.id,
                    document.version,
                    i,
                    text,
                    serde_json::to_string(&vector).unwrap()
                ],
            )
            .map_err(|_| storage())?;
        }
        tx.commit().map_err(|_| storage())?;
        Ok(())
    }
    fn read_journal(&self, scope: &MemoryScope, id: &str) -> Result<MemoryDocument> {
        let conn = self.conn.lock().map_err(|_| storage())?;
        let data: Option<String> = conn
            .query_row(
                "SELECT data FROM memory_documents WHERE id=?1 AND scope=?2",
                params![id, scope_key(scope)],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        let document: MemoryDocument = serde_json::from_str(
            &data.ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "memory not found"))?,
        )
        .map_err(|_| storage())?;
        if document.deleted {
            return Err(RuntimeError::new(ErrorKind::NotFound, "memory deleted"));
        }
        Ok(document)
    }
    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }
}
#[async_trait]
impl MemoryService for CodingMemory {
    async fn synchronize(&self, scope: &MemoryScope, cancel: &Cancellation) -> Result<()> {
        self.reconcile_directory(scope, self.max_chunks.saturating_mul(16).max(1024), cancel)
            .await
            .map(|_| ())
    }

    async fn write(
        &self,
        scope: MemoryScope,
        category: String,
        content: String,
        cancel: &Cancellation,
    ) -> Result<MemoryDocument> {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        if content.trim().is_empty()
            || content.chars().count() > self.max_chunks.saturating_mul(1000)
            || scope.project.is_empty()
        {
            return Err(invalid("invalid memory content or scope"));
        }
        let document = MemoryDocument {
            id: uuid::Uuid::new_v4().to_string(),
            scope,
            version: 1,
            category,
            content,
            deleted: false,
            updated_at: Self::now(),
        };
        self.revision(&document, 0)?;
        // Failure leaves a discoverable pending revision; never report indexed success.
        self.index(&document, cancel).await?;
        Ok(document)
    }
    async fn edit(
        &self,
        scope: &MemoryScope,
        id: &str,
        expected: u64,
        content: String,
        cancel: &Cancellation,
    ) -> Result<MemoryDocument> {
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        if content.trim().is_empty()
            || content.chars().count() > self.max_chunks.saturating_mul(1000)
        {
            return Err(invalid("invalid memory content"));
        }
        let mut document = self.read(scope, id)?;
        if document.version != expected {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "memory version conflict",
            ));
        }
        document.version += 1;
        document.content = content;
        document.updated_at = Self::now();
        self.revision(&document, expected)?;
        self.index(&document, cancel).await?;
        Ok(document)
    }
    fn delete(&self, scope: &MemoryScope, id: &str, expected: u64) -> Result<()> {
        let mut document = self.read(scope, id)?;
        if document.version != expected {
            return Err(RuntimeError::new(
                ErrorKind::Conflict,
                "memory version conflict",
            ));
        }
        document.version += 1;
        document.deleted = true;
        document.content.clear();
        document.updated_at = Self::now();
        self.revision(&document, expected)?; // recall excludes pending immediately
        self.write_file(&document)?;
        let mut conn = self.conn.lock().map_err(|_| storage())?;
        let tx = conn.transaction().map_err(|_| storage())?;
        tx.execute(
            "UPDATE memory_documents SET status='deleted' WHERE id=?1 AND version=?2",
            params![id, document.version],
        )
        .map_err(|_| storage())?;
        tx.execute("DELETE FROM memory_chunks WHERE document_id=?1", [id])
            .map_err(|_| storage())?;
        tx.execute("DELETE FROM memory_chunk_cache WHERE document_id=?1", [id])
            .map_err(|_| storage())?;
        tx.commit().map_err(|_| storage())?;
        Ok(())
    }
    fn read(&self, scope: &MemoryScope, id: &str) -> Result<MemoryDocument> {
        let document = self.read_journal(scope, id)?;
        if !self.source_matches(&document)? {
            return Err(source_conflict());
        }
        Ok(document)
    }
    async fn recall(&self, request: RecallRequest) -> Result<Vec<RecallHit>> {
        let work = async {
            if request.top_k == 0 || request.max_chars == 0 {
                return Ok(vec![]);
            }
            let query = self
                .provider
                .embed(std::slice::from_ref(&request.query), &request.cancel)
                .await?;
            validate_vectors(&query, 1, self.provider.identity().dimension)?;
            let mut candidates = vec![];
            {
                let conn = self.conn.lock().map_err(|_| storage())?;
                let mut stmt = conn.prepare("SELECT d.id,d.version,c.chunk,c.text,c.vector FROM memory_documents d JOIN memory_chunks c ON d.id=c.document_id AND d.version=c.version WHERE d.scope=?1 AND d.status='ready' AND d.embedding=?2 LIMIT ?3").map_err(|_| storage())?;
                let rows = stmt
                    .query_map(
                        params![
                            scope_key(&request.scope),
                            serde_json::to_string(&self.provider.identity()).unwrap(),
                            self.max_chunks + 1
                        ],
                        |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, u64>(1)?,
                                r.get::<_, usize>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, String>(4)?,
                            ))
                        },
                    )
                    .map_err(|_| storage())?;
                for row in rows {
                    candidates.push(row.map_err(|_| storage())?);
                }
            }
            if candidates.len() > self.max_chunks {
                return Err(invalid(
                    "scope exceeds exact scan bound; use a larger index adapter",
                ));
            }
            let mut valid = HashMap::new();
            for (id, version, _, _, _) in &candidates {
                if !valid.contains_key(id) {
                    let current = self.read_journal(&request.scope, id)?;
                    valid.insert(
                        id.clone(),
                        current.version == *version && self.source_matches(&current)?,
                    );
                }
            }
            candidates.retain(|(id, _, _, _, _)| valid[id]);
            let tokenized: Vec<_> = candidates.iter().map(|c| terms(&c.3)).collect();
            let query_terms: HashSet<_> = terms(&request.query).into_iter().collect();
            let avg_len = (tokenized.iter().map(Vec::len).sum::<usize>() as f32
                / tokenized.len().max(1) as f32)
                .max(1.0);
            let mut df = HashMap::new();
            for words in &tokenized {
                for word in words.iter().collect::<HashSet<_>>() {
                    *df.entry(word.clone()).or_insert(0usize) += 1;
                }
            }
            let mut hits = vec![];
            for ((id, version, chunk, text, vector), words) in
                candidates.into_iter().zip(tokenized.iter())
            {
                if request.cancel.is_cancelled() {
                    return Err(cancelled());
                }
                let vector: Vec<f32> = serde_json::from_str(&vector).map_err(|_| storage())?;
                validate_vectors(std::slice::from_ref(&vector), 1, query[0].len())?;
                let dot = vector
                    .iter()
                    .zip(&query[0])
                    .map(|(a, b)| (*a as f64) * (*b as f64))
                    .sum::<f64>();
                let norm = |v: &[f32]| v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt();
                let cosine = (dot / (norm(&vector) * norm(&query[0]))) as f32;
                let mut bm25 = 0.0;
                for word in &query_terms {
                    let tf = words.iter().filter(|w| *w == word).count() as f32;
                    let n = *df.get(word).unwrap_or(&0) as f32;
                    let idf = (1.0 + (tokenized.len() as f32 - n + 0.5) / (n + 0.5)).ln();
                    bm25 +=
                        idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * words.len() as f32 / avg_len));
                }
                hits.push(RecallHit {
                    document_id: id,
                    version,
                    chunk,
                    text,
                    score: cosine + bm25 / (1.0 + bm25),
                    source: "cosine+bm25".into(),
                    scope: request.scope.clone(),
                });
            }
            hits.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then_with(|| a.document_id.cmp(&b.document_id))
                    .then(a.chunk.cmp(&b.chunk))
            });
            let mut remaining = request.max_chars;
            let hits = hits
                .into_iter()
                .take(request.top_k)
                .filter_map(|mut h| {
                    if remaining == 0 {
                        return None;
                    }
                    h.text = h.text.chars().take(remaining).collect();
                    remaining -= h.text.chars().count();
                    Some(h)
                })
                .collect();
            if request.cancel.is_cancelled() {
                return Err(cancelled());
            }
            Ok(hits)
        };
        tokio::select! { biased; _ = request.cancel.cancelled() => Err(cancelled()), _ = tokio::time::sleep_until(request.deadline) => Err(RuntimeError::new(ErrorKind::Deadline, "recall deadline exceeded")), result = work => result }
    }
    fn index_status(&self, scope: &MemoryScope) -> Result<IndexStatus> {
        let conn = self.conn.lock().map_err(|_| storage())?;
        let mut stmt = conn.prepare("SELECT status,embedding,data FROM memory_documents WHERE scope=?1 AND status!='deleted'").map_err(|_| storage())?;
        let rows = stmt
            .query_map([scope_key(scope)], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|_| storage())?;
        let identity = serde_json::to_string(&self.provider.identity()).unwrap();
        let mut status = IndexStatus {
            pending: 0,
            ready: 0,
            rebuild_required: 0,
        };
        for row in rows {
            let (state, embedding, data) = row.map_err(|_| storage())?;
            let document: MemoryDocument = serde_json::from_str(&data).map_err(|_| storage())?;
            if state == "pending" {
                status.pending += 1;
            } else if embedding.as_deref() != Some(&identity) || !self.source_matches(&document)? {
                status.rebuild_required += 1;
            } else {
                status.ready += 1;
            }
        }
        Ok(status)
    }
}
