//! `lite`'s internal utilities — the port of
//! `openjiuwen/core/memory/lite/internal.py`.
//!
//! The module is upstream's toolbox for the coding-memory engine: file
//! discovery under the workspace ([`list_memory_files`]), the file fingerprint
//! the index compares on every scan ([`build_file_entry`], [`hash_text`]), the
//! line-based chunker ([`chunk_markdown`]), and the small numeric/string
//! helpers the hybrid search is assembled from ([`split_query_tokens`],
//! [`build_fts_query`], [`bm25_rank_to_score`], [`cosine_similarity`]).
//!
//! Divergence 10 adds the port's own file I/O: upstream's tool layer called
//! `sys_operation.fs()`, which has no counterpart here (§7.3 — `lite` reads
//! and writes its files itself), so the three members of that operation the
//! tool layer used are mirrored next to `ensure_dir`.
//!
//! # Divergences (documented)
//!
//! 1. **`len(text)` counts code points, so [`estimate_tokens`] does too.**
//!    Python's `len(str)` is a character count; the naive `str::len()` is a
//!    byte count and would inflate every CJK line ~3×. The port uses
//!    `chars().count()`.
//! 2. **`hash_text` is FNV-1a-64, not `sha256[:16]`.** `sha2` is not a
//!    dependency of this crate; the port hashes with the same FNV-1a-64
//!    substitution `data_id_manager.rs` and `sql_message_store.rs` already use
//!    (the plan's §5.4 precedent). Both produce a stable 16-hex-character
//!    digest, so the field's shape — and therefore every `hash` comparison —
//!    is unchanged; the values are not interchangeable with upstream's.
//! 3. **`Dict[str, Any]` becomes a typed struct.** [`build_file_entry`] returns
//!    [`FileEntry`] rather than a dict; `#[serde(rename_all = "camelCase")]`
//!    keeps the upstream JSON keys (`absPath`, `mtimeMs`). Same reasoning as
//!    `config.rs` divergence 1.
//! 4. **[`chunk_markdown`] takes the typed chunking settings.**
//!    `settings.get("tokens", 256)` / `.get("overlap", 32)` become field reads
//!    whose defaults live in `ChunkingSettings::default()`.
//! 5. **`parse_embedding` answers `None` for a non-numeric element.**
//!    Upstream returns the list as-is (a `List[float]` by annotation only);
//!    the port converts to `f64` and declines rather than inventing a value.
//! 6. **`relpath` is lexical, absolute-to-absolute.** `os.path.relpath` is the
//!    stdlib helper the port has no analogue for; [`relpath`] does the same
//!    component-wise diff, which covers `build_file_entry`'s call (both paths
//!    come from the workspace). Windows drive/UNC spellings are not mirrored.
//! 7. **`ensure_dir` returns `io::Result`.** Upstream's `os.makedirs` raises
//!    `OSError`, which propagates to its caller; the port types that.
//! 8. **Directory listing errors are swallowed.** `os.listdir` raises, but
//!    upstream guards every listing with `os.path.isdir` first, so the only
//!    reachable failure is a race; the port skips the directory instead of
//!    failing the scan.
//! 9. **`\w+` is the `regex` crate's `\w`.** Both are Unicode-aware word runs;
//!    the crate's is `[\p{Alphabetic}\p{M}\p{Nd}\p{Pc}]` against Python's
//!    `[a-zA-Z0-9_]` plus Unicode word characters. The token *count* is capped
//!    at 10 by upstream and here alike.
//! 10. **The file-I/O mirrors live here.** `internal.py` has no I/O, but the
//!    port's `lite` does its own (§7.3, `manager.rs` divergence 4), so the
//!    three members of the local `sys_operation` filesystem the tool layer
//!    reached through `sys_op.fs()` — [`read_text_file`], [`write_text_file`],
//!    [`list_directory`] — are mirrored beside `ensure_dir`. They keep the
//!    operation's *semantics*, including its quirks: `line_range` answers
//!    nothing at all unless `0 < start <= end`; a write prepends a newline by
//!    default upstream (callers below pass what each call site implied); the
//!    write answers the number of bytes it wrote, not the file's size; and the
//!    `permissions="644"` default is not applied (the port leaves the umask in
//!    charge, as its other writes do). The same paragraph covers the three
//!    `os.path` primitives the tool layer's path validation reads —
//!    [`posix_basename`], [`posix_join`], [`posix_dirname`]: `os.path` is the
//!    `posixpath` stdlib module, whose edge cases (a trailing separator makes
//!    the basename empty; `dirname("/a")` is `""`) [`std::path`] does not
//!    reproduce, and a resolved path is written to disk, so they are mirrored
//!    literally rather than approximated.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::memory::lite::config::ChunkingSettings;
use crate::memory::lite::types::MemoryChunk;
use crate::memory::lite::workspace_view::WorkspaceView;

