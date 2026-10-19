//! The coding-memory tools — the port of
//! `openjiuwen/core/memory/lite/coding_memory_tool_ops.py`.
//!
//! One memory per `.md` file under the workspace's `coding_memory` node, each
//! with a frontmatter header and one line in the `MEMORY.md` index. The write
//! path is the interesting one: before it writes, it asks the **engine's** LLM
//! checker whether the new body is redundant with, or conflicts with, the
//! memories already there (§4.2 ② — `lite`'s only real edge into `long_term`),
//! and it re-validates a directory snapshot under a per-file lock so two
//! concurrent writes onto the same path cannot both act on a stale view.
//!
//! # Divergences (documented)
//!
//! 1. **`sys_operation` is gone (§7.3).** Reads and writes go through
//!    [`crate::memory::lite::internal`]'s mirrors. `_read_file_safe`,
//!    `_snapshot_memory_files` and `_upsert_memory_index` therefore take no
//!    context — the operation was the only thing they used it for — and the
//!    unreachable `if not sys_op` arms are dropped.
//! 2. **`validate_coding_memory_path` returns `Result<String, String>`.** The
//!    shape `memory_tool_ops` and `frontmatter` already use; the
//!    `"Workspace not initialized"` arm is checked by the call sites first.
//!    Path resolution uses the `internal` `os.path` mirrors, not `std::path`.
//! 3. **[`AppendPlan`] and [`ConflictReport`] replace the loose dict.** Upstream
//!    returns either a finished `WriteResult.to_dict()` or a partial conflict
//!    dict from the same function and tells them apart with
//!    `result.get("mode") == "skip"`; the port names the two outcomes.
//! 4. **The lock registry is a `static` map behind a `std::sync::Mutex`**, and
//!    [`file_lock`] is a plain function. Upstream's `_get_file_lock` is `async`
//!    with a double-checked `asyncio` pattern only because its await splits the
//!    check from the insert; here one acquisition both checks and inserts.
//!    Entries are never removed, for the reason upstream's comment
//!    (`coding_memory_tool_ops.py:23-26`) gives. [`MEMORY_INDEX_LOCK`] is a
//!    `static` of the same process lifetime.
//! 5. **`_upsert_memory_index` reads `name` / `description` with a default**
//!    where upstream indexes them and would raise `KeyError`. Both call sites
//!    run `validate_frontmatter` first, so the raise is unreachable.
//! 6. **`_append_to_existing_file` keeps upstream's outcome.** Upstream
//!    discards both write results, so a failed append leaves the file unchanged
//!    and reports success; the port logs the failure at error level and
//!    continues, which is the same outcome made visible.
//! 7. **`_run_checker` supplies the defaults explicitly** — `DEFAULT_RETRIES`
//!    (upstream's `retries=3`) and the model — and returns before the call
//!    without an llm, exactly as upstream does.
//! 8. **Error text is the I/O error's message**, not `str(e)` from dereferencing
//!    a failed result's absent `.data`. `edit`'s unreadable-file arm answers
//!    upstream's own `failed to read file: {path}` text rather than falling
//!    through to the generic handler.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use serde_json::{json, Value};

use crate::memory::lite::coding_memory_tool_context::CodingMemoryToolContext;
use crate::memory::lite::conflict_types::{WriteMode, WriteResult};
use crate::memory::lite::frontmatter::{
    enrich_frontmatter, extract_body, parse_frontmatter, rebuild_content_with_frontmatter,
    validate_frontmatter, Frontmatter,
};
use crate::memory::lite::internal::{
    list_directory, posix_basename, posix_dirname, posix_join, read_text_file, write_text_file,
};
use crate::memory::lite::manager::{MemoryIndexManager, SearchOptions};
use crate::memory::lite::workspace_view::WorkspaceView;
use crate::memory::long_term::manage::update::mem_update_checker::{
    MemUpdateChecker, MemoryActionItem, MemoryStatus, DEFAULT_RETRIES,
};

/// `MAX_INDEX_LINES` (`coding_memory_tool_ops.py:21`) — the index is capped at
/// this many lines, oldest entries falling off the end.
pub const MAX_INDEX_LINES: usize = 200;

/// `_MAX_CONFLICT_RETRIES` (`:38`) — the snapshot re-validation attempts before
/// the write degrades to no validation at all.
const MAX_CONFLICT_RETRIES: usize = 2;

/// `_file_locks` (`:27`) — one lock per resolved path, kept for the process
/// lifetime (divergence 4).
static FILE_LOCKS: Mutex<BTreeMap<String, Arc<tokio::sync::Mutex<()>>>> =
    Mutex::new(BTreeMap::new());

/// `_memory_index_lock` (`:35`) — `MEMORY.md` is written by every file's writer,
/// so it needs a lock of its own (divergence 4).
static MEMORY_INDEX_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `validate_coding_memory_path` (`coding_memory_tool_ops.py:41`) — the resolved
/// path under the `coding_memory` node, or the message to show the model.
///
/// Only the basename survives: `os.path.join(memory_dir, os.path.basename(path))`
/// (`:51`).
pub fn validate_coding_memory_path(
    path: &str,
    workspace: &dyn WorkspaceView,
) -> Result<String, String> {
    if path.contains("..") || path.starts_with('/') {
        return Err("Invalid path: directory traversal not allowed".to_string());
    }
    if !path.ends_with(".md") {
        return Err("Path must end with .md".to_string());
    }
    // `if not memory_dir` (`:49`) covers the absent node and the empty path
    // alike.
    let Some(memory_dir) = workspace
        .node_path("coding_memory")
        .map(|node| node.to_string_lossy().into_owned())
        .filter(|memory_dir| !memory_dir.is_empty())
    else {
        return Err("coding_memory node not configured".to_string());
    };
    Ok(posix_join(&[&memory_dir, posix_basename(path)]))
}

