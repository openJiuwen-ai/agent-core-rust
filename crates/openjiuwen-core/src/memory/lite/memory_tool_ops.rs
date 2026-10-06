//! The general lite memory tools — the port of
//! `openjiuwen/core/memory/lite/memory_tool_ops.py`.
//!
//! Six plain functions — upstream carries no `@tool` decorator here either, and
//! the wrappers that register them live in the harness, out of the ported range.
//! What is here is the logic and the exact payload shape the model sees: the
//! path validator, search, get, read, write and edit.
//!
//! # Divergences (documented)
//!
//! 1. **`validate_memory_path` returns `Result<String, String>`.** Upstream's
//!    `(bool, str)` becomes `Ok(resolved)` / `Err(message)`, the shape
//!    [`crate::memory::lite::frontmatter::validate_frontmatter`] already uses.
//!    Its `"Workspace not initialized"` arm moves to the call sites, which hold
//!    the context and check it before resolving.
//! 2. **`sys_operation` is gone (§7.3).** The reads and writes go through
//!    [`crate::memory::lite::internal`]'s mirrors instead, so the unreachable
//!    "no available sys_operation" arms are dropped (the `read_memory` and
//!    `edit_memory` ones), and so is `write_memory`'s trailing fall-through —
//!    its `try` now has no failing statement but the I/O itself.
//! 3. **`session_key` is dropped.** The tool layer threads it into `opts`, but
//!    nothing reads it: `MemoryIndexManager::search` looks at `min_score` and
//!    `max_results` only (`manager.py:1191-1219`), and no other file in
//!    `memory/**` mentions the name.
//! 4. **The cache is an explicit first parameter** ([`MemoryManagerCache`], D6)
//!    for the two ops that build a manager — `search` and `get`. Upstream reads
//!    the module-level `INDEX_CACHE` through the classmethod.
//! 5. **`read_memory` keeps both of its slices.** The file read already slices
//!    with `line_range` and [`view_lines`] slices again from the same `offset`,
//!    exactly as upstream; dropping the second step would change what an
//!    `offset > 1` answers. `line_range_to_fs_read`'s `(offset, -1)` for "no
//!    limit" is kept too, which is why an `offset` without a `limit` reaches the
//!    operation's "nothing" arm and answers empty content.
//! 6. **Path resolution uses `internal`'s `os.path` mirrors.** `posix_basename` /
//!    `posix_join` keep `posixpath`'s edge cases (`internal` divergence 10) —
//!    `Path` would repair a trailing separator the model sent. The daily-name
//!    pattern keeps Python's `\d` (`\p{Nd}` in both engines); the regex crate's
//!    `$` is end-of-text where Python's also matches before a final newline.
//! 7. **Error text is the I/O error's message.** Upstream's `except` reports
//!    `str(e)`, which for a failed file operation is an `AttributeError` on the
//!    absent `.data` of the result object; the port reports what actually failed.
//! 8. **`search` has no `except`** — neither `search` nor `status` can fail in
//!    the port (`manager.rs` returns a plain list and a plain object), so the
//!    only failure left is a missing manager, and that is answered before the
//!    call.

use serde_json::{json, Value};

use crate::memory::lite::internal::{posix_basename, posix_join, read_text_file, write_text_file};
use crate::memory::lite::manager::{MemoryManagerCache, SearchOptions};
use crate::memory::lite::memory_tool_context::MemoryToolContext;
use crate::memory::lite::workspace_view::WorkspaceView;

/// `re.match(r"^\d{4}-\d{2}-\d{2}\.md$", basename)` (`memory_tool_ops.py:31`).
///
/// `\d` is `\p{Nd}` in both engines, so the port keeps the crate's default
/// Unicode classes (divergence 6).
fn is_daily_memory_name(basename: &str) -> bool {
    use std::sync::OnceLock;

    static DAILY: OnceLock<regex::Regex> = OnceLock::new();
    DAILY
        .get_or_init(|| regex::Regex::new(r"^\d{4}-\d{2}-\d{2}\.md$").expect("valid pattern"))
        .is_match(basename)
}

