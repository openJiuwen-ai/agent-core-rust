//! Bounded directory reconciliation. Immutable revision receipts prevent falling
//! back to an older source when the newest Markdown is missing or deleted.
use super::*;
use std::collections::BTreeMap;
use std::io::{Read, Write};
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ReconcileReport {
    pub indexed: usize,
    pub deleted: usize,
    pub pending: usize,
}
impl CodingMemory {
    pub(super) fn publish_revision(&self, document: &MemoryDocument) -> Result<()> {
        let mut value = serde_json::to_value(document).map_err(|_| storage())?;
        value.as_object_mut().unwrap().remove("content");
        value["content_hash"] = content_hash(&document.content).into();
        let path = self.root.join(format!(
            "{}-{}.revision.json",
            document.id, document.version
        ));
        let bytes = serde_json::to_vec(&value).map_err(|_| storage())?;
        if path.exists() {
            return if std::fs::read(&path).map_err(|_| storage())? == bytes {
                Ok(())
            } else {
                Err(source_conflict())
            };
        }
        let temporary = self.root.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| {
            {
                let mut f = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&temporary)
                    .map_err(|_| storage())?;
                f.write_all(&bytes)
                    .and_then(|_| f.sync_all())
                    .map_err(|_| storage())?;
            }
            match std::fs::hard_link(&temporary, &path) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if std::fs::read(&path).map_err(|_| storage())? != bytes {
                        return Err(source_conflict());
                    }
                }
                Err(_) => return Err(storage()),
            }
            crate::services::workspace::sync_directory(&self.root).map_err(|_| storage())
        })();
        let _ = std::fs::remove_file(temporary);
        result
    }
    /// Rebuild even an empty SQLite index from current source revisions and
    /// deletion receipts. External edits require explicit import_markdown.
    /// Missing current sources are retained as pending, never replaced by old
    /// revisions. Bounds include old revisions and other scopes in this directory.
    pub async fn reconcile_directory(
        &self,
        scope: &MemoryScope,
        max_entries: usize,
        cancel: &Cancellation,
    ) -> Result<ReconcileReport> {
        if max_entries == 0 {
            return Err(invalid("directory entry limit must be positive"));
        }
        let mut latest: BTreeMap<String, (u64, serde_json::Value, bool)> = BTreeMap::new();
        let limit = self.max_chunks.saturating_mul(4000).saturating_add(65536) as u64;
        for (i, entry) in std::fs::read_dir(&self.root)
            .map_err(|_| storage())?
            .enumerate()
        {
            if cancel.is_cancelled() {
                return Err(cancelled());
            }
            if i >= max_entries {
                return Err(invalid("memory directory exceeds entry bound"));
            }
            let entry = entry.map_err(|_| storage())?;
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".md") && !name.ends_with(".revision.json") {
                continue;
            }
            let metadata = entry.path().symlink_metadata().map_err(|_| storage())?;
            if !metadata.is_file() || metadata.len() > limit {
                return Err(invalid("invalid source file type/size"));
            }
            let mut text = String::new();
            std::fs::File::open(entry.path())
                .map_err(|_| storage())?
                .take(limit + 1)
                .read_to_string(&mut text)
                .map_err(|_| storage())?;
            if text.len() as u64 > limit {
                return Err(invalid("source size exceeded"));
            }
            let value: serde_json::Value = if name.ends_with(".md") {
                let (header, _) = text
                    .strip_prefix("---\n")
                    .and_then(|s| s.split_once("\n---\n"))
                    .ok_or_else(|| invalid("invalid source header"))?;
                serde_json::from_str(header).map_err(|_| invalid("invalid source header"))?
            } else {
                serde_json::from_str(&text).map_err(|_| invalid("invalid revision receipt"))?
            };
            let mut decoded = value.clone();
            decoded["content"] = "".into();
            let doc: MemoryDocument =
                serde_json::from_value(decoded).map_err(|_| invalid("invalid source identity"))?;
            self.source_path(&doc)?;
            let suffix = if name.ends_with(".md") {
                "md"
            } else {
                "revision.json"
            };
            if doc.version == 0
                || doc.version > i64::MAX as u64
                || name != format!("{}-{}.{}", doc.id, doc.version, suffix)
            {
                return Err(invalid("source filename/identity mismatch"));
            }
            if &doc.scope != scope {
                continue;
            }
            match latest.get_mut(&doc.id) {
                Some((v, old, conflict)) if *v == doc.version => {
                    *conflict |= old != &value;
                }
                Some((v, _, _)) if *v > doc.version => (),
                _ => {
                    latest.insert(doc.id, (doc.version, value, false));
                }
            }
        }
        let mut report = ReconcileReport::default();
        for (_, (version, metadata, conflicting)) in latest {
            // A superseded, externally edited source may legitimately remain
            // after explicit import. Only the selected current revision matters.
            if conflicting {
                return Err(source_conflict());
            }
            if cancel.is_cancelled() {
                return Err(cancelled());
            }
            let mut value = metadata.clone();
            value["content"] = "".into();
            let mut doc: MemoryDocument = serde_json::from_value(value).map_err(|_| storage())?;
            let source = self.source_path(&doc)?;
            let valid = if source.exists() {
                let text = std::fs::read_to_string(&source).map_err(|_| storage())?;
                let parsed = self.parse_markdown(&text)?;
                let mut current = serde_json::to_value(&parsed).map_err(|_| storage())?;
                current.as_object_mut().unwrap().remove("content");
                current["content_hash"] = content_hash(&parsed.content).into();
                if current != metadata {
                    return Err(source_conflict());
                }
                doc = parsed;
                true
            } else {
                false
            };
            // Preserve the receipt even for pre-receipt source directories.
            if valid {
                self.publish_revision(&doc)?;
            }
            {
                let mut conn = self.conn.lock().map_err(|_| storage())?;
                let tx = conn
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                    .map_err(|_| storage())?;
                let existing: Option<(String, u64, String)> = tx
                    .query_row(
                        "SELECT scope,version,data FROM memory_documents WHERE id=?1",
                        [&doc.id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()
                    .map_err(|_| storage())?;
                if let Some((owner, v, data)) = &existing {
                    if owner != &scope_key(scope) {
                        return Err(source_conflict());
                    }
                    if *v > version {
                        report.pending += 1;
                        continue;
                    }
                    if *v == version && valid && data != &serde_json::to_string(&doc).unwrap() {
                        return Err(source_conflict());
                    }
                }
                // Missing source: keep known content in journal but disable recall.
                let data = if !valid {
                    existing
                        .as_ref()
                        .filter(|(_, v, _)| *v == version)
                        .map(|(_, _, d)| d.clone())
                        .unwrap_or(serde_json::to_string(&doc).unwrap())
                } else {
                    serde_json::to_string(&doc).unwrap()
                };
                tx.execute("INSERT INTO memory_documents VALUES (?1,?2,?3,?4,?5,NULL) ON CONFLICT(id) DO UPDATE SET version=excluded.version,data=excluded.data,status=excluded.status,embedding=NULL",params![doc.id,scope_key(scope),version,data,if doc.deleted{"deleted"}else{"pending"}]).map_err(|_|storage())?;
                tx.execute("DELETE FROM memory_chunks WHERE document_id=?1", [&doc.id])
                    .map_err(|_| storage())?;
                tx.commit().map_err(|_| storage())?;
            }
            if doc.deleted {
                report.deleted += 1;
            } else if valid {
                self.index(&doc, cancel).await?;
                report.indexed += 1;
            } else {
                report.pending += 1;
            }
        }
        Ok(report)
    }
}
