use super::*;
use std::sync::Mutex;

struct CountingEmbedding {
    model: &'static str,
    inputs: Arc<Mutex<Vec<String>>>,
    edit_source: Option<PathBuf>,
}
#[async_trait]
impl EmbeddingProvider for CountingEmbedding {
    fn identity(&self) -> EmbeddingIdentity {
        Embedding {
            fail: false,
            model: self.model,
        }
        .identity()
    }
    async fn embed(&self, texts: &[String], cancel: &Cancellation) -> Result<Vec<Vec<f32>>> {
        self.inputs.lock().unwrap().extend_from_slice(texts);
        if let Some(path) = &self.edit_source {
            std::fs::write(path, "externally edited while embedding").unwrap();
        }
        Embedding {
            fail: false,
            model: self.model,
        }
        .embed(texts, cancel)
        .await
    }
}
fn source(root: &std::path::Path, doc: &MemoryDocument) -> PathBuf {
    root.join(format!("{}-{}.md", doc.id, doc.version))
}
fn markdown(doc: &MemoryDocument, body: &str) -> String {
    let mut value = serde_json::to_value(doc).unwrap();
    value.as_object_mut().unwrap().remove("content");
    format!("---\n{value}\n---\n{body}")
}

#[tokio::test]
async fn external_edit_is_excluded_and_explicit_import_survives_restart() {
    let temp = Temp::new();
    let mem = memory(&temp.0, false, "m1");
    let cancel = Cancellation::default();
    let doc = mem
        .write(scope(), "fact".into(), "rust original".into(), &cancel)
        .await
        .unwrap();
    let edited = markdown(&doc, "rust edited outside the service");
    std::fs::write(source(&temp.0, &doc), &edited).unwrap();
    assert_eq!(
        mem.read(&scope(), &doc.id).unwrap_err().kind,
        ErrorKind::Conflict
    );
    assert!(mem
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
    assert_eq!(mem.index_status(&scope()).unwrap().rebuild_required, 1);
    assert_eq!(
        mem.rebuild(&scope(), &doc.id, &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert_eq!(
        std::fs::read_to_string(source(&temp.0, &doc)).unwrap(),
        edited
    );
    let imported = mem
        .import_markdown(&scope(), &edited, &cancel)
        .await
        .unwrap();
    assert_eq!(imported.version, 2);
    assert_eq!(
        mem.reconcile_directory(&scope(), 100, &cancel)
            .await
            .unwrap()
            .indexed,
        1
    );
    assert_eq!(
        std::fs::read_to_string(source(&temp.0, &doc)).unwrap(),
        edited
    );
    assert_eq!(
        mem.import_markdown(&scope(), &edited, &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    drop(mem);
    let reopened = memory(&temp.0, false, "m1");
    assert_eq!(reopened.read(&scope(), &doc.id).unwrap().version, 2);
    assert_eq!(
        reopened.recall(recall_request(scope())).await.unwrap()[0].text,
        imported.content
    );
    std::fs::remove_file(source(&temp.0, &imported)).unwrap();
    assert!(reopened
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
    assert!(reopened.rebuild(&scope(), &doc.id, &cancel).await.is_err());
    assert!(!source(&temp.0, &imported).exists());
}

#[tokio::test]
async fn markdown_import_validates_scope_identity_versions_and_tombstones() {
    let temp = Temp::new();
    let mem = memory(&temp.0, false, "m1");
    let cancel = Cancellation::default();
    let mut doc = MemoryDocument {
        id: uuid::Uuid::new_v4().to_string(),
        scope: scope(),
        version: 1,
        category: "fact".into(),
        content: "rust imported".into(),
        deleted: false,
        updated_at: 100,
    };
    let text = markdown(&doc, &doc.content);
    // Import existing Markdown into an empty index without changing source metadata.
    std::fs::write(source(&temp.0, &doc), &text).unwrap();
    mem.import_markdown(&scope(), &text, &cancel).await.unwrap();
    assert_eq!(mem.index_status(&scope()).unwrap().ready, 1);
    mem.import_markdown(&scope(), &text, &cancel).await.unwrap();
    let mut foreign = scope();
    foreign.worktree = Some("foreign".into());
    assert_eq!(
        mem.import_markdown(&foreign, &text, &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::InvalidInput
    );
    doc.id = "../../escaped".into();
    assert_eq!(
        mem.import_markdown(&scope(), &markdown(&doc, "evil"), &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::InvalidInput
    );
    let doc = mem.list(&scope(), "", 10).unwrap().remove(0);
    mem.delete(&scope(), &doc.id, 1).unwrap();
    assert_eq!(
        mem.import_markdown(&scope(), &text, &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert!(mem
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
    cancel.cancel();
    assert_eq!(
        mem.import_markdown(&scope(), &text, &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Cancelled
    );
}

#[tokio::test]
async fn incremental_chunks_reuse_across_restart_but_never_across_models() {
    let temp = Temp::new();
    let inputs = Arc::new(Mutex::new(Vec::new()));
    let open = |model| {
        CodingMemory::open(
            &temp.0,
            Arc::new(CountingEmbedding {
                model,
                inputs: inputs.clone(),
                edit_source: None,
            }),
            100,
        )
        .unwrap()
    };
    let cancel = Cancellation::default();
    let mem = open("m1");
    let a = "a".repeat(1000);
    let b = "b".repeat(1000);
    let c = "c".repeat(1000);
    let doc = mem
        .write(scope(), "fact".into(), format!("{a}{b}{a}"), &cancel)
        .await
        .unwrap();
    assert_eq!(*inputs.lock().unwrap(), vec![a.clone(), b.clone()]);
    inputs.lock().unwrap().clear();
    drop(mem);
    let mem = open("m1");
    let doc = mem
        .edit(&scope(), &doc.id, 1, format!("{b}{a}{c}"), &cancel)
        .await
        .unwrap();
    assert_eq!(*inputs.lock().unwrap(), vec![c.clone()]);
    inputs.lock().unwrap().clear();
    mem.rebuild(&scope(), &doc.id, &cancel).await.unwrap();
    assert!(inputs.lock().unwrap().is_empty());
    drop(mem);
    let mem = open("m2");
    mem.rebuild(&scope(), &doc.id, &cancel).await.unwrap();
    assert_eq!(*inputs.lock().unwrap(), vec![b, a, c]);
    let conn = rusqlite::Connection::open(temp.0.join("index.sqlite")).unwrap();
    let count: usize = conn
        .query_row("SELECT count(*) FROM memory_chunk_cache", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 3);
    mem.delete(&scope(), &doc.id, 2).unwrap();
    let count: usize = conn
        .query_row("SELECT count(*) FROM memory_chunk_cache", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn failed_import_is_pending_and_restart_rebuilds_only_missing_chunks() {
    let temp = Temp::new();
    let cancel = Cancellation::default();
    let unchanged = "a".repeat(1000);
    let mem = memory(&temp.0, false, "m1");
    let doc = mem
        .write(scope(), "fact".into(), format!("{unchanged}old"), &cancel)
        .await
        .unwrap();
    let edited = markdown(&doc, &format!("{unchanged}new"));
    std::fs::write(source(&temp.0, &doc), &edited).unwrap();
    drop(mem);
    let failing = memory(&temp.0, true, "m1");
    assert_eq!(
        failing
            .import_markdown(&scope(), &edited, &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Provider
    );
    assert_eq!(failing.index_status(&scope()).unwrap().pending, 1);
    drop(failing);
    let inputs = Arc::new(Mutex::new(Vec::new()));
    let reopened = CodingMemory::open(
        &temp.0,
        Arc::new(CountingEmbedding {
            model: "m1",
            inputs: inputs.clone(),
            edit_source: None,
        }),
        100,
    )
    .unwrap();
    assert!(reopened
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
    inputs.lock().unwrap().clear();
    reopened.rebuild(&scope(), &doc.id, &cancel).await.unwrap();
    assert_eq!(*inputs.lock().unwrap(), vec!["new"]);
    assert_eq!(reopened.read(&scope(), &doc.id).unwrap().version, 2);
}

#[tokio::test]
async fn source_changed_during_embedding_never_becomes_ready() {
    let temp = Temp::new();
    let cancel = Cancellation::default();
    let mem = memory(&temp.0, false, "m1");
    let doc = mem
        .write(scope(), "fact".into(), "rust initial".into(), &cancel)
        .await
        .unwrap();
    drop(mem);
    let next_path = temp.0.join(format!("{}-2.md", doc.id));
    let mem = CodingMemory::open(
        &temp.0,
        Arc::new(CountingEmbedding {
            model: "m1",
            inputs: Arc::new(Mutex::new(Vec::new())),
            edit_source: Some(next_path.clone()),
        }),
        100,
    )
    .unwrap();
    assert_eq!(
        mem.edit(&scope(), &doc.id, 1, "rust new".into(), &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert_eq!(mem.index_status(&scope()).unwrap().pending, 1);
    assert!(mem.rebuild(&scope(), &doc.id, &cancel).await.is_err());
    assert_eq!(
        std::fs::read_to_string(next_path).unwrap(),
        "externally edited while embedding"
    );
}

#[tokio::test]
async fn legacy_sources_without_hashes_remain_readable_and_bad_hashes_are_stale() {
    let temp = Temp::new();
    let mem = memory(&temp.0, false, "m1");
    let cancel = Cancellation::default();
    let doc = mem
        .write(scope(), "fact".into(), "rust original".into(), &cancel)
        .await
        .unwrap();
    let path = source(&temp.0, &doc);
    let original = std::fs::read_to_string(&path).unwrap();
    assert!(original.contains("content_hash"));
    std::fs::write(&path, markdown(&doc, &doc.content)).unwrap();
    assert_eq!(mem.read(&scope(), &doc.id).unwrap().version, 1);
    mem.rebuild(&scope(), &doc.id, &cancel).await.unwrap();
    let (header, body) = original
        .strip_prefix("---\n")
        .unwrap()
        .split_once("\n---\n")
        .unwrap();
    let mut header: Value = serde_json::from_str(header).unwrap();
    header["content_hash"] = "bad".into();
    std::fs::write(path, format!("---\n{header}\n---\n{body}")).unwrap();
    assert!(mem.read(&scope(), &doc.id).is_err());
    assert!(mem
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn deleted_pending_source_is_not_recreated_on_rebuild() {
    let temp = Temp::new();
    let cancel = Cancellation::default();
    let failing = memory(&temp.0, true, "m1");
    assert!(failing
        .write(scope(), "fact".into(), "rust pending".into(), &cancel)
        .await
        .is_err());
    let doc = failing.list(&scope(), "", 10).unwrap().remove(0);
    std::fs::remove_file(source(&temp.0, &doc)).unwrap();
    drop(failing);
    let mem = memory(&temp.0, false, "m1");
    assert_eq!(
        mem.rebuild(&scope(), &doc.id, &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert!(!source(&temp.0, &doc).exists());
    assert!(mem
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn current_markdown_can_restore_a_lost_index_and_competing_imports_conflict() {
    let temp = Temp::new();
    let restored = Temp::new();
    let cancel = Cancellation::default();
    let mem = memory(&temp.0, false, "m1");
    let doc = mem
        .write(scope(), "fact".into(), "rust v1".into(), &cancel)
        .await
        .unwrap();
    let doc = mem
        .edit(&scope(), &doc.id, 1, "rust v2".into(), &cancel)
        .await
        .unwrap();
    let content = std::fs::read_to_string(source(&temp.0, &doc)).unwrap();
    std::fs::write(source(&restored.0, &doc), &content).unwrap();
    let restored_mem = memory(&restored.0, false, "m1");
    assert_eq!(
        restored_mem
            .import_markdown(&scope(), &content, &cancel)
            .await
            .unwrap()
            .version,
        2
    );
    assert_eq!(
        restored_mem.recall(recall_request(scope())).await.unwrap()[0].text,
        "rust v2"
    );
    let other = memory(&restored.0, false, "m1");
    let edit_a = markdown(&doc, "rust edit a");
    let edit_b = markdown(&doc, "rust edit b");
    let scope = scope();
    let (a, b) = tokio::join!(
        restored_mem.import_markdown(&scope, &edit_a, &cancel),
        other.import_markdown(&scope, &edit_b, &cancel)
    );
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert_eq!(
        a.err().or_else(|| b.err()).unwrap().kind,
        ErrorKind::Conflict
    );
    assert_eq!(restored_mem.read(&scope, &doc.id).unwrap().version, 3);
}

#[tokio::test]
async fn failed_index_transaction_preserves_pending_revision_and_previous_cache() {
    let temp = Temp::new();
    let cancel = Cancellation::default();
    let inputs = Arc::new(Mutex::new(Vec::new()));
    let mem = CodingMemory::open(
        &temp.0,
        Arc::new(CountingEmbedding {
            model: "m1",
            inputs: inputs.clone(),
            edit_source: None,
        }),
        100,
    )
    .unwrap();
    let unchanged = "a".repeat(1000);
    let doc = mem
        .write(scope(), "fact".into(), format!("{unchanged}old"), &cancel)
        .await
        .unwrap();
    let conn = rusqlite::Connection::open(temp.0.join("index.sqlite")).unwrap();
    conn.execute_batch("CREATE TRIGGER fail_chunk BEFORE INSERT ON memory_chunks BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert_eq!(
        mem.edit(&scope(), &doc.id, 1, format!("{unchanged}new"), &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Storage
    );
    assert_eq!(mem.index_status(&scope()).unwrap().pending, 1);
    assert!(mem
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
    let old_cache: usize = conn
        .query_row(
            "SELECT count(*) FROM memory_chunk_cache WHERE text='old'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(old_cache, 1);
    conn.execute_batch("DROP TRIGGER fail_chunk;").unwrap();
    inputs.lock().unwrap().clear();
    mem.rebuild(&scope(), &doc.id, &cancel).await.unwrap();
    assert_eq!(*inputs.lock().unwrap(), vec!["new"]);
    assert_eq!(mem.index_status(&scope()).unwrap().ready, 1);
}

#[tokio::test]
async fn unpublished_pending_revision_can_finish_after_file_failure() {
    let temp = Temp::new();
    let cancel = Cancellation::default();
    let mem = memory(&temp.0, false, "m1");
    let doc = MemoryDocument {
        id: uuid::Uuid::new_v4().to_string(),
        scope: scope(),
        version: 1,
        category: "fact".into(),
        content: "rust recovered".into(),
        deleted: false,
        updated_at: 100,
    };
    let path = source(&temp.0, &doc);
    std::fs::create_dir(&path).unwrap();
    assert_eq!(
        mem.import_markdown(&scope(), &markdown(&doc, &doc.content), &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert_eq!(mem.index_status(&scope()).unwrap().pending, 1);
    std::fs::remove_dir(&path).unwrap();
    drop(mem);
    let mem = memory(&temp.0, false, "m1");
    mem.rebuild(&scope(), &doc.id, &cancel).await.unwrap();
    assert_eq!(
        mem.read(&scope(), &doc.id).unwrap().content,
        "rust recovered"
    );
}

#[tokio::test]
async fn directory_recovery_without_sqlite_preserves_latest_tombstone_and_missing_source() {
    let temp = Temp::new();
    let backup = Temp::new();
    let cancel = Cancellation::default();
    let mem = memory(&temp.0, false, "m1");
    let a = mem
        .write(scope(), "fact".into(), "first".into(), &cancel)
        .await
        .unwrap();
    let a = mem
        .edit(&scope(), &a.id, 1, "latest".into(), &cancel)
        .await
        .unwrap();
    let b = mem
        .write(scope(), "fact".into(), "delete me".into(), &cancel)
        .await
        .unwrap();
    mem.delete(&scope(), &b.id, 1).unwrap();
    let c = mem
        .write(scope(), "fact".into(), "old".into(), &cancel)
        .await
        .unwrap();
    let c = mem
        .edit(&scope(), &c.id, 1, "missing latest".into(), &cancel)
        .await
        .unwrap();
    std::fs::remove_file(source(&temp.0, &c)).unwrap();
    // Reconstruct from sources/receipts only. No index, WAL or caches copied.
    for entry in std::fs::read_dir(&temp.0).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".md") || name.ends_with(".revision.json") {
            std::fs::copy(entry.path(), backup.0.join(name.as_ref())).unwrap();
        }
    }
    let recovered = memory(&backup.0, false, "m2");
    let report = recovered
        .reconcile_directory(&scope(), 100, &cancel)
        .await
        .unwrap();
    assert_eq!(report.indexed, 1);
    assert_eq!(report.deleted, 1);
    assert_eq!(report.pending, 1);
    assert_eq!(recovered.read(&scope(), &a.id).unwrap().content, "latest");
    assert_eq!(
        recovered.read(&scope(), &b.id).unwrap_err().kind,
        ErrorKind::NotFound
    );
    assert!(recovered.read(&scope(), &c.id).is_err());
    let hits = recovered.recall(recall_request(scope())).await.unwrap();
    assert!(hits.iter().all(|h| h.document_id == a.id));
    let again = recovered
        .reconcile_directory(&scope(), 100, &cancel)
        .await
        .unwrap();
    assert_eq!(again.deleted, 1);
    assert!(recovered
        .reconcile_directory(&scope(), 1, &cancel)
        .await
        .is_err());
    cancel.cancel();
    assert_eq!(
        recovered
            .reconcile_directory(&scope(), 100, &cancel)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Cancelled
    );
}

#[tokio::test]
async fn directory_reconciliation_rejects_external_edits_and_does_not_overwrite() {
    let temp = Temp::new();
    let mem = memory(&temp.0, false, "m1");
    let cancel = Cancellation::default();
    let doc = mem
        .write(scope(), "fact".into(), "original".into(), &cancel)
        .await
        .unwrap();
    let edited = markdown(&doc, "external");
    std::fs::write(source(&temp.0, &doc), &edited).unwrap();
    assert!(mem
        .reconcile_directory(&scope(), 100, &cancel)
        .await
        .is_err());
    assert_eq!(
        std::fs::read_to_string(source(&temp.0, &doc)).unwrap(),
        edited
    );
}

#[tokio::test]
async fn bounded_memory_scale_benchmark() {
    let temp = Temp::new();
    let cancel = Cancellation::default();
    let mem = CodingMemory::open(
        &temp.0,
        Arc::new(Embedding {
            fail: false,
            model: "fixture",
        }),
        256,
    )
    .unwrap();
    let started = std::time::Instant::now();
    for i in 0..128 {
        mem.write(
            scope(),
            "fact".into(),
            format!("rust project lesson {i}: preserve isolation"),
            &cancel,
        )
        .await
        .unwrap();
    }
    let index_ms = started.elapsed().as_millis();
    let mut times = vec![];
    for _ in 0..20 {
        let started = std::time::Instant::now();
        let hits = mem.recall(recall_request(scope())).await.unwrap();
        assert!(!hits.is_empty());
        times.push(started.elapsed().as_micros());
    }
    times.sort();
    eprintln!("memory fixture benchmark: documents=128 chunks=128 dimension={} top_k={} index_ms={index_ms} recall_p50_us={} recall_p95_us={}",mem_provider_dimension(),recall_request(scope()).top_k,times[10],times[18]);
}
fn mem_provider_dimension() -> usize {
    Embedding {
        fail: false,
        model: "fixture",
    }
    .identity()
    .dimension
}

#[tokio::test]
async fn python_memory_import_is_scoped_indexed_and_persistent() {
    let temp = Temp::new();
    let mem = memory(&temp.0, false, "m1");
    let cancel = Cancellation::default();
    let text = "---\nname: API: preference\ndescription: Rust conventions\ntype: project\n---\n\nUse Result for rust APIs.";
    let imported = mem.import_markdown(&scope(), text, &cancel).await.unwrap();
    assert_eq!(imported.scope, scope());
    assert_eq!(imported.category, "project");
    assert!(imported.content.contains("name: API: preference"));
    assert_eq!(mem.index_status(&scope()).unwrap().ready, 1);
    drop(mem);
    let reopened = memory(&temp.0, false, "m1");
    assert_eq!(
        reopened.read(&scope(), &imported.id).unwrap().content,
        imported.content
    );
    let mut other = scope();
    other.project = "another-project".into();
    assert!(reopened.read(&other, &imported.id).is_err());
}