/// Upstream's `os.path.join(...) if memory_dir and part else None`, written out
/// at each arm of the validator.
fn join_under(memory_dir: Option<&str>, parts: &[Option<&str>]) -> Option<String> {
    let mut all = vec![memory_dir?];
    for part in parts {
        all.push((*part)?);
    }
    Some(posix_join(&all))
}

/// `validate_memory_path` (`memory_tool_ops.py:18`) — the resolved path under
/// the workspace's `memory` node, or the message to show the model.
///
/// Dispatch is on the **basename**: `USER.md` is its own node, `MEMORY.md` and
/// `YYYY-MM-DD.md` live under the `MEMORY.md` / `daily_memory` directories, and
/// anything else is joined to the node directly — so a subdirectory in `path` is
/// discarded, as upstream discards it.
pub fn validate_memory_path(path: &str, workspace: &dyn WorkspaceView) -> Result<String, String> {
    // `if ".." in path or path.startswith("/")` (`:22`).
    if path.contains("..") || path.starts_with('/') {
        return Err("Invalid path: directory traversal not allowed".to_string());
    }

    let basename = posix_basename(path);
    let memory_dir = workspace
        .node_path("memory")
        .map(|node| node.to_string_lossy().into_owned());

    let resolved = if basename == "USER.md" {
        workspace
            .node_path("USER.md")
            .map(|node| node.to_string_lossy().into_owned())
    } else if basename == "MEMORY.md" {
        join_under(
            memory_dir.as_deref(),
            &[workspace.directory("MEMORY.md").as_deref()],
        )
    } else if is_daily_memory_name(basename) {
        join_under(
            memory_dir.as_deref(),
            &[
                workspace.directory("daily_memory").as_deref(),
                Some(basename),
            ],
        )
    } else {
        join_under(memory_dir.as_deref(), &[Some(basename)])
    };

    resolved.ok_or_else(|| format!("Cannot resolve path: {path}"))
}

/// `memory_search_with_context` (`memory_tool_ops.py:41`) — the hits, each with
/// its `citation`, plus the provider and model the index reports.
pub async fn memory_search_with_context(
    ctx: Option<&mut MemoryToolContext>,
    cache: &MemoryManagerCache,
    query: &str,
    max_results: Option<i64>,
    min_score: Option<f64>,
) -> Value {
    let Some(ctx) = ctx else {
        return json!({"results": [], "disabled": true, "error": "Memory manager not available"});
    };
    if !ctx.ensure_manager(cache).await {
        return json!({"results": [], "disabled": true, "error": "Memory manager not available"});
    }
    let Some(manager) = ctx.manager.as_ref() else {
        return json!({"results": [], "disabled": true, "error": "Memory manager not initialized"});
    };

    // `opts` holds a key only for the arguments that arrived (`:67-73`), and an
    // empty dict is passed as `None` (`:74`). `session_key` is gone
    // (divergence 3).
    let options = if max_results.is_some() || min_score.is_some() {
        Some(SearchOptions {
            min_score,
            max_results,
        })
    } else {
        None
    };

    let mut results: Vec<Value> = Vec::new();
    for result in manager.search(query, options.as_ref()).await {
        // `r["citation"]` (`:76-79`).
        let citation = if result.start_line == result.end_line {
            format!("{}#L{}", result.path, result.start_line)
        } else {
            format!(
                "{}#L{}-L{}",
                result.path, result.start_line, result.end_line
            )
        };
        let mut value = result.to_dict();
        if let Value::Object(fields) = &mut value {
            fields.insert("citation".to_string(), Value::from(citation));
        }
        results.push(value);
    }

    let status = manager.status();
    json!({
        "results": results,
        "provider": status.get("provider").cloned().unwrap_or(Value::Null),
        "model": status.get("model").cloned().unwrap_or(Value::Null),
        "disabled": false,
    })
}