/// Python `estimate_tokens` (`internal.py:20`) — `len(text) // 4`, with `len`
/// counting characters (divergence 1).
pub fn estimate_tokens(text: &str) -> i64 {
    if text.is_empty() {
        return 0;
    }
    (text.chars().count() / 4) as i64
}

/// Python `ensure_dir` (`internal.py:28`) — `makedirs(exist_ok=True)` for a
/// non-empty path (divergence 7).
pub fn ensure_dir(path: &str) -> std::io::Result<()> {
    if !path.is_empty() {
        std::fs::create_dir_all(path)?;
    }
    Ok(())
}

/// Python `FsOperation.read_file` in text mode — the read the tool layer used
/// through `sys_operation` (divergence 10).
///
/// `line_range` is `(start, end)`, 1-based and inclusive, and the whole file is
/// answered when it is `None`. Upstream's `_read_line_range` yields nothing at
/// all when `start <= 0`, `end <= 0` or `start > end`, and the operation then
/// answers the empty string; lines keep their terminators
/// (`str.splitlines(True)` — the port splits on `'\n'`, as the rest of `lite`
/// does).
pub(crate) fn read_text_file(
    path: &str,
    line_range: Option<(i64, i64)>,
) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    let content = String::from_utf8_lossy(&bytes).into_owned();

    let Some((start, end)) = line_range else {
        return Ok(content);
    };
    if start <= 0 || end <= 0 || start > end {
        return Ok(String::new());
    }

    let mut selected = String::new();
    for (index, line) in content.split_inclusive('\n').enumerate() {
        let number = index as i64 + 1;
        if number > end {
            break;
        }
        if number >= start {
            selected.push_str(line);
        }
    }
    Ok(selected)
}

/// Python `FsOperation.write_file` in text mode — the write the tool layer used
/// through `sys_operation` (divergence 10).
///
/// Parent directories are created (`_resolve_path(create_parent=True)`), the
/// text gains a leading / trailing newline as asked, `append` picks between
/// appending and truncating, and the answer is the **number of bytes written**
/// (`WriteFileData.size`) rather than the file's size — the tool layer's
/// `file_existed` reads exactly that.
///
/// The call sites below pass upstream's *defaults* where the Python call site
/// omitted them, and those defaults are not what the names suggest:
/// `prepend_newline` defaults to `True` (so a created memory file starts with a
/// blank line) and `create_if_not_exist` to `True`.
pub(crate) fn write_text_file(
    path: &str,
    content: &str,
    prepend_newline: bool,
    append_newline: bool,
    append: bool,
    create_if_not_exist: bool,
) -> std::io::Result<usize> {
    let target = Path::new(path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    if target.is_dir() {
        return Err(std::io::Error::other(format!(
            "Target path is a directory: {path}"
        )));
    }
    if !create_if_not_exist && !target.exists() {
        return Err(std::io::Error::other(format!(
            "File does not exist: {path}"
        )));
    }

    let mut text = content.to_string();
    if prepend_newline {
        text.insert(0, '\n');
    }
    if append_newline {
        text.push('\n');
    }

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true);
    if append {
        options.append(true);
    } else {
        options.truncate(true);
    }
    options.open(target)?.write_all(text.as_bytes())?;
    Ok(text.len())
}

/// Python `FsOperation.list_files(path, recursive=False)` reduced to what the
/// coding tool's snapshot reads (divergence 10): one directory's
/// `(name, is_directory)` pairs, sorted by name. A path that is not a
/// directory is the `NotADirectoryError` upstream's `_list_items_internal_sync`
/// raises.
pub(crate) fn list_directory(dir: &str) -> std::io::Result<Vec<(String, bool)>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        entries.push((
            entry.file_name().to_string_lossy().into_owned(),
            entry.file_type()?.is_dir(),
        ));
    }
    entries.sort();
    Ok(entries)
}

/// `posixpath.basename` — `path[path.rfind("/") + 1:]` (divergence 10).
///
/// The tool layer's path validation splits the model-supplied path with
/// `os.path.basename` and dispatches on the result. [`std::path::Path`]'s
/// `file_name` is *not* the same function: it ignores a trailing separator
/// (`file_name("memory/")` is `Some("memory")`) where Python answers `""`, and
/// the empty answer is what routes `"memory/"` to the plain join — so the port
/// keeps Python's rule, which is one `rfind`.
pub(crate) fn posix_basename(path: &str) -> &str {
    match path.rfind('/') {
        Some(index) => &path[index + 1..],
        None => path,
    }
}

/// `posixpath.join` over the components, left to right (divergence 10).
///
/// An absolute component replaces everything before it, an empty accumulator is
/// just the component, and a separator is inserted unless the accumulator
/// already ends in one. Every call site here joins absolute directories with a
/// plain name or relative path, so the first rule only ever fires for `"/"`.
pub(crate) fn posix_join(parts: &[&str]) -> String {
    let mut joined = String::new();
    for part in parts {
        if part.starts_with('/') || joined.is_empty() {
            joined = (*part).to_string();
        } else if joined.ends_with('/') {
            joined.push_str(part);
        } else {
            joined.push('/');
            joined.push_str(part);
        }
    }
    joined
}

