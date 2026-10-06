//! Z06 收口 — the default `store` stack, assembled and exercised end to end.
//!
//! Everything else in the Z batch (`sqlite.rs`, `in_memory.rs`, `simple.rs`,
//! `openai_compatible.rs`, `http.rs`) is tested where it lives, per file, with
//! its own doubles. This file is the one place the **production pieces are put
//! together** — the assembly a host would make — to prove the batch's claim
//! (方案 §7 Z06): "不注入时也能跑".
//!
//! Two assemblies:
//!
//! 1. [`the_default_stack_round_trips_a_memory`] — a file-backed KV store
//!    (`store/kv/sqlite.rs`), the in-memory vector store (Z02) and
//!    [`SimpleMemoryIndex`] (Z03) over them, driven with a double embedding
//!    (the real one is Z04's, and needs a network): `add_memories` → `search`,
//!    plus the three read paths. The stack is then rebuilt from the same file
//!    to pin down which half persists.
//! 2. [`the_real_backends_assemble_with_their_faces`] — the three Z-batch
//!    backends that have a face trait (Z01's `SqliteDbStore`, Z04's
//!    `OpenAiCompatibleEmbedding`, Z05's `HttpReranker`), each bound as its
//!    face's trait object, each answering at least once without a network.
//!
//! Offline throughout: the two HTTP backends are pointed at a port this test
//! binds and immediately drops, so the connection is refused on any machine
//! rather than reaching out.

use std::sync::Arc;

use openjiuwen_core::store::{
    db::{BaseDbStore, DbStatement, DbValue, SqliteDbStore},
    embedding::{Embedding, EmbeddingConfig, OpenAiCompatibleEmbedding},
    index::{
        BaseMemoryIndex, MemoryDoc, MemoryIndexListRequest, MemoryIndexSearchRequest,
        SimpleMemoryIndex,
    },
    kv::SqliteKVStore,
    reranker::{HttpReranker, RerankInstruction, RerankRequest, Reranker, RerankerConfig},
    testing::DeterministicEmbedding,
    vector::InMemoryVectorStore,
};
use uuid::Uuid;

/// A path in the system temp directory, unique per call. `tempfile` is not a
/// dev-dependency, so the file is created (and cleaned up) by hand.
fn temp_db_path(tag: &str) -> String {
    let name = format!("jiuwen-store-smoke-{tag}-{}.sqlite", Uuid::new_v4());
    std::env::temp_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// The id list is a flat concatenation of fixed-width slots
/// (`simple_memory_index.py:_BYTE_NUM_PER_ID` = 24), so an id shorter than that
/// is not addressable through it — upstream's `len(raw) // 24` has the same
/// constraint. All ids in this file are padded to the width.
fn mem_id(tag: &str) -> String {
    format!("{tag:0<24}")
}

fn doc(tag: &str, text: &str, type_: &str) -> MemoryDoc {
    MemoryDoc {
        id: mem_id(tag),
        text: text.to_string(),
        type_: type_.to_string(),
        ..MemoryDoc::default()
    }
}

/// A host port nothing is listening on: bind, read the number, drop the
/// listener. A later connect is refused immediately.
fn a_refused_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a port");
    listener.local_addr().expect("local addr").port()
}

const USER: &str = "user-1";
const SCOPE: &str = "scope-1";
const DIMENSION: i64 = 16;