/// `memory_get_with_context` (`memory_tool_ops.py:92`) — the manager's own
/// `read_file` view of one memory file, `disabled` appended last.
pub async fn memory_get_with_context(
    ctx: Option<&mut MemoryToolContext>,
    cache: &MemoryManagerCache,
    path: &str,
    from_line: Option<i64>,
    lines: Option<i64>,
) -> Value {
    let Some(workspace) = ctx.as_ref().and_then(|ctx| ctx.workspace()).cloned() else {
        return json!({"path": path, "text": "", "disabled": true, "error": "Workspace not initialized"});
    };
    let resolved = match validate_memory_path(path, workspace.as_ref()) {
        Ok(resolved) => resolved,
        Err(error) => return json!({"path": path, "text": "", "disabled": true, "error": error}),
    };

    let Some(ctx) = ctx else {
        return json!({"path": resolved, "text": "", "disabled": true, "error": "Memory manager not available"});
    };
    if !ctx.ensure_manager(cache).await {
        return json!({"path": resolved, "text": "", "disabled": true, "error": "Memory manager not available"});
    }
    let Some(manager) = ctx.manager.as_ref() else {
        return json!({"path": resolved, "text": "", "disabled": true, "error": "Memory manager not initialized"});
    };

    match manager.read_file(&resolved, from_line, lines).await {
        // `{**rf, "disabled": False}` (`:115`) — `disabled` lands last.
        Ok(mut payload) => {
            if let Value::Object(fields) = &mut payload {
                fields.insert("disabled".to_string(), Value::Bool(false));
            }
            payload
        }
        Err(error) => {
            log::error!("[memory] Memory get failed: {error}");
            json!({"path": resolved, "text": "", "disabled": true, "error": error.message()})
        }
    }
}

/// `write_memory_with_context` (`memory_tool_ops.py:121`) — appends (or
/// creates) a memory file and reports whether anything was written before it.
pub async fn write_memory_with_context(
    ctx: Option<&MemoryToolContext>,
    path: &str,
    content: &str,
    append: bool,
) -> Value {
    let Some(workspace) = ctx.and_then(|ctx| ctx.workspace()).cloned() else {
        return json!({"success": false, "path": path, "error": "Workspace not initialized"});
    };
    let resolved = match validate_memory_path(path, workspace.as_ref()) {
        Ok(resolved) => resolved,
        Err(error) => return json!({"success": false, "path": path, "error": error}),
    };

    // `prepend_newline=append`, `append=True`, `create_if_not_exist=True`
    // (`:143-145`); `append_newline` keeps its `False` default. The answer is
    // the number of bytes written, not the file's size.
    match write_text_file(&resolved, content, append, false, true, true) {
        Ok(size) => {
            log::info!(
                "[memory] {} file: {resolved}",
                if append { "Appended to" } else { "Wrote" }
            );
            json!({
                "success": true,
                "path": resolved,
                "fullPath": resolved,
                "appended": append,
                "fileExisted": size > 0,
            })
        }
        Err(error) => {
            log::error!("[memory] Write failed: {error}");
            json!({"success": false, "path": path, "error": error.to_string()})
        }
    }
}