/// `posixpath.dirname` — everything before the last separator, `""` when there
/// is none (divergence 10).
///
/// `Path::parent` is not the same: it answers `Some("/")` for `"/a"` where
/// Python answers `""`, and drops trailing components rather than only the last
/// one.
pub(crate) fn posix_dirname(path: &str) -> &str {
    match path.rfind('/') {
        Some(index) => &path[..index],
        None => "",
    }
}

/// Python `list_memory_files` (`internal.py:33`) — every `.md` file the engine
/// indexes: the node directory's top level, the `daily_memory` subdirectory,
/// `USER.md`, then the extra paths. Answers a sorted, de-duplicated list.
pub fn list_memory_files(
    workspace: &dyn WorkspaceView,
    extra_paths: Option<&[String]>,
    node_name: &str,
) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let extra_paths = extra_paths.unwrap_or(&[]);

    // `if memory_dir and os.path.isdir(memory_dir):` — the original path is
    // kept for the extra-paths join even when it is not a directory.
    let memory_dir = workspace.node_path(node_name);
    if let Some(directory) = memory_dir.as_deref().filter(|path| path.is_dir()) {
        append_markdown_files(directory, &mut files);

        if let Some(daily_rel) = workspace.directory("daily_memory") {
            let daily_dir = directory.join(daily_rel);
            if daily_dir.is_dir() {
                append_markdown_files(&daily_dir, &mut files);
            }
        }
    }

    if let Some(user_md) = workspace.node_path("USER.md").filter(|path| path.is_file()) {
        files.push(user_md.to_string_lossy().into_owned());
    }

    for extra in extra_paths {
        let full_path = match memory_dir.as_deref() {
            Some(directory) => directory.join(extra),
            None => PathBuf::from(extra),
        };
        if full_path.is_file() && full_path.to_string_lossy().ends_with(".md") {
            files.push(full_path.to_string_lossy().into_owned());
        } else if full_path.is_dir() {
            append_markdown_files(&full_path, &mut files);
        }
    }

    files
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// One `os.listdir` pass filtered to `.md` files (`internal.py:55-60`, `:66-71`,
/// `:92-96`) — the order is the filesystem's, which `list_memory_files`'s final
/// sort makes irrelevant (divergence 8).
fn append_markdown_files(directory: &Path, files: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name.ends_with(".md") && path.is_file() {
            files.push(path.to_string_lossy().into_owned());
        }
    }
}

/// Python `build_file_entry` (`internal.py:102`) — the index entry for one
/// memory file: its path relative to the memory directory, absolute path,
/// content hash, mtime in milliseconds and size in bytes (divergence 3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// `path` — `os.path.relpath(abs_path, workspace_dir)`.
    pub path: String,
    /// `absPath`.
    pub abs_path: String,
    /// `hash` — [`hash_text`] of the decoded content (divergence 2).
    pub hash: String,
    /// `mtimeMs` — `int(st_mtime * 1000)`.
    pub mtime_ms: i64,
    /// `size` — `st_size`.
    pub size: i64,
}

/// Python `build_file_entry` (`internal.py:102`) — reads the file with
/// upstream's `errors="replace"` decoding and returns its [`FileEntry`].
pub fn build_file_entry(abs_path: &str, workspace_dir: &str) -> std::io::Result<FileEntry> {
    let metadata = std::fs::metadata(abs_path)?;

    // `open(..., errors="replace")` — invalid UTF-8 becomes U+FFFD rather than
    // an error.
    let content = String::from_utf8_lossy(&std::fs::read(abs_path)?).into_owned();

    let mtime_ms = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0);

    Ok(FileEntry {
        path: relpath(Path::new(abs_path), Path::new(workspace_dir)),
        abs_path: abs_path.to_string(),
        hash: hash_text(&content),
        mtime_ms,
        size: metadata.len() as i64,
    })
}

/// Python `chunk_markdown` (`internal.py:118`) — split markdown into chunks of
/// `tokens` target size with `overlap` tokens of tail carried into the next
/// chunk, tracking the 1-based line span of each (divergence 4).
pub fn chunk_markdown(content: &str, settings: &ChunkingSettings) -> Vec<MemoryChunk> {
    let target_tokens = settings.tokens;
    let overlap = settings.overlap;

    let lines: Vec<&str> = content.split('\n').collect();
    let mut chunks: Vec<MemoryChunk> = Vec::new();
    let mut current_chunk: Vec<String> = Vec::new();
    let mut current_tokens: i64 = 0;
    let mut start_line: usize = 1;

    for (index, line) in lines.iter().enumerate() {
        let line_number = index + 1;
        let line_tokens = estimate_tokens(line);

        if current_tokens + line_tokens > target_tokens && !current_chunk.is_empty() {
            chunks.push(MemoryChunk {
                text: current_chunk.join("\n"),
                start_line,
                end_line: line_number - 1,
            });

            // Walk the tail backwards, keeping whole lines while they fit the
            // overlap budget, then restore them in file order.
            let mut overlap_lines: Vec<String> = Vec::new();
            let mut overlap_tokens: i64 = 0;
            for previous in current_chunk.iter().rev() {
                let tokens = estimate_tokens(previous);
                if overlap_tokens + tokens > overlap {
                    break;
                }
                overlap_lines.insert(0, previous.clone());
                overlap_tokens += tokens;
            }

            current_chunk = overlap_lines;
            current_tokens = overlap_tokens;
            start_line = line_number - current_chunk.len();
        }

        current_chunk.push((*line).to_string());
        current_tokens += line_tokens;
    }

    if !current_chunk.is_empty() {
        chunks.push(MemoryChunk {
            text: current_chunk.join("\n"),
            start_line,
            end_line: lines.len(),
        });
    }

    chunks
}

