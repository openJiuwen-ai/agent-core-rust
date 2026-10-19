use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use super::docs::{SkillManual, ToolManual};

/// Persisted generated proxy artifacts shared by sessions in one workspace.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PersistedProxyCatalog {
    pub schema_version: u32,
    pub generation_recipe_version: String,
    pub tool_manuals: Vec<ToolManual>,
    pub skill_manuals: Vec<SkillManual>,
}

/// Path of the shared generated proxy artifact catalog.
pub fn proxy_catalog_path(workspace_dir: &Path) -> PathBuf {
    workspace_dir
        .join(".taichu")
        .join("toollery")
        .join("proxy-catalog.json")
}

/// Read the shared generated proxy artifact catalog.
pub fn read_proxy_catalog(path: &Path) -> anyhow::Result<Option<PersistedProxyCatalog>> {
    match std::fs::read_to_string(path) {
        Ok(contents) => Ok(Some(serde_json::from_str(&contents)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[rustfmt::skip]
pub(crate) fn lock_persistence(root: &Path) -> anyhow::Result<File> {
    let directory = root.join(".taichu").join("toollery");
    std::fs::create_dir_all(&directory)?;
    let lock = OpenOptions::new().create(true).read(true).write(true).open(directory.join(".publish.lock"))?;
    lock.lock()?;
    Ok(lock)
}

/// Try to acquire the cross-process persistence lock without waiting.
/// Foreground metadata publication uses this fail-open variant so a remote
/// embedding refresh cannot delay an Agent request.
#[rustfmt::skip]
pub(crate) fn try_lock_persistence(root: &Path) -> anyhow::Result<Option<File>> {
    let directory = root.join(".taichu").join("toollery");
    std::fs::create_dir_all(&directory)?;
    let lock = OpenOptions::new().create(true).read(true).write(true).open(directory.join(".publish.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

#[rustfmt::skip]
fn atomic_write(path: &Path, contents: &[u8], control: Option<&crate::host_services::CatalogPublicationContext>) -> anyhow::Result<()> {
    let parent = path.parent().ok_or_else(|| anyhow::anyhow!("missing persistence parent"))?;
    std::fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(contents)?;
    if let Some(control) = control { control.check().map_err(anyhow::Error::msg)?; }
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Atomically persist generated proxy artifacts.
pub fn write_proxy_catalog(path: &Path, catalog: &PersistedProxyCatalog) -> anyhow::Result<()> {
    let contents = serde_json::to_string(catalog)?;
    atomic_write(path, contents.as_bytes(), None)
}

/// Commit a generated catalog only if its owning publication is still valid.
pub(crate) fn write_proxy_catalog_controlled(path: &Path, catalog: &PersistedProxyCatalog, control: &crate::host_services::CatalogPublicationContext) -> anyhow::Result<()> {
    let contents = serde_json::to_string(catalog)?;
    atomic_write(path, contents.as_bytes(), Some(control))
}

/// On-disk metadata persisted at `<workspace>/.taichu/toollery/manifest.json`.
/// Used for drift detection to decide whether a persisted index is still valid.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToolleryIndexManifest {
    /// Manifest schema version. Phase 1 fixed at 1; future bumps must provide migration.
    pub schema_version: u32,
    /// Backend id used when this manifest was written. A change triggers a full rebuild.
    pub backend_id: String,
    /// UTC timestamp of the last successful rebuild.
    pub built_at: chrono::DateTime<chrono::Utc>,
    /// `entity_name -> manual_version` for quick debug inspection.
    pub manual_versions: BTreeMap<String, String>,
    /// `entity_name -> content_hash`; the core input for drift detection.
    ///
    /// Values are hashes of the full serialised manual payload (via
    /// `compute_manual_hash`), not the upstream SKILL.md source hash.
    /// This ensures that any change to triggers, proxy queries, or other
    /// manual fields triggers an index rebuild, even when the original
    /// source file has not changed.
    pub source_hashes: BTreeMap<String, String>,
}

impl Default for ToolleryIndexManifest {
    fn default() -> Self {
        Self {
            schema_version: 1,
            backend_id: String::new(),
            built_at: chrono::Utc::now(),
            manual_versions: BTreeMap::new(),
            source_hashes: BTreeMap::new(),
        }
    }
}

/// Result of `decide_rebuild`: indicates whether and why a rebuild is needed.
#[derive(Debug)]
pub enum RebuildReason {
    /// First launch; no manifest on disk.
    Fresh,
    /// Backend id has changed. Contains the old id.
    BackendChanged(String),
    /// Some entities' `source_hash` has drifted.
    HashDrift {
        /// Names of the drifted entities.
        drifted: Vec<String>,
    },
    /// No rebuild necessary.
    None,
}

/// Compute the on-disk manifest path. Pure path concatenation; implemented in Phase 0.
pub fn manifest_path(workspace_dir: &Path) -> PathBuf {
    workspace_dir
        .join(".taichu")
        .join("toollery")
        .join("manifest.json")
}

/// Read a manifest from disk. Returns `Ok(None)` if the file does not exist;
/// returns `Err` on parse failure.
pub fn read_manifest(path: &Path) -> anyhow::Result<Option<ToolleryIndexManifest>> {
    match std::fs::read_to_string(path) {
        Ok(contents) => {
            let manifest: ToolleryIndexManifest = serde_json::from_str(&contents)?;
            Ok(Some(manifest))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Atomically write a manifest; parent directories are created if absent.
///
/// Writes to a temporary sibling file first, then renames to ensure
/// readers never observe a partially-written manifest.
pub fn write_manifest(path: &Path, m: &ToolleryIndexManifest) -> anyhow::Result<()> {
    let contents = serde_json::to_string_pretty(m)?;
    atomic_write(path, contents.as_bytes(), None)
}

/// Decide whether a rebuild is needed based on backend id and current hash set.
pub fn decide_rebuild(
    current_backend_id: &str,
    current_hashes: &BTreeMap<String, String>,
    manifest: Option<&ToolleryIndexManifest>,
) -> RebuildReason {
    let manifest = match manifest {
        Some(m) => m,
        None => return RebuildReason::Fresh,
    };

    if manifest.backend_id != current_backend_id {
        return RebuildReason::BackendChanged(manifest.backend_id.clone());
    }

    let mut drifted = Vec::new();
    for (name, hash) in current_hashes {
        match manifest.source_hashes.get(name) {
            Some(old_hash) if old_hash == hash => {}
            _ => drifted.push(name.clone()),
        }
    }
    for name in manifest.source_hashes.keys() {
        if !current_hashes.contains_key(name) {
            drifted.push(name.clone());
        }
    }

    if drifted.is_empty() {
        RebuildReason::None
    } else {
        drifted.sort();
        drifted.dedup();
        RebuildReason::HashDrift { drifted }
    }
}

/// On-disk representation of a persisted vector index. Stored alongside the
/// manifest at `<workspace>/.taichu/toollery/index.json`. Loading this file
/// allows the startup path to skip the embedding API call when the manifest
/// shows no drift.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PersistedIndex {
    /// Schema version; must match the reader's expected version.
    pub schema_version: u32,
    /// Backend id that produced these vectors; must match the current backend.
    pub backend_id: String,
    /// `(doc, vector)` entries that reconstitute the `FlatVectorIndex`.
    pub entries: Vec<PersistedIndexEntry>,
}

/// A single `(ProxyQueryDoc, embedding_vector)` pair.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PersistedIndexEntry {
    /// The proxy query document metadata.
    pub doc: super::docs::ProxyQueryDoc,
    /// The embedding vector produced by the backend.
    pub vector: Vec<f32>,
}

/// Compute the on-disk index path.
pub fn index_path(workspace_dir: &Path) -> PathBuf {
    workspace_dir
        .join(".taichu")
        .join("toollery")
        .join("index.json")
}

/// Read a persisted index from disk. Returns `Ok(None)` if the file does not
/// exist; returns `Err` on parse failure.
pub fn read_index(path: &Path) -> anyhow::Result<Option<PersistedIndex>> {
    match std::fs::read_to_string(path) {
        Ok(contents) => {
            let idx: PersistedIndex = serde_json::from_str(&contents)?;
            Ok(Some(idx))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Atomically write a persisted index to disk; creates parent directories
/// if absent. Uses a temporary sibling file + rename to avoid partial writes.
pub fn write_index(path: &Path, idx: &PersistedIndex) -> anyhow::Result<()> {
    let contents = serde_json::to_string(idx)?;
    atomic_write(path, contents.as_bytes(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_catalog_round_trips_from_shared_workspace_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = proxy_catalog_path(dir.path());
        let catalog = PersistedProxyCatalog {
            schema_version: 1,
            generation_recipe_version: "proxy-v1".to_string(),
            tool_manuals: Vec::new(),
            skill_manuals: Vec::new(),
        };

        write_proxy_catalog(&path, &catalog).unwrap();
        let restored = read_proxy_catalog(&path).unwrap().unwrap();

        assert_eq!(restored.generation_recipe_version, "proxy-v1");
        assert_eq!(
            path,
            dir.path()
                .join(".taichu")
                .join("toollery")
                .join("proxy-catalog.json")
        );
    }

    fn sample_manifest(backend_id: &str) -> ToolleryIndexManifest {
        let mut m = ToolleryIndexManifest::default();
        m.backend_id = backend_id.to_string();
        m.source_hashes.insert("grep".into(), "aabb00".into());
        m.source_hashes.insert("bash".into(), "ccdd11".into());
        m.manual_versions.insert("grep".into(), "1.0".into());
        m.manual_versions.insert("bash".into(), "1.0".into());
        m
    }

    // ---- T4 + T5: read_manifest / write_manifest round-trip ----

    #[test]
    fn should_return_none_for_nonexistent_file() {
        let r = read_manifest(Path::new("/tmp/does-not-exist-toollery/m.json"));
        assert!(r.unwrap().is_none());
    }

    #[test]
    fn should_round_trip_manifest_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        let m = sample_manifest("onnx-v1");
        write_manifest(&path, &m).unwrap();
        let loaded = read_manifest(&path).unwrap().unwrap();
        assert_eq!(loaded.backend_id, "onnx-v1");
        assert_eq!(loaded.source_hashes.get("grep").unwrap(), "aabb00");
    }

    #[test]
    fn should_create_parent_dirs_on_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep").join("nested").join("manifest.json");
        let m = ToolleryIndexManifest::default();
        write_manifest(&path, &m).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn should_err_on_corrupt_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        std::fs::write(&path, b"not valid json").unwrap();
        assert!(read_manifest(&path).is_err());
    }

    // ---- T6: decide_rebuild ----

    #[test]
    fn should_return_fresh_when_no_manifest() {
        let hashes = BTreeMap::new();
        match decide_rebuild("any", &hashes, None) {
            RebuildReason::Fresh => {}
            other => panic!("expected Fresh, got {other:?}"),
        }
    }

    #[test]
    fn should_return_backend_changed_on_id_mismatch() {
        let m = sample_manifest("old-backend");
        let hashes = BTreeMap::new();
        match decide_rebuild("new-backend", &hashes, Some(&m)) {
            RebuildReason::BackendChanged(old) => assert_eq!(old, "old-backend"),
            _ => panic!("expected BackendChanged"),
        }
    }

    #[test]
    fn should_return_none_when_hashes_match() {
        let m = sample_manifest("b1");
        let mut current = BTreeMap::new();
        current.insert("grep".into(), "aabb00".into());
        current.insert("bash".into(), "ccdd11".into());
        match decide_rebuild("b1", &current, Some(&m)) {
            RebuildReason::None => {}
            _ => panic!("expected None"),
        }
    }

    #[test]
    fn should_detect_hash_drift_on_changed_value() {
        let m = sample_manifest("b1");
        let mut current = BTreeMap::new();
        current.insert("grep".into(), "aabb00".into());
        current.insert("bash".into(), "CHANGED".into());
        match decide_rebuild("b1", &current, Some(&m)) {
            RebuildReason::HashDrift { drifted } => {
                assert_eq!(drifted, vec!["bash".to_string()]);
            }
            _ => panic!("expected HashDrift"),
        }
    }

    #[test]
    fn should_detect_hash_drift_on_new_entity() {
        let m = sample_manifest("b1");
        let mut current = BTreeMap::new();
        current.insert("grep".into(), "aabb00".into());
        current.insert("bash".into(), "ccdd11".into());
        current.insert("web_search".into(), "newone".into());
        match decide_rebuild("b1", &current, Some(&m)) {
            RebuildReason::HashDrift { drifted } => {
                assert!(drifted.contains(&"web_search".to_string()));
            }
            _ => panic!("expected HashDrift"),
        }
    }

    #[test]
    fn should_detect_hash_drift_on_removed_entity() {
        let m = sample_manifest("b1");
        let mut current = BTreeMap::new();
        // only grep, bash is missing
        current.insert("grep".into(), "aabb00".into());
        match decide_rebuild("b1", &current, Some(&m)) {
            RebuildReason::HashDrift { drifted } => {
                assert!(drifted.contains(&"bash".to_string()));
            }
            _ => panic!("expected HashDrift"),
        }
    }

    // ---- PersistedIndex read/write ----

    fn sample_persisted_index() -> PersistedIndex {
        use super::super::docs::ProxyQueryDoc;
        use super::super::types::EntityKind;
        PersistedIndex {
            schema_version: 1,
            backend_id: "remote-v1".into(),
            entries: vec![PersistedIndexEntry {
                doc: ProxyQueryDoc {
                    proxy_id: "t:grep:q0".into(),
                    entity_kind: EntityKind::Tool,
                    entity_name: "grep".into(),
                    domain: Some("coding".into()),
                    runs_on: vec![],
                    restricted: false,
                    query_text: "find files".into(),
                    verification_score: 0.9,
                    manual_version: "1.0".into(),
                    source_hash: "aabb00112233".into(),
                },
                vector: vec![0.1, 0.2, 0.3],
            }],
        }
    }

    #[test]
    fn should_return_none_for_nonexistent_index_file() {
        let r = read_index(Path::new("/tmp/does-not-exist-toollery/index.json"));
        assert!(r.unwrap().is_none());
    }

    #[test]
    fn should_round_trip_persisted_index_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        let idx = sample_persisted_index();
        write_index(&path, &idx).unwrap();
        let loaded = read_index(&path).unwrap().unwrap();
        assert_eq!(loaded.backend_id, "remote-v1");
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].doc.entity_name, "grep");
        assert_eq!(loaded.entries[0].vector, vec![0.1, 0.2, 0.3]);
    }

    #[test]
    fn should_create_parent_dirs_on_index_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep").join("index.json");
        let idx = sample_persisted_index();
        write_index(&path, &idx).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn should_err_on_corrupt_index_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        std::fs::write(&path, b"not valid json").unwrap();
        assert!(read_index(&path).is_err());
    }
}