/// `edit_memory_with_context` (`memory_tool_ops.py:162`) — the one-occurrence
/// replacement, verbatim (no newline is added on either side).
pub async fn edit_memory_with_context(
    ctx: Option<&MemoryToolContext>,
    path: &str,
    old_text: &str,
    new_text: &str,
) -> Value {
    let Some(workspace) = ctx.and_then(|ctx| ctx.workspace()).cloned() else {
        return json!({"success": false, "path": path, "error": "Workspace not initialized"});
    };
    let resolved = match validate_memory_path(path, workspace.as_ref()) {
        Ok(resolved) => resolved,
        Err(error) => return json!({"success": false, "path": path, "error": error}),
    };

    let content = match read_text_file(&resolved, None) {
        Ok(content) => content,
        Err(error) => {
            log::error!("[memory] Edit failed: {error}");
            return json!({"success": false, "path": path, "error": error.to_string()});
        }
    };
    if !content.contains(old_text) {
        return json!({
            "success": false,
            "path": path,
            "error": "old_text not found in file. Use read_memory tool to check exact content.",
        });
    }
    let occurrences = content.matches(old_text).count();
    if occurrences > 1 {
        return json!({
            "success": false,
            "path": path,
            "error": format!("old_text appears {occurrences} times in file. Be more specific."),
        });
    }

    let new_content = content.replacen(old_text, new_text, 1);
    // `prepend_newline=False`, `append_newline=False` (`:198-199`) — the
    // replacement is written verbatim, unlike every other write in `lite`.
    if let Err(error) = write_text_file(&resolved, &new_content, false, false, false, true) {
        log::error!("[memory] Edit failed: {error}");
        return json!({"success": false, "path": path, "error": error.to_string()});
    }

    log::info!("[memory] Edited file: {resolved}");
    json!({
        "success": true,
        "path": resolved,
        "replaced": old_text,
        "new_text": new_text,
    })
}

/// `_line_range_to_fs_read` (`memory_tool_ops.py:219`) — the tool's
/// offset/limit as the operation's 1-based inclusive range; `(first, -1)` is
/// upstream's "through EOF", which the operation reads as "nothing".
fn line_range_to_fs_read(first_line: Option<i64>, line_cap: Option<i64>) -> Option<(i64, i64)> {
    let first_line = first_line?;
    match line_cap {
        Some(cap) => Some((first_line, first_line + cap - 1)),
        None => Some((first_line, -1)),
    }
}

/// `_view_lines` (`memory_tool_ops.py:230`) — the excerpt plus
/// `(total, start_idx, end_idx, truncated)`.
///
/// `start_idx` is 1-based-input to 0-based-index; an `offset` past the end
/// answers an empty excerpt with an `end_idx` below `start_idx`, which is the
/// shape the payload reproduces.
fn view_lines(
    all_lines: &[&str],
    first_line: Option<i64>,
    line_cap: Option<i64>,
) -> (String, i64, i64, i64, bool) {
    let total = all_lines.len() as i64;
    let start_idx = first_line.map(|first| (first - 1).max(0)).unwrap_or(0);
    let end_idx = match line_cap {
        None => total,
        Some(cap) => (start_idx + cap).min(total),
    };
    let text = if start_idx >= total || end_idx <= start_idx {
        String::new()
    } else {
        all_lines[start_idx as usize..end_idx as usize].join("\n")
    };
    (
        text,
        total,
        start_idx,
        end_idx,
        line_cap.is_some() && end_idx < total,
    )
}