/// `_resolve_memory_dir` (`:55`) — the context's directory, or the resolved
/// file's parent when it has none.
fn resolve_memory_dir(ctx: &CodingMemoryToolContext, resolved_path: &str) -> String {
    if ctx.coding_memory_dir.is_empty() {
        posix_dirname(resolved_path).to_string()
    } else {
        ctx.coding_memory_dir.clone()
    }
}

/// `_get_file_lock` (`:311`) — the registry's lock for `path`, created on first
/// ask and kept (divergence 4).
fn file_lock(path: &str) -> Arc<tokio::sync::Mutex<()>> {
    let mut locks = FILE_LOCKS.lock().unwrap_or_else(|error| error.into_inner());
    Arc::clone(
        locks
            .entry(path.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
    )
}

/// `_read_file_safe` (`:181`) — the file's text, or `""` for anything
/// unreadable (divergence 1).
fn read_file_safe(filepath: &str) -> String {
    read_text_file(filepath, None).unwrap_or_default()
}

/// `_upsert_memory_index` (`:62`) — replace the file's line in `MEMORY.md`, or
/// insert a fresh one at the top, then cap the index (divergence 5).
async fn upsert_memory_index(memory_dir: &str, filename: &str, fm: &Frontmatter) {
    let _guard = MEMORY_INDEX_LOCK.lock().await;

    let index_path = posix_join(&[memory_dir, "MEMORY.md"]);
    let new_entry = format!(
        "- [{}]({}) — {}",
        fm.get("name").map(String::as_str).unwrap_or_default(),
        filename,
        fm.get("description")
            .map(String::as_str)
            .unwrap_or_default(),
    );

    // `content.split("\n") if content else []` (`:85`) — an empty file is no
    // lines, not one empty line.
    let mut lines: Vec<String> = match read_text_file(&index_path, None) {
        Ok(content) if content.is_empty() => Vec::new(),
        Ok(content) => content.split('\n').map(str::to_string).collect(),
        Err(error) => {
            log::warn!("[memory] Failed to read memory index: {error}");
            Vec::new()
        }
    };

    let needle = format!("]({filename})");
    match lines.iter().position(|line| line.contains(&needle)) {
        Some(index) => lines[index] = new_entry,
        None => lines.insert(0, new_entry),
    }
    lines.truncate(MAX_INDEX_LINES);

    // `create_if_not_exist=True`, `prepend_newline=False` (`:101`).
    let new_content = lines.join("\n");
    if let Err(error) = write_text_file(&index_path, &new_content, false, false, false, true) {
        log::error!("[memory] Failed to update memory index: {error}");
    }
}

/// `_search_similar` (`:194`) — the bodies of the indexed files that look like
/// `body` (`score > threshold`), keyed by path, minus `MEMORY.md` and the file
/// being written.
async fn search_similar(
    ctx: &CodingMemoryToolContext,
    body: &str,
    exclude_path: &str,
    top_k: i64,
    threshold: f64,
) -> IndexMap<String, String> {
    let mut old_memories: IndexMap<String, String> = IndexMap::new();
    let memory_dir = ctx.coding_memory_dir.clone();
    let Some(manager) = ctx.manager() else {
        return old_memories;
    };

    let options = SearchOptions {
        min_score: None,
        max_results: Some(top_k),
    };
    for result in manager.search(body, Some(&options)).await {
        if result.score > threshold && result.path != "MEMORY.md" && result.path != exclude_path {
            let content = read_file_safe(&posix_join(&[&memory_dir, &result.path]));
            if !content.is_empty() {
                let old_body = extract_body(&content);
                if !old_body.is_empty() {
                    old_memories.insert(result.path.clone(), old_body);
                }
            }
        }
    }
    old_memories
}

/// `_run_checker` (`:150`) — the engine's verdict on `new_body` against the old
/// memories. `[]` without an llm and `[]` after a failure, as upstream
/// (divergence 7).
async fn run_checker(
    manager: &MemoryIndexManager,
    new_id: &str,
    new_body: &str,
    old_memories: &IndexMap<String, String>,
) -> Vec<MemoryActionItem> {
    let mut new_memories: IndexMap<String, String> = IndexMap::new();
    new_memories.insert(new_id.to_string(), new_body.to_string());

    let Some(llm) = manager.llm() else {
        return Vec::new();
    };
    let checker = MemUpdateChecker::default();
    match checker
        .check(
            &new_memories,
            old_memories,
            Some(llm.as_ref()),
            DEFAULT_RETRIES,
        )
        .await
    {
        Ok(actions) => actions,
        Err(error) => {
            log::warn!("[memory] MemUpdateChecker failed: {error}");
            Vec::new()
        }
    }
}

/// What `_prepare_append_mode` (`:221`) hands back (divergence 3).
enum AppendPlan {
    /// The write is redundant — a finished `mode: "skip"` reply.
    Skip(Value),
    /// The conflict information to fold into the write result.
    Detected(ConflictReport),
}

/// The `**result` upstream splats into `WriteResult(...)`.
#[derive(Default)]
struct ConflictReport {
    /// `conflict_detected`.
    detected: bool,
    /// `conflicting_files`.
    files: Vec<String>,
    /// `note` — present only when a conflict was found.
    note: Option<String>,
}

impl ConflictReport {
    /// `bool(conflicting)` and the note that goes with a non-empty list
    /// (`:275-278`, `:415-420`).
    fn from_files(files: Vec<String>) -> Self {
        let note = if files.is_empty() {
            None
        } else {
            Some(conflict_note(&files))
        };
        Self {
            detected: !files.is_empty(),
            files,
            note,
        }
    }
}

/// The conflict note of `:417-420`.
fn conflict_note(files: &[String]) -> String {
    format!(
        "Conflicts with: {}. Use coding_memory_read to review, then coding_memory_edit to update.",
        files.join(", ")
    )
}

/// The `mode: "skip"` reply both call sites build (`:261-265`, `:404-408`).
fn skip_payload(resolved: &str, fm: &Frontmatter) -> Value {
    let mut result = WriteResult::new(true, resolved, WriteMode::Skip);
    result.note = Some("Content is redundant with existing memories".to_string());
    result.type_ = fm.get("type").cloned();
    result.to_dict()
}

/// A finished `WriteResult` for a successful create or append (`:456-461`).
fn write_payload(
    resolved: &str,
    mode: WriteMode,
    fm: &Frontmatter,
    report: ConflictReport,
) -> Value {
    let mut result = WriteResult::new(true, resolved, mode);
    result.type_ = fm.get("type").cloned();
    result.conflict_detected = report.detected;
    result.conflicting_files = report.files;
    result.note = report.note;
    result.to_dict()
}

/// `_prepare_append_mode` (`:221`) — the conflict check for a file that already
/// exists: this file's own body (as `__self__`) plus the similar ones.
async fn prepare_append_mode(
    ctx: &CodingMemoryToolContext,
    resolved: &str,
    basename: &str,
    body: &str,
    fm: &Frontmatter,
) -> AppendPlan {
    let mut old_memories: IndexMap<String, String> = IndexMap::new();
    let existing_body = extract_body(&read_file_safe(resolved));
    if !existing_body.is_empty() {
        old_memories.insert("__self__".to_string(), existing_body);
    }
    old_memories.extend(search_similar(ctx, body, basename, 5, 0.75).await);

    let Some(manager) = ctx.manager() else {
        return AppendPlan::Detected(ConflictReport::default());
    };
    if old_memories.is_empty() || manager.llm().is_none() {
        return AppendPlan::Detected(ConflictReport::default());
    }

    let actions = run_checker(manager, basename, body, &old_memories).await;

    // `if actions and not any(a.id == basename …)` (`:260`) — a verdict that
    // never mentions the file itself means the content is already covered.
    if !actions.is_empty() && !actions.iter().any(|action| action.id == basename) {
        return AppendPlan::Skip(skip_payload(resolved, fm));
    }

    // `conflicting` (`:269-272`): a displaced *other* memory, reported under
    // this file's own name when the displaced one is `__self__`.
    let conflicting: Vec<String> = actions
        .iter()
        .filter(|action| action.status == MemoryStatus::Delete && action.id != basename)
        .map(|action| {
            if action.id == "__self__" {
                basename.to_string()
            } else {
                action.id.clone()
            }
        })
        .collect();
    AppendPlan::Detected(ConflictReport::from_files(conflicting))
}

/// `_snapshot_memory_files` (`:283`) — the directory's `.md` names, minus
/// `MEMORY.md`, as the optimistic-concurrency snapshot. Unreadable input is an
/// empty snapshot, as upstream's `except` answers.
fn snapshot_memory_files(memory_dir: &str) -> BTreeSet<String> {
    if memory_dir.is_empty() {
        return BTreeSet::new();
    }
    let Ok(entries) = list_directory(memory_dir) else {
        return BTreeSet::new();
    };
    entries
        .into_iter()
        .filter(|(name, is_directory)| {
            let folded = name.to_lowercase();
            !is_directory && folded.ends_with(".md") && folded != "memory.md"
        })
        .map(|(name, _)| name)
        .collect()
}

/// `_append_to_existing_file` (`:331`) — `"\n\n" + body` appended (with the
/// operation's `prepend_newline` default on top, so three newlines arrive), then
/// the file's frontmatter rewritten with a fresh `updated_at`.
///
/// Both writes are failures-tolerant, like upstream, which never looks at their
/// results (divergence 6).
async fn append_to_existing_file(resolved: &str, body: &str) {
    // `write_file(resolved, content="\n\n"+body, append=True)` (`:344-346`).
    if let Err(error) = write_text_file(resolved, &format!("\n\n{body}"), true, false, true, true) {
        log::error!("[memory] Failed to append to {resolved}: {error}");
        return;
    }

    let full_content = read_file_safe(resolved);
    if let Some(mut parsed) = parse_frontmatter(&full_content) {
        enrich_frontmatter(&mut parsed, true);
        let updated = rebuild_content_with_frontmatter(&full_content, &parsed);
        // `write_file(resolved, content=updated_content,
        // create_if_not_exist=False)` (`:354-356`).
        if let Err(error) = write_text_file(resolved, &updated, true, false, false, false) {
            log::error!("[memory] Failed to update {resolved}: {error}");
        }
    }
}

/// `coding_memory_read_with_context` (`:105`) — the file read with the range,
/// then the same range applied again in memory.
pub async fn coding_memory_read_with_context(
    ctx: Option<&CodingMemoryToolContext>,
    path: &str,
    offset: Option<i64>,
    limit: Option<i64>,
) -> Value {
    let Some(workspace) = ctx.and_then(|ctx| ctx.workspace()).cloned() else {
        return json!({"success": false, "path": path, "content": "", "error": "Workspace not initialized"});
    };
    let full_path = match validate_coding_memory_path(path, workspace.as_ref()) {
        Ok(resolved) => resolved,
        Err(error) => return json!({"success": false, "path": path, "content": "", "error": error}),
    };

    // `offset + limit - 1`, or `(offset, -1)` for "through EOF" (`:123-128`) —
    // the operation reads the second as nothing.
    let line_range = match (offset, limit) {
        (Some(offset), Some(limit)) => Some((offset, offset + limit - 1)),
        (Some(offset), None) => Some((offset, -1)),
        (None, _) => None,
    };
    let data = match read_text_file(&full_path, line_range) {
        Ok(data) => data,
        Err(error) => {
            log::error!("[memory] Read failed: {error}");
            return json!({"success": false, "path": path, "content": "", "error": error.to_string()});
        }
    };

    let rows: Vec<&str> = data.split('\n').collect();
    let total = rows.len() as i64;
    let from_idx = offset.map(|offset| (offset - 1).max(0)).unwrap_or(0);
    let to_idx = limit
        .map(|limit| (from_idx + limit).min(total))
        .unwrap_or(total);
    let content = if from_idx >= total || to_idx <= from_idx {
        String::new()
    } else {
        rows[from_idx as usize..to_idx as usize].join("\n")
    };

    json!({
        "success": true,
        "path": full_path,
        "content": content,
        "totalLines": total,
        "start_line": from_idx + 1,
        "end_line": to_idx,
        "truncated": limit.is_some() && to_idx < total,
    })
}

/// `coding_memory_write_with_context` (`:359`) — validate, enrich, detect
/// conflicts, then write under a per-file lock and update the index.
///
/// The optimistic-concurrency loop re-validates the directory snapshot inside
/// the lock; when it has moved (another writer landed a file), the detection is
/// redone. After [`MAX_CONFLICT_RETRIES`] stale attempts the write proceeds
/// without validation, keeping the last detection result.
pub async fn coding_memory_write_with_context(
    ctx: Option<&CodingMemoryToolContext>,
    path: &str,
    content: &str,
) -> Value {
    let outcome: Result<Value, String> = async {
        let Some(ctx) = ctx else {
            return Ok(
                json!({"success": false, "path": path, "error": "Workspace not initialized"}),
            );
        };
        let Some(workspace) = ctx.workspace().cloned() else {
            return Ok(
                json!({"success": false, "path": path, "error": "Workspace not initialized"}),
            );
        };
        let resolved = match validate_coding_memory_path(path, workspace.as_ref()) {
            Ok(resolved) => resolved,
            Err(error) => return Ok(json!({"success": false, "path": path, "error": error})),
        };

        let Some(mut fm) = parse_frontmatter(content) else {
            return Ok(json!({
                "success": false,
                "path": path,
                "error": "must contain frontmatter(name/description/type)",
            }));
        };
        if let Err(error) = validate_frontmatter(&fm) {
            return Ok(json!({"success": false, "path": path, "error": error}));
        }
        enrich_frontmatter(&mut fm, false);
        let content = rebuild_content_with_frontmatter(content, &fm);
        let body = extract_body(&content);
        if body.is_empty() {
            return Ok(json!({"success": false, "path": path, "error": "no content body"}));
        }

        let basename = posix_basename(&resolved);
        let memory_dir = resolve_memory_dir(ctx, &resolved);

        // `result = {}` (`:389`) — the last detection result, which the degrade
        // path below also reports.
        let mut report = ConflictReport::default();
        for attempt in 0..MAX_CONFLICT_RETRIES {
            // The snapshot is taken outside the lock on purpose: detection may
            // run concurrently, and the lock below only has to catch a snapshot
            // that moved.
            let snapshot = snapshot_memory_files(&memory_dir);
            let file_exists = snapshot.contains(basename);

            if !file_exists {
                let old_memories = search_similar(ctx, &body, basename, 5, 0.75).await;
                let actions = match ctx.manager() {
                    Some(manager) if !old_memories.is_empty() && manager.llm().is_some() => {
                        Some(run_checker(manager, basename, &body, &old_memories).await)
                    }
                    _ => None,
                };
                if let Some(actions) = &actions {
                    if !actions.is_empty() && !actions.iter().any(|action| action.id == basename) {
                        return Ok(skip_payload(&resolved, &fm));
                    }
                }
                let conflicting: Vec<String> = actions
                    .as_ref()
                    .map(|actions| {
                        actions
                            .iter()
                            .filter(|action| {
                                action.id != basename && action.status == MemoryStatus::Delete
                            })
                            .map(|action| action.id.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                report = ConflictReport::from_files(conflicting);
            } else {
                match prepare_append_mode(ctx, &resolved, basename, &body, &fm).await {
                    AppendPlan::Skip(payload) => return Ok(payload),
                    AppendPlan::Detected(detected) => report = detected,
                }
            }

            let lock = file_lock(&resolved);
            let mut stale = false;
            {
                let _guard = lock.lock().await;
                if snapshot_memory_files(&memory_dir) != snapshot {
                    log::info!(
                        "[memory] Snapshot stale on attempt {}, retrying conflict detection",
                        attempt + 1
                    );
                    stale = true;
                } else if file_exists {
                    append_to_existing_file(&resolved, &body).await;
                } else {
                    write_text_file(&resolved, &content, true, false, false, true)
                        .map_err(|error| error.to_string())?;
                }
            }
            if stale {
                continue;
            }

            // The index has its own lock, so it runs outside the file lock
            // (`:453`).
            upsert_memory_index(&memory_dir, basename, &fm).await;
            return Ok(write_payload(
                &resolved,
                if file_exists {
                    WriteMode::Append
                } else {
                    WriteMode::Create
                },
                &fm,
                report,
            ));
        }

        // Degrade: the snapshot never settled, so the write goes in without
        // validation and keeps the last detection result (`:463-491`).
        log::warn!(
            "[memory] Exceeded max conflict retries ({MAX_CONFLICT_RETRIES}), writing without \
             snapshot validation; last conflict detection result preserved: \
             conflict_detected={}, conflicting_files={:?}",
            report.detected,
            report.files
        );

        let lock = file_lock(&resolved);
        let file_exists_now;
        {
            let _guard = lock.lock().await;
            file_exists_now = snapshot_memory_files(&memory_dir).contains(basename);
            if file_exists_now {
                append_to_existing_file(&resolved, &body).await;
            } else {
                write_text_file(&resolved, &content, true, false, false, true)
                    .map_err(|error| error.to_string())?;
            }
        }
        upsert_memory_index(&memory_dir, basename, &fm).await;
        Ok(write_payload(
            &resolved,
            if file_exists_now {
                WriteMode::Append
            } else {
                WriteMode::Create
            },
            &fm,
            report,
        ))
    }
    .await;

    match outcome {
        Ok(payload) => payload,
        Err(message) => {
            log::error!("[memory] coding_memory_write failed: {message}");
            json!({"success": false, "path": path, "error": message})
        }
    }
}

/// `coding_memory_edit_with_context` (`:497`) — the one-occurrence replacement
/// under the file lock, then the index update.
pub async fn coding_memory_edit_with_context(
    ctx: Option<&CodingMemoryToolContext>,
    path: &str,
    old_text: &str,
    new_text: &str,
) -> Value {
    let outcome: Result<Value, String> = async {
        // `if not old_text` (`:504`) — checked before the context.
        if old_text.is_empty() {
            return Ok(json!({"success": false, "error": "old_text cannot be empty"}));
        }
        let Some(ctx) = ctx else {
            return Ok(json!({"success": false, "error": "Workspace not initialized"}));
        };
        let Some(workspace) = ctx.workspace().cloned() else {
            return Ok(json!({"success": false, "error": "Workspace not initialized"}));
        };
        let resolved = match validate_coding_memory_path(path, workspace.as_ref()) {
            Ok(resolved) => resolved,
            Err(error) => return Ok(json!({"success": false, "error": error})),
        };
        let memory_dir = resolve_memory_dir(ctx, &resolved);

        let lock = file_lock(&resolved);
        let new_content = {
            let _guard = lock.lock().await;

            let content = match read_text_file(&resolved, None) {
                Ok(content) => content,
                Err(_) => {
                    return Ok(json!({
                        "success": false,
                        "error": format!("failed to read file: {path}"),
                    }));
                }
            };
            let occurrences = content.matches(old_text).count();
            if occurrences == 0 {
                return Ok(json!({"success": false, "error": "old_text not found in file"}));
            }
            if occurrences > 1 {
                return Ok(json!({
                    "success": false,
                    "error": format!("old_text appears {occurrences} times, please be more specific"),
                }));
            }

            let new_content = content.replacen(old_text, new_text, 1);
            // `create_if_not_exist=True` and everything else at its default —
            // including `prepend_newline=True` (`:539`).
            if let Err(error) = write_text_file(&resolved, &new_content, true, false, false, true) {
                log::error!("[memory] coding_memory_edit failed to write: {error}");
                return Ok(json!({"success": false, "error": error.to_string()}));
            }
            new_content
        };

        // `if fm:` then `if valid:` (`:542-546`) — an edit that left the
        // frontmatter invalid updates the file but not the index.
        if let Some(fm) = parse_frontmatter(&new_content) {
            if validate_frontmatter(&fm).is_ok() {
                upsert_memory_index(&memory_dir, posix_basename(&resolved), &fm).await;
            }
        }
        Ok(json!({"success": true, "path": resolved, "new_content": new_content}))
    }
    .await;

    match outcome {
        Ok(payload) => payload,
        Err(message) => {
            log::error!("[memory] coding_memory_edit failed: {message}");
            json!({"success": false, "error": message})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use crate::memory::lite::config::MemorySettings;
    use crate::memory::lite::manager::{MemoryManagerCache, MemoryManagerParams};
    use crate::memory::lite::testing::{forward_slashes, StubWorkspace, TempDir};
    use crate::models::client::BaseModelClient;
    use crate::models::message::{AssistantMessage, BaseMessage};
    use crate::models::model::Model;
    use crate::models::{AssistantMessageChunk, ModelClientConfig};
    use crate::tools::tool_info::ToolInfo;
    use futures::Stream;
    use std::pin::Pin;

    const ENTRY: &str = "---\nname: rule\ndescription: a rule\ntype: feedback\n---\n\nthe body\n";

    fn context(temp: &TempDir) -> CodingMemoryToolContext {
        let dir = temp.join("coding").to_string_lossy().into_owned();
        CodingMemoryToolContext::new(
            Some(Arc::new(
                StubWorkspace::new(temp.path()).with_node("coding_memory", "coding"),
            )),
            dir,
        )
    }

    /// A `BaseModelClient` answering one canned text — enough to drive the
    /// checker without a live endpoint (the `StubClient` pattern of
    /// `mem_update_checker.rs`).
    struct StubClient {
        response: String,
    }

    #[async_trait::async_trait]
    impl BaseModelClient for StubClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(AssistantMessage::new(&self.response))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    /// The coding context over `temp` with a live manager carrying a stub llm —
    /// what the write path's conflict detection needs
    /// (`coding_memory_tool_ops.py:165`).
    async fn context_with_llm(temp: &TempDir, response: &str) -> CodingMemoryToolContext {
        let mut context = context(temp);
        let mut settings = MemorySettings::default();
        settings.sync.watch = false;

        let mut params = MemoryManagerParams::new(
            "default",
            context.base.workspace.clone().expect("workspace"),
        );
        params.settings = Some(settings);
        params.node_name = "coding_memory".to_string();
        let manager = MemoryManagerCache::new()
            .get(params)
            .await
            .expect("manager");
        manager.set_llm(Some(Arc::new(Model::with_client(
            Box::new(StubClient {
                response: response.to_string(),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        ))));

        context.base.manager = Some(manager);
        context
    }

    #[test]
    fn validate_coding_memory_path_keeps_only_the_basename() {
        // coding_memory_tool_ops.py:41-52.
        let workspace = StubWorkspace::new("/ws").with_node("coding_memory", "coding_memory");
        assert_eq!(
            validate_coding_memory_path("rule.md", &workspace).map(|path| forward_slashes(&path)),
            Ok("/ws/coding_memory/rule.md".to_string())
        );
        assert_eq!(
            validate_coding_memory_path("sub/rule.md", &workspace)
                .map(|path| forward_slashes(&path)),
            Ok("/ws/coding_memory/rule.md".to_string())
        );
        assert_eq!(
            validate_coding_memory_path("rule.txt", &workspace),
            Err("Path must end with .md".to_string())
        );
        assert_eq!(
            validate_coding_memory_path("../rule.md", &workspace),
            Err("Invalid path: directory traversal not allowed".to_string())
        );
        assert_eq!(
            validate_coding_memory_path("rule.md", &StubWorkspace::new("/ws")),
            Err("coding_memory node not configured".to_string())
        );
    }

    #[test]
    fn the_snapshot_is_the_directories_markdown_names() {
        // `:283-308` — one level, `.md` case-insensitively, `MEMORY.md` out.
        let temp = TempDir::new("snapshot");
        temp.write("cm/a.md", "x");
        temp.write("cm/b.MD", "x");
        temp.write("cm/MEMORY.md", "x");
        temp.write("cm/notes.txt", "x");
        std::fs::create_dir_all(temp.join("cm/sub.md")).unwrap();

        let dir = temp.join("cm").to_string_lossy().into_owned();
        assert_eq!(
            snapshot_memory_files(&dir),
            BTreeSet::from(["a.md".to_string(), "b.MD".to_string()])
        );
        assert!(snapshot_memory_files("").is_empty());
        assert!(snapshot_memory_files(&temp.join("missing").to_string_lossy()).is_empty());

        // test_coding_memory_conflict_detection.py:165-190 — the snapshot's
        // equality is by contents: unchanged answers equal, and a file landing
        // or leaving both read as stale.
        assert_eq!(snapshot_memory_files(&dir), snapshot_memory_files(&dir));
        temp.write("cm/c.md", "x");
        assert_ne!(
            snapshot_memory_files(&dir),
            BTreeSet::from(["a.md".to_string(), "b.MD".to_string()])
        );
        std::fs::remove_file(temp.join("cm/a.md")).unwrap();
        assert_ne!(
            snapshot_memory_files(&dir),
            BTreeSet::from(["a.md".to_string(), "b.MD".to_string(), "c.md".to_string()])
        );
        assert!(snapshot_memory_files(&dir).contains("c.md"));
    }

    #[test]
    fn one_lock_per_path_and_never_removed() {
        // Divergence 4 — the same path always answers the same lock handle.
        let first = file_lock("/tmp/lite-lock-a.md");
        let second = file_lock("/tmp/lite-lock-a.md");
        assert!(Arc::ptr_eq(&first, &second));
        assert!(!Arc::ptr_eq(&first, &file_lock("/tmp/lite-lock-b.md")));
    }

    #[tokio::test]
    async fn a_write_creates_the_file_enriches_the_frontmatter_and_indexes_it() {
        let temp = TempDir::new("coding_write");
        let ctx = context(&temp);

        let payload = coding_memory_write_with_context(Some(&ctx), "rule.md", ENTRY).await;
        assert_eq!(payload["success"], json!(true));
        assert_eq!(payload["mode"], json!("create"));
        assert_eq!(payload["type"], json!("feedback"));
        assert!(payload.get("conflict_detected").is_none(), "{payload}");

        // The write prepends a newline (the operation's default), and the
        // frontmatter gained both timestamps.
        let file = std::fs::read_to_string(temp.join("coding/rule.md")).unwrap();
        assert!(
            file.starts_with("\n---\nname: rule\ndescription: a rule\ntype: feedback\n"),
            "{file:?}"
        );
        assert!(file.ends_with("\n---\n\nthe body"), "{file:?}");
        assert_eq!(file.matches("created_at: ").count(), 1, "{file:?}");
        assert_eq!(file.matches("updated_at: ").count(), 1, "{file:?}");

        // One index line, scraped from the frontmatter.
        let index = std::fs::read_to_string(temp.join("coding/MEMORY.md")).unwrap();
        assert_eq!(index, "- [rule](rule.md) — a rule");
    }

    #[tokio::test]
    async fn a_second_write_appends_and_updates_the_index_in_place() {
        let temp = TempDir::new("coding_append");
        let ctx = context(&temp);

        coding_memory_write_with_context(Some(&ctx), "rule.md", ENTRY).await;
        let payload = coding_memory_write_with_context(Some(&ctx), "rule.md", ENTRY).await;
        assert_eq!(payload["success"], json!(true));
        assert_eq!(payload["mode"], json!("append"));

        // The append is `"\n\n" + body` with `prepend_newline` on top; the
        // frontmatter rewrite then prepends another newline of its own.
        let file = std::fs::read_to_string(temp.join("coding/rule.md")).unwrap();
        assert!(file.ends_with("\n\n\nthe body"), "{file:?}");
        assert_eq!(file.matches("the body").count(), 2, "{file:?}");
        assert_eq!(file.matches("created_at").count(), 1, "{file:?}");

        // The same line is replaced, not duplicated.
        let index = std::fs::read_to_string(temp.join("coding/MEMORY.md")).unwrap();
        assert_eq!(index, "- [rule](rule.md) — a rule");
    }

    #[tokio::test]
    async fn a_write_without_frontmatter_or_body_is_rejected() {
        let temp = TempDir::new("coding_write_reject");
        let ctx = context(&temp);

        let no_fm = coding_memory_write_with_context(Some(&ctx), "rule.md", "just prose").await;
        assert_eq!(
            no_fm,
            json!({"success": false, "path": "rule.md", "error": "must contain frontmatter(name/description/type)"})
        );

        let bad_type = coding_memory_write_with_context(
            Some(&ctx),
            "rule.md",
            "---\nname: rule\ndescription: a rule\ntype: bogus\n---\n\nthe body\n",
        )
        .await;
        assert_eq!(
            bad_type["error"],
            json!("type must be one of: ('user', 'feedback', 'project', 'reference')")
        );

        let empty_body = coding_memory_write_with_context(
            Some(&ctx),
            "rule.md",
            "---\nname: rule\ndescription: a rule\ntype: feedback\n---\n\n",
        )
        .await;
        assert_eq!(
            empty_body,
            json!({"success": false, "path": "rule.md", "error": "no content body"})
        );
    }

    #[tokio::test]
    async fn an_edit_replaces_one_occurrence_and_updates_the_index() {
        let temp = TempDir::new("coding_edit");
        let ctx = context(&temp);
        coding_memory_write_with_context(Some(&ctx), "rule.md", ENTRY).await;

        let payload =
            coding_memory_edit_with_context(Some(&ctx), "rule.md", "the body", "a new body").await;
        assert_eq!(payload["success"], json!(true));
        assert_eq!(
            payload["path"],
            json!(temp.join("coding/rule.md").to_string_lossy())
        );
        assert!(payload["new_content"]
            .as_str()
            .expect("text")
            .contains("a new body"));

        let file = std::fs::read_to_string(temp.join("coding/rule.md")).unwrap();
        assert!(file.contains("a new body"), "{file:?}");
        assert!(!file.contains("the body"), "{file:?}");
        // The index is rewritten from the edited frontmatter, unchanged here.
        let index = std::fs::read_to_string(temp.join("coding/MEMORY.md")).unwrap();
        assert_eq!(index, "- [rule](rule.md) — a rule");
    }

    #[tokio::test]
    async fn the_edit_errors_are_upstreams_three_messages() {
        // `:504-536` — the empty check first, then not-found, then repeats.
        let temp = TempDir::new("coding_edit_errors");
        let ctx = context(&temp);
        std::fs::create_dir_all(temp.join("coding")).unwrap();
        std::fs::write(temp.join("coding/rule.md"), "same\nsame\n").unwrap();

        assert_eq!(
            coding_memory_edit_with_context(Some(&ctx), "rule.md", "", "x").await,
            json!({"success": false, "error": "old_text cannot be empty"})
        );
        assert_eq!(
            coding_memory_edit_with_context(Some(&ctx), "rule.md", "absent", "x").await,
            json!({"success": false, "error": "old_text not found in file"})
        );
        assert_eq!(
            coding_memory_edit_with_context(Some(&ctx), "rule.md", "same", "x").await,
            json!({"success": false, "error": "old_text appears 2 times, please be more specific"})
        );
        assert_eq!(
            coding_memory_edit_with_context(Some(&ctx), "missing.md", "same", "x").await,
            json!({"success": false, "error": "failed to read file: missing.md"})
        );
    }

    #[tokio::test]
    async fn a_missing_workspace_answers_upstreams_payloads() {
        // `:366`, `:507`.
        assert_eq!(
            coding_memory_write_with_context(None, "rule.md", ENTRY).await,
            json!({"success": false, "path": "rule.md", "error": "Workspace not initialized"})
        );
        assert_eq!(
            coding_memory_edit_with_context(None, "rule.md", "a", "b").await,
            json!({"success": false, "error": "Workspace not initialized"})
        );
        assert_eq!(
            coding_memory_read_with_context(None, "rule.md", None, None).await,
            json!({"success": false, "path": "rule.md", "content": "", "error": "Workspace not initialized"})
        );
    }

    #[tokio::test]
    async fn read_slices_the_offset_and_limit_like_upstream() {
        // `:123-144` — the operation's range first, then the in-memory slice.
        let temp = TempDir::new("coding_read");
        let ctx = context(&temp);
        std::fs::create_dir_all(temp.join("coding")).unwrap();
        std::fs::write(temp.join("coding/rule.md"), "one\ntwo\nthree\n").unwrap();

        let all = coding_memory_read_with_context(Some(&ctx), "rule.md", None, None).await;
        assert_eq!(all["content"], json!("one\ntwo\nthree\n"));
        assert_eq!(all["totalLines"], json!(4));
        assert_eq!(all["end_line"], json!(4));

        let window = coding_memory_read_with_context(Some(&ctx), "rule.md", Some(1), Some(2)).await;
        assert_eq!(window["content"], json!("one\ntwo"));
        assert_eq!(window["truncated"], json!(true));

        // `(offset, -1)` for "no limit" reaches the operation's "nothing" arm.
        let bare = coding_memory_read_with_context(Some(&ctx), "rule.md", Some(2), None).await;
        assert_eq!(bare["content"], json!(""));
        assert_eq!(bare["totalLines"], json!(1));
    }

    #[tokio::test]
    async fn read_reports_a_missing_file() {
        // test_coding_memory_tools.py:161-167 — the read of an absent file.
        let temp = TempDir::new("coding_read_missing");
        let ctx = context(&temp);
        std::fs::create_dir_all(temp.join("coding")).unwrap();

        let payload = coding_memory_read_with_context(Some(&ctx), "absent.md", None, None).await;
        assert_eq!(payload["success"], json!(false));
        assert_eq!(payload["path"], json!("absent.md"));
        assert_eq!(payload["content"], json!(""));
        assert!(payload["error"].is_string(), "{payload}");
    }

    #[tokio::test]
    async fn every_valid_type_is_accepted_by_the_write() {
        // test_coding_memory_tools.py:62-121 — the four `VALID_TYPES` each
        // write; only an unknown one is refused.
        let temp = TempDir::new("coding_types");
        let ctx = context(&temp);

        for (index, kind) in ["user", "feedback", "project", "reference"]
            .iter()
            .enumerate()
        {
            let path = format!("rule-{index}.md");
            let content = format!(
                "---\nname: rule-{index}\ndescription: a rule\ntype: {kind}\n---\n\nthe body\n"
            );
            let payload = coding_memory_write_with_context(Some(&ctx), &path, &content).await;
            assert_eq!(payload["success"], json!(true), "{kind}: {payload}");
            assert_eq!(payload["type"], json!(kind));
            assert_eq!(payload["mode"], json!("create"));
        }
    }

    #[tokio::test]
    async fn the_index_caps_at_max_index_lines() {
        // `lines[:MAX_INDEX_LINES]` (`:100`) — the newest line goes on top and
        // the index stops growing.
        assert_eq!(MAX_INDEX_LINES, 200);
        let temp = TempDir::new("coding_index_cap");
        let dir = temp.join("coding").to_string_lossy().into_owned();

        for index in 0..MAX_INDEX_LINES + 5 {
            let fm: Frontmatter = [
                ("name".to_string(), format!("f{index}")),
                ("description".to_string(), "a rule".to_string()),
            ]
            .into_iter()
            .collect();
            upsert_memory_index(&dir, &format!("f{index}.md"), &fm).await;
        }

        let index = std::fs::read_to_string(temp.join("coding/MEMORY.md")).unwrap();
        let lines: Vec<&str> = index.lines().collect();
        assert_eq!(lines.len(), MAX_INDEX_LINES);
        assert_eq!(lines[0], "- [f204](f204.md) — a rule");
        assert_eq!(lines[MAX_INDEX_LINES - 1], "- [f5](f5.md) — a rule");
    }

    #[test]
    fn the_conflict_note_names_the_files() {
        // test_coding_memory_conflict_detection.py:349-374 over the text of
        // `coding_memory_tool_ops.py:275-278`.
        assert_eq!(
            conflict_note(&["old.md".to_string()]),
            "Conflicts with: old.md. Use coding_memory_read to review, then coding_memory_edit to update."
        );
        assert_eq!(
            conflict_note(&["old1.md".to_string(), "old2.md".to_string()]),
            "Conflicts with: old1.md, old2.md. Use coding_memory_read to review, then coding_memory_edit to update."
        );
    }

    #[test]
    fn max_conflict_retries_stays_small() {
        // test_coding_memory_conflict_detection.py:189-195 — `>= 1` and `<= 5`,
        // so the loop can neither spin nor give up on the first stale read.
        assert!((1..=5).contains(&MAX_CONFLICT_RETRIES));
    }

    #[tokio::test]
    async fn an_append_that_displaces_this_file_reports_the_conflict() {
        // The engine's verdict reaches the payload: a `conflicting` answer from
        // `MemUpdateChecker` becomes `conflict_detected` + `conflicting_files`
        // + the note (`:269-278`), with `__self__` reported under this file's
        // own name.
        let temp = TempDir::new("coding_conflict");
        let ctx = context_with_llm(
            &temp,
            r#"[{"info_id": "rule.md", "info_text": "the new body", "result": "conflicting",
                 "related_infos": {"__self__": "the body"}}]"#,
        )
        .await;

        coding_memory_write_with_context(Some(&ctx), "rule.md", ENTRY).await;
        let payload = coding_memory_write_with_context(
            Some(&ctx),
            "rule.md",
            "---\nname: rule\ndescription: a rule\ntype: feedback\n---\n\nthe new body\n",
        )
        .await;

        assert_eq!(payload["success"], json!(true));
        assert_eq!(payload["mode"], json!("append"));
        assert_eq!(payload["conflict_detected"], json!(true));
        assert_eq!(payload["conflicting_files"], json!(["rule.md"]));
        assert_eq!(
            payload["note"],
            json!("Conflicts with: rule.md. Use coding_memory_read to review, then coding_memory_edit to update.")
        );
        // The write still happens (`:456-491`): the file gained the new body.
        let file = std::fs::read_to_string(temp.join("coding/rule.md")).unwrap();
        assert!(file.contains("the new body"), "{file:?}");

        ctx.manager().expect("manager").close().await;
    }

    #[tokio::test]
    async fn an_append_the_checker_never_names_is_skipped() {
        // `if actions and not any(a.id == basename …)` (`:260`): an answer that
        // never names this file means the content is already covered.
        let temp = TempDir::new("coding_skip");
        let ctx = context_with_llm(
            &temp,
            r#"[{"info_id": "__self__", "info_text": "the body", "result": "none"}]"#,
        )
        .await;

        coding_memory_write_with_context(Some(&ctx), "rule.md", ENTRY).await;
        let before = std::fs::read_to_string(temp.join("coding/rule.md")).unwrap();
        let payload = coding_memory_write_with_context(
            Some(&ctx),
            "rule.md",
            "---\nname: rule\ndescription: a rule\ntype: feedback\n---\n\nmore prose\n",
        )
        .await;

        assert_eq!(payload["success"], json!(true));
        assert_eq!(payload["mode"], json!("skip"));
        assert_eq!(payload["type"], json!("feedback"));
        assert_eq!(
            payload["note"],
            json!("Content is redundant with existing memories")
        );
        // Nothing was written.
        assert_eq!(
            std::fs::read_to_string(temp.join("coding/rule.md")).unwrap(),
            before
        );

        ctx.manager().expect("manager").close().await;
    }
}