#[tokio::test]
async fn the_default_stack_round_trips_a_memory() {
    let path = temp_db_path("round-trip");
    let fragment_text = "the port keeps a face and its backends in one directory";

    // ---- the assembled default stack ----
    {
        let index = SimpleMemoryIndex::new(
            Arc::new(SqliteKVStore::new(&path).expect("open the kv file")),
            Arc::new(InMemoryVectorStore::new()),
        );
        index.set_embedding_model(Arc::new(DeterministicEmbedding::new(DIMENSION)));
        index
            .add_memories(
                USER,
                SCOPE,
                &[
                    doc("fragment-1", fragment_text, "fragment"),
                    doc("summary-1", "a summary of the scope", "summary"),
                ],
            )
            .await
            .expect("add two memories of two types");

        // add → search: the query is one stored document's text verbatim, so
        // its own vector scores a perfect similarity and it must rank first.
        // Both types are searched because `mem_types` is `None`.
        let hits = index
            .search(MemoryIndexSearchRequest {
                user_id: USER,
                scope_id: SCOPE,
                query: fragment_text,
                mem_types: None,
                top_k: 10,
            })
            .await
            .expect("search");
        assert_eq!(hits.len(), 2, "one hit per mem_type: {hits:?}");
        assert_eq!(hits[0].0.id, mem_id("fragment-1"));
        assert!(
            (hits[0].1 - 1.0).abs() < 1e-9,
            "a document against itself scores 1.0, got {}",
            hits[0].1
        );
        assert!(hits[0].1 > hits[1].1, "best first: {hits:?}");
        assert_eq!(hits[0].0.text, fragment_text);

        // The three read paths over the same write.
        let fetched = index
            .get_by_id(USER, SCOPE, &mem_id("fragment-1"))
            .await
            .expect("get_by_id")
            .expect("the document is present");
        assert_eq!(fetched.text, fragment_text);
        assert_eq!(fetched.type_, "fragment");

        let listed = index
            .list_memories(MemoryIndexListRequest {
                user_id: USER,
                scope_id: SCOPE,
                offset: 0,
                limit: 100,
                mem_types: None,
            })
            .await
            .expect("list_memories");
        let mut ids: Vec<&str> = listed.iter().map(|doc| doc.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, [mem_id("fragment-1"), mem_id("summary-1")]);

        assert_eq!(
            index.list_user_scopes().await.expect("list_user_scopes"),
            vec![(USER.to_string(), SCOPE.to_string())]
        );
    }

    // ---- rebuilt from the same file ----
    // The KV half is on disk, so the payloads come back; the vector half is
    // in-memory, so nothing can be scored. This is what a restart of the
    // default stack looks like today, and the reason `search` needs a vector
    // backend that persists once one exists.
    {
        let index = SimpleMemoryIndex::new(
            Arc::new(SqliteKVStore::new(&path).expect("reopen the kv file")),
            Arc::new(InMemoryVectorStore::new()),
        );
        index.set_embedding_model(Arc::new(DeterministicEmbedding::new(DIMENSION)));

        let fetched = index
            .get_by_id(USER, SCOPE, &mem_id("fragment-1"))
            .await
            .expect("get_by_id")
            .expect("the kv half survived the rebuild");
        assert_eq!(fetched.text, fragment_text);

        let hits = index
            .search(MemoryIndexSearchRequest {
                user_id: USER,
                scope_id: SCOPE,
                query: fragment_text,
                mem_types: None,
                top_k: 10,
            })
            .await
            .expect("search");
        assert!(hits.is_empty(), "the in-memory vector half did not survive");

        assert_eq!(
            index.list_user_scopes().await.expect("list_user_scopes"),
            vec![(USER.to_string(), SCOPE.to_string())]
        );
    }

    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn the_real_backends_assemble_with_their_faces() {
    // ---- face 2 (DB): Z01's SqliteDbStore, file-backed ----
    let db_path = temp_db_path("db");
    let db: Arc<dyn BaseDbStore> = Arc::new(SqliteDbStore::open(&db_path).expect("open the db"));
    db.execute(
        "CREATE TABLE IF NOT EXISTS notes (id TEXT PRIMARY KEY, body TEXT NOT NULL)",
        &[],
    )
    .await
    .expect("create the table");
    let inserted = db
        .execute(
            "INSERT INTO notes (id, body) VALUES (?, ?)",
            &[
                DbValue::Text("n1".to_string()),
                DbValue::Text("hello".to_string()),
            ],
        )
        .await
        .expect("insert");
    assert_eq!(inserted, 1);

    let rows = db
        .query(
            "SELECT id, body FROM notes WHERE id = ?",
            &[DbValue::Text("n1".to_string())],
        )
        .await
        .expect("select");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get_text("body"), Some("hello"));

    // One transaction, as the face declares it.
    let statements = [
        DbStatement::new(
            "UPDATE notes SET body = ? WHERE id = ?",
            vec![
                DbValue::Text("updated".to_string()),
                DbValue::Text("n1".to_string()),
            ],
        ),
        DbStatement::new(
            "INSERT INTO notes (id, body) VALUES (?, ?)",
            vec![
                DbValue::Text("n2".to_string()),
                DbValue::Text("second".to_string()),
            ],
        ),
    ];
    db.transaction(&statements).await.expect("transaction");
    let rows = db
        .query("SELECT id FROM notes ORDER BY id", &[])
        .await
        .expect("select all");
    let ids: Vec<&str> = rows.iter().filter_map(|row| row.get_text("id")).collect();
    assert_eq!(ids, ["n1", "n2"]);
    drop(db);
    let _ = std::fs::remove_file(&db_path);

    // ---- face 4 (Embedding) and face 5 (Reranker): Z04 / Z05 ----
    // Both are bound as their face's trait object and both are asked once,
    // against a port nothing listens on — so each reports its own band's
    // terminal error without a network round trip.
    let port = a_refused_port();
    let base = format!("http://127.0.0.1:{port}");

    let embedding: Arc<dyn Embedding> = Arc::new(
        OpenAiCompatibleEmbedding::new(&EmbeddingConfig {
            model_name: "text-embedding-3-small".to_string(),
            base_url: format!("{base}/v1"),
            api_key: Some("sk-test".to_string()),
        })
        .with_max_retries(1),
    );
    // No call yet: `dimension()` is answered from the cache, and nothing has
    // been learned.
    assert_eq!(embedding.dimension(), 0);
    let error = embedding
        .embed_query("hello")
        .await
        .expect_err("nothing listens there");
    assert_eq!(
        error.code(),
        155004,
        "RETRIEVAL_EMBEDDING_REQUEST_CALL_FAILED: {error}"
    );

    let reranker: Arc<dyn Reranker> = Arc::new(
        HttpReranker::new(&RerankerConfig {
            api_base: base.clone(),
            model_name: "bge-reranker-v2".to_string(),
            ..RerankerConfig::default()
        })
        .with_max_retries(1)
        .with_retry_wait(0.0),
    );
    let documents = vec!["alpha".to_string(), "beta".to_string()];
    let error = reranker
        .rerank(RerankRequest {
            query: "which one?",
            documents: &documents,
            instruction: RerankInstruction::Builtin,
            language: None,
        })
        .await
        .expect_err("nothing listens there");
    assert_eq!(
        error.code(),
        155600,
        "RETRIEVAL_RERANK_REQUEST_CALL_FAILED: {error}"
    );
}