/// `read_memory_with_context` (`memory_tool_ops.py:247`) — the file read with
/// the range, then the same range applied again in memory (divergence 5).
pub async fn read_memory_with_context(
    ctx: Option<&MemoryToolContext>,
    path: &str,
    offset: Option<i64>,
    limit: Option<i64>,
) -> Value {
    let Some(workspace) = ctx.and_then(|ctx| ctx.workspace()).cloned() else {
        return json!({"success": false, "path": path, "content": "", "error": "Workspace not initialized"});
    };
    let full_path = match validate_memory_path(path, workspace.as_ref()) {
        Ok(resolved) => resolved,
        Err(error) => return json!({"success": false, "path": path, "content": "", "error": error}),
    };

    let content = match read_text_file(&full_path, line_range_to_fs_read(offset, limit)) {
        Ok(content) => content,
        Err(error) => {
            log::error!("[memory] Read failed: {error}");
            return json!({"success": false, "path": path, "content": "", "error": error.to_string()});
        }
    };

    // `(content or "").split("\n")` (`:269`) — the empty string splits to one
    // empty line, unlike the manager's own `read_file`.
    let all_lines: Vec<&str> = content.split('\n').collect();
    let (body, total, start_idx, end_idx, truncated) = view_lines(&all_lines, offset, limit);
    json!({
        "success": true,
        "path": full_path,
        "content": body,
        "totalLines": total,
        "start_line": start_idx + 1,
        "end_line": end_idx,
        "truncated": truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::lite::memory_tool_context_base::LiteMemoryToolContextBase;
    use crate::memory::lite::testing::{StubWorkspace, TempDir};
    use std::sync::Arc;

    /// The node/directory schema the call sites are written against: `memory`,
    /// `USER.md`, `MEMORY.md` and `daily_memory`.
    fn workspace(root: &str) -> StubWorkspace {
        StubWorkspace::default_schema(root)
            .with_node("USER.md", "USER.md")
            .with_directory("MEMORY.md", "MEMORY.md")
    }

    fn context(temp: &TempDir) -> LiteMemoryToolContextBase {
        LiteMemoryToolContextBase {
            workspace: Some(Arc::new(workspace(&temp.path().to_string_lossy()))),
            ..Default::default()
        }
    }

    #[test]
    fn validate_memory_path_dispatches_on_the_basename() {
        // memory_tool_ops.py:24-38.
        let workspace = workspace("/ws");
        assert_eq!(
            validate_memory_path("a.md", &workspace),
            Ok("/ws/memory/a.md".to_string())
        );
        assert_eq!(
            validate_memory_path("USER.md", &workspace),
            Ok("/ws/USER.md".to_string())
        );
        assert_eq!(
            validate_memory_path("MEMORY.md", &workspace),
            Ok("/ws/memory/MEMORY.md".to_string())
        );
        assert_eq!(
            validate_memory_path("2024-01-31.md", &workspace),
            Ok("/ws/memory/daily_memory/2024-01-31.md".to_string())
        );
        // A subdirectory is dropped: only the basename is kept (`:35`).
        assert_eq!(
            validate_memory_path("notes/2024-01-31.md", &workspace),
            Ok("/ws/memory/daily_memory/2024-01-31.md".to_string())
        );
        assert_eq!(
            validate_memory_path("notes/a.md", &workspace),
            Ok("/ws/memory/a.md".to_string())
        );
        // A trailing separator makes the basename empty, which is the plain
        // join (divergence 6).
        assert_eq!(
            validate_memory_path("notes/", &workspace),
            Ok("/ws/memory/".to_string())
        );
    }

    #[test]
    fn validate_memory_path_rejects_traversal_and_unresolvable_names() {
        // `:22` — `".."` anywhere, or a leading `/`.
        let workspace = workspace("/ws");
        for path in ["../a.md", "a/../b.md", "/etc/passwd", "a..md"] {
            assert_eq!(
                validate_memory_path(path, &workspace),
                Err("Invalid path: directory traversal not allowed".to_string()),
                "{path}"
            );
        }

        // No `memory` node: nothing but `USER.md` can resolve.
        let bare = StubWorkspace::new("/ws");
        assert_eq!(
            validate_memory_path("a.md", &bare),
            Err("Cannot resolve path: a.md".to_string())
        );
        // `MEMORY.md` needs both the node and the directory (`:29-30`).
        let without_index = StubWorkspace::default_schema("/ws");
        assert_eq!(
            validate_memory_path("MEMORY.md", &without_index),
            Err("Cannot resolve path: MEMORY.md".to_string())
        );
    }

    #[test]
    fn the_line_range_is_one_based_and_inclusive() {
        // memory_tool_ops.py:219-227.
        assert_eq!(line_range_to_fs_read(None, None), None);
        assert_eq!(line_range_to_fs_read(None, Some(5)), None);
        assert_eq!(line_range_to_fs_read(Some(3), Some(2)), Some((3, 4)));
        // "No limit" is `-1`: the operation reads it as nothing.
        assert_eq!(line_range_to_fs_read(Some(3), None), Some((3, -1)));
    }

    #[test]
    fn view_lines_slices_and_reports_the_end() {
        // memory_tool_ops.py:230-244.
        let lines = ["a", "b", "c"];
        assert_eq!(
            view_lines(&lines, None, None),
            ("a\nb\nc".into(), 3, 0, 3, false)
        );
        assert_eq!(
            view_lines(&lines, Some(2), Some(2)),
            ("b\nc".into(), 3, 1, 3, false)
        );
        assert_eq!(
            view_lines(&lines, Some(2), Some(1)),
            ("b".into(), 3, 1, 2, true)
        );
        assert_eq!(
            view_lines(&lines, Some(1), Some(2)),
            ("a\nb".into(), 3, 0, 2, true)
        );
        assert_eq!(
            view_lines(&lines, Some(2), None),
            ("b\nc".into(), 3, 1, 3, false)
        );
        // Past the end: an empty excerpt, with `end_idx` below `start_idx`.
        assert_eq!(
            view_lines(&lines, Some(9), None),
            (String::new(), 3, 8, 3, false)
        );
        assert_eq!(
            view_lines(&lines, Some(0), Some(2)),
            ("a\nb".into(), 3, 0, 2, true)
        );
    }

    #[tokio::test]
    async fn a_missing_workspace_answers_upstreams_payloads() {
        // `:100`, `:129`, `:171`, `:256`.
        assert_eq!(
            write_memory_with_context(None, "a.md", "x", false).await,
            json!({"success": false, "path": "a.md", "error": "Workspace not initialized"})
        );
        assert_eq!(
            edit_memory_with_context(None, "a.md", "x", "y").await,
            json!({"success": false, "path": "a.md", "error": "Workspace not initialized"})
        );
        assert_eq!(
            read_memory_with_context(None, "a.md", None, None).await,
            json!({"success": false, "path": "a.md", "content": "", "error": "Workspace not initialized"})
        );
        assert_eq!(
            memory_get_with_context(None, &MemoryManagerCache::new(), "a.md", None, None).await,
            json!({"path": "a.md", "text": "", "disabled": true, "error": "Workspace not initialized"})
        );
        assert_eq!(
            memory_search_with_context(None, &MemoryManagerCache::new(), "q", None, None).await,
            json!({"results": [], "disabled": true, "error": "Memory manager not available"})
        );
    }

    #[tokio::test]
    async fn write_read_and_edit_round_trip() {
        let temp = TempDir::new("memory_ops");
        let ctx = context(&temp);
        let file = temp.join("memory/a.md");
        let path = file.to_string_lossy().into_owned();

        // `prepend_newline=False` here (`:143`), so the create lands verbatim.
        let written = write_memory_with_context(Some(&ctx), "a.md", "hello", false).await;
        assert_eq!(written["success"], json!(true));
        assert_eq!(written["path"], json!(path));
        assert_eq!(written["fullPath"], json!(path));
        assert_eq!(written["appended"], json!(false));
        // `fileExisted` is `size > 0` — bytes written, not the file's state.
        assert_eq!(written["fileExisted"], json!(true));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello");

        // The append call carries `prepend_newline=append` (`:143`).
        let appended = write_memory_with_context(Some(&ctx), "a.md", "there", true).await;
        assert_eq!(appended["appended"], json!(true));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello\nthere");

        let read = read_memory_with_context(Some(&ctx), "a.md", None, None).await;
        assert_eq!(read["success"], json!(true));
        assert_eq!(read["content"], json!("hello\nthere"));
        assert_eq!(read["totalLines"], json!(2));
        assert_eq!(read["start_line"], json!(1));
        assert_eq!(read["end_line"], json!(2));
        assert_eq!(read["truncated"], json!(false));

        // The replacement is written verbatim, with no newline added (`:198`).
        let edited = edit_memory_with_context(Some(&ctx), "a.md", "hello", "hey").await;
        assert_eq!(edited["success"], json!(true));
        assert_eq!(edited["replaced"], json!("hello"));
        assert_eq!(edited["new_text"], json!("hey"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hey\nthere");
    }

    #[tokio::test]
    async fn read_memory_applies_the_range_twice() {
        // Divergence 5 — the operation slices with `line_range` and `view_lines`
        // slices again, so `offset > 1` answers a short or empty excerpt.
        let temp = TempDir::new("memory_read_twice");
        let ctx = context(&temp);
        temp.write("memory/a.md", "one\ntwo\nthree\n");

        let first = read_memory_with_context(Some(&ctx), "a.md", Some(1), Some(2)).await;
        assert_eq!(first["content"], json!("one\ntwo"));

        // The operation answers lines 2..=3 ("two\nthree\n"), and the view then
        // takes indices 1.. — the *second* and third rows, i.e. "three" and the
        // empty tail.
        let second = read_memory_with_context(Some(&ctx), "a.md", Some(2), Some(2)).await;
        assert_eq!(second["content"], json!("three\n"));
        assert_eq!(second["start_line"], json!(2));
        assert_eq!(second["end_line"], json!(3));

        // An offset with no limit asks the operation for `(offset, -1)`, which
        // it reads as nothing.
        let none = read_memory_with_context(Some(&ctx), "a.md", Some(2), None).await;
        assert_eq!(none["content"], json!(""));
        assert_eq!(none["totalLines"], json!(1));
    }

    #[tokio::test]
    async fn the_edit_errors_are_upstreams_two_messages() {
        // `:180-192` — "not found" before "appears N times".
        let temp = TempDir::new("memory_edit_errors");
        let ctx = context(&temp);
        temp.write("memory/a.md", "same\nsame\n");

        let missing = edit_memory_with_context(Some(&ctx), "a.md", "absent", "x").await;
        assert_eq!(missing["success"], json!(false));
        assert_eq!(
            missing["error"],
            json!("old_text not found in file. Use read_memory tool to check exact content.")
        );

        let repeated = edit_memory_with_context(Some(&ctx), "a.md", "same", "x").await;
        assert_eq!(repeated["success"], json!(false));
        assert_eq!(
            repeated["error"],
            json!("old_text appears 2 times in file. Be more specific.")
        );
        assert_eq!(
            std::fs::read_to_string(temp.join("memory/a.md")).unwrap(),
            "same\nsame\n"
        );
    }

    #[tokio::test]
    async fn search_cites_the_line_span() {
        let temp = TempDir::new("memory_search");
        temp.write("memory/a.md", "the alpha memory\n");
        let mut settings = crate::memory::lite::config::MemorySettings::default();
        settings.sync.watch = false;

        let cache = MemoryManagerCache::new();
        let mut ctx = context(&temp);
        ctx.settings = Some(settings);
        assert!(ctx.ensure_manager(&cache).await);

        let payload = memory_search_with_context(Some(&mut ctx), &cache, "alpha", None, None).await;
        assert_eq!(payload["disabled"], json!(false));
        let results = payload["results"].as_array().expect("results");
        assert!(!results.is_empty(), "{payload}");
        assert_eq!(results[0]["path"], json!("a.md"));
        // `citation` is `path#Lstart` or `path#Lstart-Lend`.
        let citation = results[0]["citation"].as_str().expect("citation");
        assert!(citation.starts_with("a.md#L"), "{citation}");

        ctx.manager.clone().expect("manager").close().await;
    }

    #[tokio::test]
    async fn get_reads_through_the_manager() {
        let temp = TempDir::new("memory_get");
        temp.write("memory/a.md", "one\ntwo\nthree\n");
        let mut settings = crate::memory::lite::config::MemorySettings::default();
        settings.sync.watch = false;

        let cache = MemoryManagerCache::new();
        let mut ctx = context(&temp);
        ctx.settings = Some(settings);

        let payload =
            memory_get_with_context(Some(&mut ctx), &cache, "a.md", Some(2), Some(1)).await;
        assert_eq!(payload["disabled"], json!(false));
        assert_eq!(payload["text"], json!("two"));
        assert_eq!(payload["totalLines"], json!(4));

        ctx.manager.clone().expect("manager").close().await;
    }
}