/// Python `hash_text` (`internal.py:172`) — the 16-hex-character content
/// digest (divergence 2).
pub fn hash_text(text: &str) -> String {
    format!("{:016x}", fnv1a_64(text.as_bytes()))
}

/// FNV-1a, 64-bit — the deterministic stand-in for `hashlib.sha256`
/// (divergence 2), matching `sql_message_store.rs`'s substitution.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Python `parse_embedding` (`internal.py:177`) — pull the vector out of the
/// shapes an embedding API answers with: a bare list, `{"embedding": [...]}`,
/// or `{"data": [{"embedding": [...]}]}` (divergence 5).
pub fn parse_embedding(data: &serde_json::Value) -> Option<Vec<f64>> {
    if let Some(items) = data.as_array() {
        return items.iter().map(serde_json::Value::as_f64).collect();
    }
    if let Some(object) = data.as_object() {
        if let Some(inner) = object.get("embedding") {
            return parse_embedding(inner);
        }
        if let Some(first) = object
            .get("data")
            .and_then(serde_json::Value::as_array)?
            .first()
        {
            if first.get("embedding").is_some() {
                return parse_embedding(&first["embedding"]);
            }
        }
    }
    None
}

/// Python `split_query_tokens` (`internal.py:189`) — the first 10 word runs of
/// the query, split by the 3-character threshold: shorter ones cannot match the
/// trigram FTS index and are handled by the caller's LIKE fallback.
pub fn split_query_tokens(query: &str) -> (Vec<String>, Vec<String>) {
    let cleaned = query.trim();
    if cleaned.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let mut long_tokens: Vec<String> = Vec::new();
    let mut short_tokens: Vec<String> = Vec::new();
    for token in word_regex().find_iter(cleaned).take(10).map(|m| m.as_str()) {
        // `len(t) < 3` is a character count (divergence 1).
        if token.chars().count() < 3 {
            short_tokens.push(token.to_string());
        } else {
            long_tokens.push(token.to_string());
        }
    }
    (long_tokens, short_tokens)
}

/// Python `build_fts_query` (`internal.py:207`) — the FTS5 `MATCH` expression
/// built from the long tokens only, `""` when there are none.
pub fn build_fts_query(query: &str) -> String {
    let (long_tokens, _) = split_query_tokens(query);
    if long_tokens.is_empty() {
        return String::new();
    }
    long_tokens
        .iter()
        .map(|token| format!("\"{token}\""))
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// Python `bm25_rank_to_score` (`internal.py:219`) — a 0-1 similarity from an
/// FTS5 `bm25()` rank.
pub fn bm25_rank_to_score(rank: f64) -> f64 {
    if rank >= 0.0 {
        1.0 / (1.0 + rank)
    } else {
        1.0 / (1.0 - rank)
    }
}

/// Python `is_memory_path` (`internal.py:225`) — a `.md` file, whatever
/// separator the path arrived with.
pub fn is_memory_path(rel_path: &str) -> bool {
    rel_path.replace('\\', "/").ends_with(".md")
}

/// Python `normalize_extra_memory_paths` (`internal.py:236`) — absolute extra
/// paths pass through, relative ones resolve against the memory directory.
pub fn normalize_extra_memory_paths(paths: Option<&[String]>, workspace_dir: &str) -> Vec<String> {
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return Vec::new();
    };
    paths
        .iter()
        .map(|path| {
            if Path::new(path).is_absolute() {
                path.clone()
            } else {
                Path::new(workspace_dir)
                    .join(path)
                    .to_string_lossy()
                    .into_owned()
            }
        })
        .collect()
}

/// Python `cosine_similarity` (`internal.py:251`) — `0.0` for mismatched
/// lengths and for a zero-length vector, so a degenerate pair never ranks.
pub fn cosine_similarity(vec1: &[f64], vec2: &[f64]) -> f64 {
    if vec1.len() != vec2.len() {
        return 0.0;
    }

    let dot: f64 = vec1.iter().zip(vec2).map(|(a, b)| a * b).sum();
    let norm1 = vec1.iter().map(|a| a * a).sum::<f64>().sqrt();
    let norm2 = vec2.iter().map(|b| b * b).sum::<f64>().sqrt();

    if norm1 < 1e-10 || norm2 < 1e-10 {
        return 0.0;
    }

    dot / (norm1 * norm2)
}

/// Python `os.path.relpath` as `build_file_entry` uses it (divergence 6).
pub fn relpath(path: &Path, base: &Path) -> String {
    let path_components: Vec<_> = path.components().collect();
    let base_components: Vec<_> = base.components().collect();
    let common = path_components
        .iter()
        .zip(base_components.iter())
        .take_while(|(left, right)| left == right)
        .count();

    let mut parts: Vec<String> = vec!["..".to_string(); base_components.len() - common];
    parts.extend(
        path_components[common..]
            .iter()
            .map(|component| component.as_os_str().to_string_lossy().into_owned()),
    );

    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

/// `re.findall(r"\w+", cleaned)` (`internal.py:196`, divergence 9).
fn word_regex() -> &'static Regex {
    static WORD: OnceLock<Regex> = OnceLock::new();
    WORD.get_or_init(|| Regex::new(r"\w+").expect("the word pattern is valid"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::lite::testing::{forward_slashes, StubWorkspace, TempDir};
    use serde_json::json;

    #[test]
    fn estimate_tokens_counts_characters_not_bytes() {
        // internal.py:20-25 — `len(text) // 4` (divergence 1).
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abc"), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcdefgh"), 2);
        // Four CJK characters are 12 bytes but 4 characters.
        assert_eq!(estimate_tokens("用户记忆"), 1);
    }

    #[test]
    fn a_small_document_is_one_chunk() {
        // internal.py:135-145 — the loop never crosses the target, so the
        // trailing append emits the whole file.
        let settings = ChunkingSettings {
            tokens: 256,
            overlap: 32,
        };
        let chunks = chunk_markdown("line one\nline two\nline three", &settings);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, 3);
        assert_eq!(chunks[0].text, "line one\nline two\nline three");
    }

    #[test]
    fn empty_content_is_one_empty_chunk() {
        // internal.py:124,143 — `"".split("\n")` is `[""]`, one empty line, and
        // `if current_chunk:` is true for a one-element list, so even an empty
        // file yields a chunk. Nothing downstream special-cases it.
        let settings = ChunkingSettings::default();
        let chunks = chunk_markdown("", &settings);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].text, "");
        assert_eq!((chunks[0].start_line, chunks[0].end_line), (1, 1));

        let chunks = chunk_markdown("\n", &settings);
        assert_eq!(chunks.len(), 1);
        assert_eq!((chunks[0].start_line, chunks[0].end_line), (1, 2));
    }

    #[test]
    fn crossing_the_target_splits_with_an_overlapping_tail() {
        // internal.py:129-141. Each line is 8 characters = 2 tokens; a 2-token
        // target with a 2-token overlap splits on every line, carrying the
        // previous line into the next chunk.
        let settings = ChunkingSettings {
            tokens: 2,
            overlap: 2,
        };
        let chunks = chunk_markdown("aaaaaaaa\naaaaaaaa\naaaaaaaa", &settings);
        assert_eq!(chunks.len(), 3);
        assert_eq!((chunks[0].start_line, chunks[0].end_line), (1, 1));
        assert_eq!(chunks[0].text, "aaaaaaaa");
        assert_eq!((chunks[1].start_line, chunks[1].end_line), (1, 2));
        assert_eq!(chunks[1].text, "aaaaaaaa\naaaaaaaa");
        // The tail line was re-emitted, so the third chunk starts at line 2.
        assert_eq!((chunks[2].start_line, chunks[2].end_line), (2, 3));
        assert_eq!(chunks[2].text, "aaaaaaaa\naaaaaaaa");
    }

    #[test]
    fn a_line_larger_than_the_target_still_advances() {
        // The split only fires on a non-empty chunk, so an oversized line can
        // never spin the loop (internal.py:129).
        let settings = ChunkingSettings {
            tokens: 1,
            overlap: 0,
        };
        let chunks = chunk_markdown("aaaaaaaaaaaa\nbbbb", &settings);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].text, "aaaaaaaaaaaa");
        assert_eq!(chunks[1].text, "bbbb");
    }

    #[test]
    fn hash_text_is_a_stable_sixteen_character_digest() {
        // internal.py:172-174 — `sha256(...).hexdigest()[:16]` (divergence 2).
        let digest = hash_text("some memory content");
        assert_eq!(digest.len(), 16);
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit()), "{digest}");
        assert_eq!(digest, hash_text("some memory content"));
        assert_ne!(digest, hash_text("some other content"));
        // The FNV-1a reference vectors (`data_id_manager.rs`'s fixture).
        assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash_text(""), "cbf29ce484222325");
        assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn parse_embedding_accepts_every_response_shape() {
        // internal.py:177-187.
        assert_eq!(
            parse_embedding(&json!([0.5, 1.0])),
            Some(vec![0.5, 1.0]),
            "a bare list"
        );
        assert_eq!(
            parse_embedding(&json!({"embedding": [0.5, 1.0]})),
            Some(vec![0.5, 1.0]),
            "an object with `embedding`"
        );
        assert_eq!(
            parse_embedding(&json!({"data": [{"embedding": [0.5, 1.0]}]})),
            Some(vec![0.5, 1.0]),
            "an OpenAI-style response"
        );
        assert_eq!(parse_embedding(&json!({"data": []})), None);
        assert_eq!(parse_embedding(&json!({"data": [{"index": 0}]})), None);
        assert_eq!(parse_embedding(&json!("nope")), None);
        assert_eq!(parse_embedding(&json!(["x", 1.0])), None, "divergence 5");
    }

    #[test]
    fn query_tokens_split_at_three_characters_and_cap_at_ten() {
        // internal.py:189-204 — `tokens[:10]`, `len(t) < 3`.
        assert_eq!(split_query_tokens("  "), (Vec::new(), Vec::new()));

        let (long_tokens, short_tokens) = split_query_tokens("how do I fix the bug");
        assert_eq!(
            long_tokens,
            vec![
                "how".to_string(),
                "fix".to_string(),
                "the".to_string(),
                "bug".to_string()
            ]
        );
        assert_eq!(short_tokens, vec!["do".to_string(), "I".to_string()]);

        // Only the first ten word runs are considered.
        let (long_tokens, short_tokens) = split_query_tokens("a1 b2 c3 d4 e5 f6 g7 h8 i9 j10 k11");
        assert_eq!(long_tokens, vec!["j10".to_string()], "the 10th token");
        assert_eq!(
            short_tokens,
            vec!["a1", "b2", "c3", "d4", "e5", "f6", "g7", "h8", "i9"]
        );
    }

    #[test]
    fn the_fts_query_quotes_each_long_token() {
        // internal.py:207-217 — `" OR ".join(f'"{t}"')`, "" when long is empty.
        assert_eq!(
            build_fts_query("how do I fix the bug"),
            "\"how\" OR \"fix\" OR \"the\" OR \"bug\""
        );
        assert_eq!(build_fts_query("do I"), "");
        assert_eq!(build_fts_query(""), "");
    }

    #[test]
    fn bm25_ranks_map_to_a_zero_one_score() {
        // internal.py:219-223 — both arms, including the negative rank FTS5
        // returns for a better-than-average match.
        assert_eq!(bm25_rank_to_score(0.0), 1.0);
        assert_eq!(bm25_rank_to_score(1.0), 0.5);
        assert_eq!(bm25_rank_to_score(-1.0), 0.5);
        assert_eq!(bm25_rank_to_score(3.0), 0.25);
        assert_eq!(bm25_rank_to_score(-3.0), 0.25);
    }

    #[test]
    fn memory_paths_are_markdown_whatever_the_separator() {
        // internal.py:225-233.
        assert!(is_memory_path("a.md"));
        assert!(is_memory_path("dir\\a.md"));
        assert!(is_memory_path("dir/a.md"));
        assert!(!is_memory_path("a.txt"));
        assert!(!is_memory_path("md"));
    }

    #[test]
    fn extra_paths_resolve_against_the_memory_directory() {
        // internal.py:236-249 — `os.path.isabs` decides.
        assert_eq!(
            normalize_extra_memory_paths(None, "/ws/memory"),
            Vec::<String>::new()
        );
        assert_eq!(
            normalize_extra_memory_paths(Some(&[]), "/ws/memory"),
            Vec::<String>::new()
        );

        let paths = vec!["notes.md".to_string(), "/abs/notes.md".to_string()];
        let resolved: Vec<String> = normalize_extra_memory_paths(Some(&paths), "/ws/memory")
            .into_iter()
            .map(|path| forward_slashes(&path))
            .collect();
        assert_eq!(
            resolved,
            vec![
                "/ws/memory/notes.md".to_string(),
                "/abs/notes.md".to_string()
            ]
        );
    }

    #[test]
    fn cosine_similarity_covers_its_degenerate_cases() {
        // internal.py:251-263.
        assert_eq!(
            cosine_similarity(&[1.0, 0.0], &[1.0, 0.0, 0.0]),
            0.0,
            "lengths"
        );
        assert_eq!(
            cosine_similarity(&[0.0, 0.0], &[1.0, 1.0]),
            0.0,
            "zero norm"
        );
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[1.0, 0.0]), 1.0);
        assert_eq!(
            cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]),
            0.0,
            "orthogonal"
        );
        assert!((cosine_similarity(&[1.0, 1.0], &[1.0, 1.0]) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn relpath_walks_up_to_the_common_root() {
        // divergence 6 — absolute to absolute, the only shape
        // `build_file_entry` sees.
        assert_eq!(
            relpath(Path::new("/ws/memory/a.md"), Path::new("/ws/memory")),
            "a.md"
        );
        assert_eq!(
            relpath(Path::new("/ws/memory"), Path::new("/ws/memory")),
            "."
        );
        assert_eq!(
            relpath(Path::new("/ws/b.md"), Path::new("/ws/memory")),
            "../b.md"
        );
        assert_eq!(
            relpath(Path::new("/a/b/c"), Path::new("/x/y")),
            "../../a/b/c"
        );
    }

    #[test]
    fn build_file_entry_reads_the_metadata_and_the_content() {
        // internal.py:102-115 — path/absPath/hash/mtimeMs/size.
        let temp = TempDir::new("lite_file_entry");
        temp.write("memory/a.md", "some memory content");
        let abs_path = temp.join("memory/a.md");
        let entry = build_file_entry(
            &abs_path.to_string_lossy(),
            &temp.join("memory").to_string_lossy(),
        )
        .expect("entry");

        assert_eq!(entry.path, "a.md");
        assert_eq!(entry.abs_path, abs_path.to_string_lossy());
        assert_eq!(entry.hash, hash_text("some memory content"));
        assert_eq!(entry.size, 19);
        assert!(entry.mtime_ms > 0);
    }

    #[test]
    fn build_file_entry_replaces_invalid_utf8() {
        // internal.py:106 — `errors="replace"`.
        let temp = TempDir::new("lite_invalid_utf8");
        std::fs::write(temp.join("a.md"), [0x41, 0xff, 0x42]).expect("write");
        let entry = build_file_entry(
            &temp.join("a.md").to_string_lossy(),
            &temp.path().to_string_lossy(),
        )
        .expect("entry");
        // The replacement character is where the invalid byte was, and the
        // hash is over the replaced text.
        assert_eq!(entry.hash, hash_text("A\u{fffd}B"));
        assert_eq!(entry.size, 3);
    }

    #[test]
    fn the_file_entry_json_uses_the_upstream_keys() {
        // Divergence 3 — `absPath` / `mtimeMs`, and the rest unchanged.
        let entry = FileEntry {
            path: "a.md".to_string(),
            abs_path: "/ws/memory/a.md".to_string(),
            hash: "0123456789abcdef".to_string(),
            mtime_ms: 1,
            size: 2,
        };
        assert_eq!(
            serde_json::to_value(&entry).unwrap(),
            json!({
                "path": "a.md",
                "absPath": "/ws/memory/a.md",
                "hash": "0123456789abcdef",
                "mtimeMs": 1,
                "size": 2,
            })
        );
    }

    #[test]
    fn listing_walks_the_node_the_daily_directory_and_user_md() {
        // internal.py:51-85 — `memory/**`, `memory/daily_memory/**`, `USER.md`.
        let temp = TempDir::new("lite_list");
        temp.write("memory/a.md", "a");
        temp.write("memory/skip.txt", "not markdown");
        temp.write("memory/daily_memory/2026-10-05.md", "daily");
        temp.write("memory/nested/deep.md", "not top level");
        temp.write("USER.md", "user");
        temp.write("memory/notes/b.md", "extra dir");

        let workspace = StubWorkspace::default_schema(temp.path());

        // `list_memory_files` spells separators natively (`read_dir` does);
        // the comparison is about the shape, so both sides are normalized.
        let listed = |extra: Option<&[String]>| -> Vec<String> {
            list_memory_files(&workspace, extra, "memory")
                .into_iter()
                .map(|path| forward_slashes(&path))
                .collect()
        };
        let joined = |relative: &str| forward_slashes(&temp.join(relative).to_string_lossy());

        assert_eq!(
            listed(None),
            vec![
                joined("USER.md"),
                joined("memory/a.md"),
                joined("memory/daily_memory/2026-10-05.md"),
            ],
            "sorted, deduplicated, no nested files"
        );

        // Extras resolve against the memory directory (`:87-90`).
        let extra = vec!["notes".to_string(), "a.md".to_string()];
        assert_eq!(
            listed(Some(&extra)),
            vec![
                joined("USER.md"),
                joined("memory/a.md"),
                joined("memory/daily_memory/2026-10-05.md"),
                joined("memory/notes/b.md"),
            ],
            "the extra directory is walked, the duplicate file is set-de-duplicated"
        );
    }

    #[test]
    fn listing_tolerates_an_absent_workspace_layout() {
        // internal.py:52 — `if memory_dir and os.path.isdir(memory_dir)`; and
        // the extra path joins against nothing when the node is missing.
        let temp = TempDir::new("lite_list_empty");
        let workspace = StubWorkspace::new(temp.path());
        assert_eq!(
            list_memory_files(&workspace, None, "memory"),
            Vec::<String>::new()
        );

        let extra = vec!["nowhere.md".to_string()];
        assert_eq!(
            list_memory_files(&workspace, Some(&extra), "memory"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn read_text_file_slices_the_line_range_like_the_local_operation() {
        // divergence 10 — `_read_line_range`: 1-based, inclusive, terminators
        // kept, and *nothing* when `start <= 0`, `end <= 0` or `start > end`.
        let temp = TempDir::new("lite_read_text");
        temp.write("a.md", "one\ntwo\nthree\n");
        let path = temp.join("a.md").to_string_lossy().into_owned();

        assert_eq!(read_text_file(&path, None).unwrap(), "one\ntwo\nthree\n");
        assert_eq!(read_text_file(&path, Some((2, 3))).unwrap(), "two\nthree\n");
        assert_eq!(read_text_file(&path, Some((1, 1))).unwrap(), "one\n");
        assert_eq!(read_text_file(&path, Some((3, 9))).unwrap(), "three\n");
        // `end = -1` is what `read_memory`'s helper passes for "through EOF";
        // the operation answers nothing for it.
        assert_eq!(read_text_file(&path, Some((2, -1))).unwrap(), "");
        assert_eq!(read_text_file(&path, Some((0, 2))).unwrap(), "");
        assert_eq!(read_text_file(&path, Some((3, 2))).unwrap(), "");

        assert!(read_text_file(&temp.join("missing.md").to_string_lossy(), None).is_err());
    }

    #[test]
    fn write_text_file_mirrors_the_flags_and_answers_the_byte_count() {
        // divergence 10 — `prepend_newline` first, `append_newline` last, and
        // the answer is `WriteFileData.size`, the length written.
        let temp = TempDir::new("lite_write_text");
        let path = temp.join("nested/a.md").to_string_lossy().into_owned();

        // The coding write's create call site: prepend — upstream's default —
        // and the parent directory is created on the way.
        assert_eq!(
            write_text_file(&path, "body", true, false, false, true).unwrap(),
            5
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "\nbody");

        // The append call site: `"\n\n" + body`, appended.
        assert_eq!(
            write_text_file(&path, "\n\nmore", true, false, true, true).unwrap(),
            7
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "\nbody\n\n\nmore");

        // The overwrite call site: verbatim.
        assert_eq!(
            write_text_file(&path, "again", false, false, false, true).unwrap(),
            5
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "again");

        // `create_if_not_exist=False` on a missing file is an error, not a
        // create.
        let missing = temp.join("missing.md").to_string_lossy().into_owned();
        assert!(write_text_file(&missing, "x", true, false, false, false).is_err());
        assert!(!temp.join("missing.md").exists());
    }

    #[test]
    fn write_text_file_reports_a_zero_size_for_empty_content() {
        // The tool layer's `file_existed` is `size > 0` — a claim about the
        // content, not about the file.
        let temp = TempDir::new("lite_write_empty");
        let path = temp.join("a.md").to_string_lossy().into_owned();

        assert_eq!(
            write_text_file(&path, "", false, false, false, true).unwrap(),
            0
        );
        assert_eq!(
            write_text_file(&path, "", true, false, true, true).unwrap(),
            1
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "\n");
    }

    #[test]
    fn list_directory_answers_names_and_kind_or_an_error() {
        // divergence 10 — one level, sorted, directories included.
        let temp = TempDir::new("lite_list_dir");
        temp.write("d/b.md", "b");
        std::fs::create_dir_all(temp.join("d/sub")).unwrap();

        assert_eq!(
            list_directory(&temp.join("d").to_string_lossy()).unwrap(),
            vec![("b.md".to_string(), false), ("sub".to_string(), true)]
        );
        assert!(list_directory(&temp.join("missing").to_string_lossy()).is_err());
        assert!(list_directory(&temp.join("d/b.md").to_string_lossy()).is_err());
    }

    #[test]
    fn the_posix_helpers_keep_pythons_edge_cases() {
        // divergence 10 — `posixpath.basename` is one `rfind`, so a trailing
        // separator leaves an empty basename (which `Path::file_name` would
        // silently repair).
        assert_eq!(posix_basename("a/b.md"), "b.md");
        assert_eq!(posix_basename("b.md"), "b.md");
        assert_eq!(posix_basename("memory/"), "");
        assert_eq!(posix_basename("/"), "");
        assert_eq!(posix_basename(""), "");

        // `posixpath.dirname` answers "" rather than "/" for a top-level name.
        assert_eq!(posix_dirname("/ws/memory/a.md"), "/ws/memory");
        assert_eq!(posix_dirname("/a"), "");
        assert_eq!(posix_dirname("a.md"), "");

        // `posixpath.join`: the separator is only inserted when needed, and an
        // absolute component replaces the accumulator.
        assert_eq!(posix_join(&["/ws/memory", "a.md"]), "/ws/memory/a.md");
        assert_eq!(posix_join(&["/ws/memory", "", "a.md"]), "/ws/memory/a.md");
        assert_eq!(posix_join(&["", "a.md"]), "a.md");
        assert_eq!(posix_join(&["/ws", "/abs.md"]), "/abs.md");
        assert_eq!(posix_join(&["/ws/", "a.md"]), "/ws/a.md");
    }
}
