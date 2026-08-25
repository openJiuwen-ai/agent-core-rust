//! Skill management: local `Skill` registry + GitHub remote skill loader.
//!
//! Mirrors Java `com.openjiuwen.core.singleagent.skills` (6 classes):
//! - `Skill` — a skill's name/description/directory/mtime.
//! - `GitHubTree` — GitHub repo/tree reference (owner/name/ref/directory).
//! - `GitHubError` — runtime exception for GitHub API failures.
//! - `SkillManager` — register/refresh/query local skills, with a manual
//!   YAML front-matter parser for `SKILL.md` description extraction.
//! - `RemoteSkillUtil` — download/list skills from the GitHub API.
//! - `SkillUtil` — high-level facade combining the two.
//!
//! # Divergence from Java
//! - `SkillManager`/`RemoteSkillUtil` use `std::fs` for local `SKILL.md`
//!   files (java `Files.readString`) and `reqwest` for GitHub HTTP
//!   (java `HttpURLConnection`). `RemoteSkillUtil` methods are `async`
//!   because `reqwest` is async.
//! - `SkillManager` order model: `HashMap<String,Skill>` + a separate
//!   `Vec<String> skill_order` (matches java's `LinkedHashMap` +
//!   `skill_order` dual structure; no `indexmap` dep needed).
//! - `GitHubError extends RuntimeException` → `GitHubError` thiserror newtype
//!   + `From<&GitHubError> for BaseError` bridge.
//! - `SkillUtil.registerSkills(Object skillPath, BaseAgent agent)` — the java
//!   body only unwraps `skillPath` (`String`/`List`) and ignores `agent`. The
//!   Rust port accepts a `&serde_json::Value` path holder (string or array of
//!   strings) and drops the unused `agent` param (the agent isn't available
//!   until Step 2, and java never reads it). Documented.
//! - Java `Loggers.AGENT` → the `log` crate (`log::warn!`/`log::info!`/
//!   `log::debug!`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::common::exception::{build_error, BaseError, StatusCode};

// ---------------------------------------------------------------------------
// Skill
// ---------------------------------------------------------------------------

/// A registered skill with its metadata.
///
/// Java `com.openjiuwen.core.singleagent.skills.Skill` (`@Data @Builder`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Skill {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub directory: String,
    /// Mirrors java `updateAt` (`@Builder.Default = 0L`); unix epoch millis.
    #[serde(default)]
    pub update_at: i64,
}

impl Skill {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        directory: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            directory: directory.into(),
            update_at: 0,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn directory(&self) -> &str {
        &self.directory
    }
    pub fn update_at(&self) -> i64 {
        self.update_at
    }
    pub fn set_update_at(&mut self, mtime: i64) {
        self.update_at = mtime;
    }
}

impl std::fmt::Display for Skill {
    /// Mirrors java `toString()`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Skill: {}\nDescription: {}\nDirectory: {}",
            self.name, self.description, self.directory
        )
    }
}

impl Skill {
    /// Compact representation matching java `toRepr()` (description truncated
    /// to 30 chars).
    pub fn to_repr(&self) -> String {
        let desc = if self.description.len() > 30 {
            format!("{}...", &self.description[..30])
        } else {
            self.description.clone()
        };
        format!(
            "[Skill: {} / Description: {} / Directory: {}]",
            self.name, desc, self.directory
        )
    }
}

// ---------------------------------------------------------------------------
// GitHubTree
// ---------------------------------------------------------------------------

/// GitHub directory tree reference.
///
/// Java `com.openjiuwen.core.singleagent.skills.GitHubTree`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GitHubTree {
    pub repo_owner: String,
    pub repo_name: String,
    #[serde(default = "default_tree_ref")]
    pub tree_ref: String,
    #[serde(default)]
    pub directory: String,
}

fn default_tree_ref() -> String {
    "HEAD".to_string()
}

impl GitHubTree {
    pub fn new(repo_owner: impl Into<String>, repo_name: impl Into<String>) -> Self {
        Self {
            repo_owner: repo_owner.into(),
            repo_name: repo_name.into(),
            tree_ref: "HEAD".to_string(),
            directory: String::new(),
        }
    }

    pub fn with_ref_and_dir(
        repo_owner: impl Into<String>,
        repo_name: impl Into<String>,
        tree_ref: impl Into<String>,
        directory: impl Into<String>,
    ) -> Self {
        Self {
            repo_owner: repo_owner.into(),
            repo_name: repo_name.into(),
            tree_ref: tree_ref.into(),
            directory: directory.into(),
        }
    }

    pub fn repo_owner(&self) -> &str {
        &self.repo_owner
    }
    pub fn repo_name(&self) -> &str {
        &self.repo_name
    }
    pub fn tree_ref(&self) -> &str {
        &self.tree_ref
    }
    pub fn directory(&self) -> &str {
        &self.directory
    }
    pub fn set_tree_ref(&mut self, tree_ref: impl Into<String>) {
        self.tree_ref = tree_ref.into();
    }
    pub fn set_directory(&mut self, directory: impl Into<String>) {
        self.directory = directory.into();
    }

    /// Shallow copy (java `copy()`).
    pub fn copy(&self) -> Self {
        self.clone()
    }
}

// ---------------------------------------------------------------------------
// GitHubError
// ---------------------------------------------------------------------------

/// Exception thrown when GitHub API operations fail.
///
/// Java `com.openjiuwen.core.singleagent.skills.GitHubError extends
/// RuntimeException`.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct GitHubError {
    message: String,
    #[source]
    source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl GitHubError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    pub fn with_cause(
        message: impl Into<String>,
        cause: Box<dyn std::error::Error + Send + Sync>,
    ) -> Self {
        Self {
            message: message.into(),
            source: Some(cause),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl From<&GitHubError> for BaseError {
    /// Bridge to `BaseError` (parity with how java runtime exceptions surface
    /// through the agent's `Result` boundary).
    fn from(err: &GitHubError) -> Self {
        build_error(StatusCode::AgentToolExecutionError, err.message.clone())
    }
}

// ---------------------------------------------------------------------------
// SkillManager
// ---------------------------------------------------------------------------

/// Manages skill registration and retrieval.
///
/// Java `com.openjiuwen.core.singleagent.skills.SkillManager`. Maintains a
/// registry of skills loaded from `SKILL.md` files, with incremental refresh
/// (mtime-based change detection + stale-skill removal).
pub struct SkillManager {
    registry: HashMap<String, Skill>,
    update_at_cache: HashMap<String, i64>,
    skill_order: Vec<String>,
    sys_operation_id: String,
    description: String,
}

impl SkillManager {
    /// Create a manager (java 1-arg ctor with `sysOperationId`).
    pub fn new(sys_operation_id: impl Into<String>) -> Self {
        Self {
            registry: HashMap::new(),
            update_at_cache: HashMap::new(),
            skill_order: Vec::new(),
            sys_operation_id: sys_operation_id.into(),
            description: String::new(),
        }
    }

    pub fn set_sys_operation_id(&mut self, sys_operation_id: impl Into<String>) {
        self.sys_operation_id = sys_operation_id.into();
    }
    pub fn sys_operation_id(&self) -> &str {
        &self.sys_operation_id
    }

    /// Register skill(s) from a path string (java `register(String, sessionId,
    /// overwrite)`). `session_id`/`overwrite` are unused here because the
    /// java body only calls `registerRoot`, which reads the local FS
    /// directly (not sysop); `overwrite` raises on duplicates.
    pub fn register(&mut self, skill_path: &str, _session_id: Option<&str>, overwrite: bool) {
        if skill_path.is_empty() {
            return;
        }
        if let Err(e) = self.register_root(Path::new(skill_path), overwrite) {
            log::warn!("Failed to register skill from path: {} - {}", skill_path, e);
        }
    }

    /// Register skill(s) from a `Path` (java `register(Path, sessionId,
    /// overwrite)`).
    pub fn register_path(&mut self, skill_path: &Path, session_id: Option<&str>, overwrite: bool) {
        let s = skill_path.to_string_lossy().to_string();
        self.register(&s, session_id, overwrite);
    }

    /// Register skills from a list of path strings (java `register(List<String>,
    /// sessionId, overwrite)`).
    pub fn register_list(
        &mut self,
        skill_paths: &[String],
        session_id: Option<&str>,
        overwrite: bool,
    ) {
        for path in skill_paths {
            self.register(path, session_id, overwrite);
        }
    }

    /// Incrementally refresh skills from given root directories.
    ///
    /// Only loads new or mtime-changed skills, removes stale skills
    /// (directories that no longer exist), and maintains traversal order.
    /// Mirrors java `refreshIncrementally`.
    pub fn refresh_incrementally(&mut self, roots: &[PathBuf]) {
        let mut discovered_keys: Vec<String> = Vec::new();
        let mut ordered_keys: Vec<String> = Vec::new();

        for root in roots {
            if !root.is_dir() {
                continue;
            }
            let mut subdirs = match list_subdirs(root) {
                Some(s) => s,
                None => continue,
            };
            subdirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

            for subdir in subdirs {
                let skill_md = find_skill_md(&subdir);
                let skill_md = match skill_md {
                    Some(p) => p,
                    None => continue,
                };

                let key = subdir
                    .canonicalize()
                    .unwrap_or_else(|_| subdir.clone())
                    .to_string_lossy()
                    .to_string();
                let mtime = file_mtime_millis(&skill_md).unwrap_or(0);

                discovered_keys.push(key.clone());
                ordered_keys.push(key.clone());

                let cached = self.update_at_cache.get(&key).copied();
                if cached.is_none() || cached != Some(mtime) {
                    if let Some(skill) = Self::create_skill_from_path(&skill_md) {
                        let mut skill = skill;
                        skill.set_update_at(mtime);
                        self.registry.insert(skill.name.clone(), skill);
                        self.update_at_cache.insert(key.clone(), mtime);
                    }
                }
            }
        }

        // Remove stale skills (directories no longer discovered).
        let stale_keys: Vec<String> = self
            .update_at_cache
            .keys()
            .filter(|k| !discovered_keys.iter().any(|d| d == *k))
            .cloned()
            .collect();
        for key in stale_keys {
            if let Some(stale) = self.find_skill_by_directory(&key) {
                self.registry.remove(&stale.name);
            }
            self.update_at_cache.remove(&key);
        }

        self.skill_order.clear();
        self.skill_order.extend(ordered_keys);

        log::debug!(
            "refreshIncrementally completed, skills count: {}",
            self.registry.len()
        );
    }

    /// Get all registered skills in directory traversal order, deduplicated by
    /// name. Mirrors java `getAllInOrder`.
    pub fn get_all_in_order(&self) -> Vec<Skill> {
        let mut result = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for key in &self.skill_order {
            if let Some(skill) = self.find_skill_by_directory(key) {
                if !seen.iter().any(|n| n == &skill.name) {
                    seen.push(skill.name.clone());
                    result.push(skill.clone());
                }
            }
        }
        for skill in self.registry.values() {
            if !seen.iter().any(|n| n == &skill.name) {
                seen.push(skill.name.clone());
                result.push(skill.clone());
            }
        }
        result
    }

    /// Build a snapshot signature of all visible skill directories and their
    /// `SKILL.md` mtimes. Mirrors java `buildSnapshotSignature`.
    pub fn build_snapshot_signature(&self, roots: &[PathBuf]) -> Vec<(String, i64)> {
        let mut entries = Vec::new();
        for root in roots {
            if !root.is_dir() {
                continue;
            }
            let mut subdirs = match list_subdirs(root) {
                Some(s) => s,
                None => continue,
            };
            subdirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
            for subdir in subdirs {
                let skill_md = match find_skill_md(&subdir) {
                    Some(p) => p,
                    None => continue,
                };
                let key = subdir
                    .canonicalize()
                    .unwrap_or_else(|_| subdir.clone())
                    .to_string_lossy()
                    .to_string();
                let mtime = file_mtime_millis(&skill_md).unwrap_or(0);
                entries.push((key, mtime));
            }
        }
        entries
    }

    /// Clear all registered skills, mtime cache, and traversal order.
    pub fn clear_all(&mut self) {
        self.registry.clear();
        self.update_at_cache.clear();
        self.skill_order.clear();
    }

    /// Find a registered skill by its directory path. Mirrors java package-
    /// private `findSkillByDirectory`.
    pub fn find_skill_by_directory(&self, directory_path: &str) -> Option<Skill> {
        self.registry
            .values()
            .find(|s| s.directory == directory_path)
            .cloned()
    }

    fn register_root(&mut self, root: &Path, overwrite: bool) -> Result<(), String> {
        if root.is_dir() {
            let direct = find_skill_md(root);
            if let Some(skill_md) = direct {
                if let Some(direct_skill) = Self::create_skill_from_path(&skill_md) {
                    if !overwrite && self.registry.contains_key(&direct_skill.name) {
                        return Err(format!("Skill already exists: {}", direct_skill.name));
                    }
                    let key = root
                        .canonicalize()
                        .unwrap_or_else(|_| root.to_path_buf())
                        .to_string_lossy()
                        .to_string();
                    self.registry
                        .insert(direct_skill.name.clone(), direct_skill);
                    self.update_at_cache
                        .insert(key, file_mtime_millis(&skill_md).unwrap_or(0));
                    return Ok(());
                }
            }
        }

        if let Some(skill) = Self::create_skill_from_path(root) {
            if !overwrite && self.registry.contains_key(&skill.name) {
                return Err(format!("Skill already exists: {}", skill.name));
            }
            self.registry.insert(skill.name.clone(), skill);
            return Ok(());
        }

        if root.is_dir() {
            let subdirs = match list_subdirs(root) {
                Some(s) => s,
                None => return Ok(()),
            };
            for subdir in subdirs {
                let skill_md = match find_skill_md(&subdir) {
                    Some(p) => p,
                    None => continue,
                };
                if let Some(s) = Self::create_skill_from_path(&skill_md) {
                    if !overwrite && self.registry.contains_key(&s.name) {
                        return Err(format!("Skill already exists: {}", s.name));
                    }
                    let key = subdir
                        .canonicalize()
                        .unwrap_or_else(|_| subdir.clone())
                        .to_string_lossy()
                        .to_string();
                    self.registry.insert(s.name.clone(), s);
                    self.update_at_cache
                        .insert(key.clone(), file_mtime_millis(&skill_md).unwrap_or(0));
                    self.skill_order.push(key);
                }
            }
        }
        Ok(())
    }

    /// Create a `Skill` from a `SKILL.md` file path. Mirrors java
    /// `createSkillFromPath`.
    ///
    /// `directory` is stored as the canonical path when available so it matches
    /// keys in `update_at_cache` / `skill_order` (also canonicalized). Without
    /// this, macOS temp paths (`/var/...` → `/private/var/...`) make
    /// [`Self::find_skill_by_directory`] miss on stale removal after the dir is
    /// deleted (canonicalize-on-compare would also fail once the path is gone).
    fn create_skill_from_path(path: &Path) -> Option<Skill> {
        match load_description(path) {
            Some(description_text) => {
                let skill_dir = path.parent()?;
                let name = skill_dir.file_name()?.to_string_lossy().to_string();
                let directory = skill_dir
                    .canonicalize()
                    .unwrap_or_else(|_| skill_dir.to_path_buf())
                    .to_string_lossy()
                    .to_string();
                Some(Skill::new(name, description_text, directory))
            }
            None => None,
        }
    }

    /// Unregister a skill by name.
    pub fn unregister(&mut self, name: &str) {
        self.registry.remove(name);
    }

    /// Get skill by name.
    pub fn get(&self, name: &str) -> Option<Skill> {
        self.registry.get(name).cloned()
    }

    /// Get all registered skills.
    pub fn get_all(&self) -> Vec<Skill> {
        self.registry.values().cloned().collect()
    }

    /// Get all registered skill names.
    pub fn get_names(&self) -> Vec<String> {
        self.registry.keys().cloned().collect()
    }

    /// Check if a skill is registered.
    pub fn has(&self, name: &str) -> bool {
        self.registry.contains_key(name)
    }

    /// Clear all registered skills (java `clear`).
    pub fn clear(&mut self) {
        self.registry.clear();
    }

    /// Get the number of registered skills.
    pub fn count(&self) -> usize {
        self.registry.len()
    }

    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn set_description(&mut self, description: impl Into<String>) {
        self.description = description.into();
    }
}

// ---------------------------------------------------------------------------
// YAML front-matter parser (SkillManager.loadDescription + helpers)
// ---------------------------------------------------------------------------

/// Load description from YAML front-matter in a `SKILL.md` file.
///
/// Supports inline scalar (`description: foo`), quoted inline scalar
/// (`description: "foo"`), and block scalars (`|`, `|-`, `>`, `>-`).
/// Mirrors java `SkillManager.loadDescription`. Uses manual line scanning
/// (NOT serde_yaml) — the front-matter block needs indicator/chomp handling
/// that a generic YAML parser would fold away.
fn load_description(path: &Path) -> Option<String> {
    let mut content = std::fs::read_to_string(path).ok()?;
    // Strip UTF-8 BOM + trim.
    if content.starts_with('\u{FEFF}') {
        content = content[3..].to_string();
    }
    let content = content.trim();
    if !content.starts_with("---") {
        return None;
    }
    let parts: Vec<&str> = content.splitn(3, "---").collect();
    if parts.len() < 2 {
        return None;
    }
    let lines: Vec<&str> = parts[1].split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if !trimmed.starts_with("description:") {
            continue;
        }
        let value = trimmed["description:".len()..].trim();
        if value.is_empty() {
            // value continues on following indented lines (rare in practice)
            return join_continuation(&lines, i + 1);
        }
        if value.starts_with('|') || value.starts_with('>') {
            return Some(parse_block_scalar(value, &lines, i + 1));
        }
        return Some(unquote_inline(value));
    }
    None
}

/// Parse a YAML block scalar (`|`, `|-`, `>`, `>-`).
fn parse_block_scalar(indicator: &str, lines: &[&str], start_idx: usize) -> String {
    let fold = indicator.starts_with('>');
    let keep_trailing_newlines = !indicator.contains('-');

    // Gather indented continuation lines.
    let mut block_lines: Vec<String> = Vec::new();
    let mut min_indent: Option<usize> = None;
    for &raw in &lines[start_idx..] {
        if raw.trim().is_empty() {
            block_lines.push(String::new());
            continue;
        }
        let indent = leading_spaces(raw);
        if indent == 0 {
            break;
        }
        if min_indent.is_none() || Some(indent) < min_indent {
            min_indent = Some(indent);
        }
        let min = min_indent.unwrap_or(0);
        block_lines.push(raw.get(min..).unwrap_or("").to_string());
    }
    // Strip trailing blank lines unless chomping keeps them.
    while let Some(last) = block_lines.last() {
        if last.is_empty() {
            if keep_trailing_newlines {
                break;
            }
            block_lines.pop();
        } else {
            break;
        }
    }
    if fold {
        return fold_block(&block_lines, keep_trailing_newlines);
    }
    let mut out = String::new();
    for (k, line) in block_lines.iter().enumerate() {
        if k > 0 {
            out.push('\n');
        }
        out.push_str(line);
    }
    if keep_trailing_newlines && !block_lines.is_empty() {
        out.push('\n');
    }
    out.trim().to_string()
}

/// Fold lines for the `>` indicator: blank lines become a single newline,
/// consecutive non-blank lines join with a space. Mirrors java `foldBlock`.
fn fold_block(block_lines: &[String], keep_trailing_newlines: bool) -> String {
    let mut out = String::new();
    let mut prev_blank = false;
    for line in block_lines {
        if line.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            prev_blank = true;
            continue;
        }
        if !out.is_empty() && !prev_blank {
            out.push(' ');
        }
        out.push_str(line);
        prev_blank = false;
    }
    if keep_trailing_newlines && !out.is_empty() {
        out.push('\n');
    }
    out.trim().to_string()
}

/// Join continuation lines for the rare case where `description:` is followed
/// by indented content without a block indicator.
fn join_continuation(lines: &[&str], start_idx: usize) -> Option<String> {
    let mut out = String::new();
    for &raw in &lines[start_idx..] {
        if raw.trim().is_empty() {
            continue;
        }
        let indent = leading_spaces(raw);
        if indent == 0 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(raw.trim());
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn leading_spaces(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ').count()
}

/// Strip surrounding quotes from an inline scalar value.
fn unquote_inline(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0] as char;
        let last = bytes[bytes.len() - 1] as char;
        if (first == '"' && last == '"') || (first == '\'' && last == '\'') {
            return value[1..value.len() - 1].to_string();
        }
    }
    value.to_string()
}

// ---------------------------------------------------------------------------
// Filesystem helpers (java uses java.nio.file.Files / File directly)
// ---------------------------------------------------------------------------

/// List immediate subdirectories of `root`, sorted by name. Returns `None`
/// when the directory can't be read (parity with java's `listFiles` → `null`).
fn list_subdirs(root: &Path) -> Option<Vec<PathBuf>> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut subdirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            if p.is_dir() {
                Some(p)
            } else {
                None
            }
        })
        .collect();
    subdirs.sort_by(|a, b| {
        a.file_name()
            .unwrap_or_default()
            .cmp(&b.file_name().unwrap_or_default())
    });
    Some(subdirs)
}

/// Find `SKILL.md` (or `Skill.md`) in `dir`; returns the path if present.
fn find_skill_md(dir: &Path) -> Option<PathBuf> {
    let primary = dir.join("SKILL.md");
    if primary.exists() {
        return Some(primary);
    }
    let alt = dir.join("Skill.md");
    if alt.exists() {
        return Some(alt);
    }
    None
}

/// File last-modified time in milliseconds since the unix epoch.
fn file_mtime_millis(path: &Path) -> Option<i64> {
    use std::time::SystemTime;
    let meta = std::fs::metadata(path).ok()?;
    meta.modified()
        .ok()?
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

// ---------------------------------------------------------------------------
// RemoteSkillUtil
// ---------------------------------------------------------------------------

/// Utility for registering remote skills from GitHub.
///
/// Java `com.openjiuwen.core.singleagent.skills.RemoteSkillUtil`. Methods are
/// `async` because `reqwest` is async (java `HttpURLConnection` is sync).
pub struct RemoteSkillUtil {
    sys_operation_id: String,
    client: reqwest::Client,
}

/// File blob from the GitHub trees API.
/// Java record `GitHubBlob(String path)`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GitHubBlob {
    pub path: String,
}

/// A skill file with its repo path and its relative path under the skills
/// directory. Java record `SkillFile(String path, String relativePath)`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkillFile {
    pub path: String,
    pub relative_path: String,
}

/// Result of searching for skills in a GitHub tree. Java record
/// `SearchResult(List<SkillFile>, List<String> skillPaths)`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SearchResult {
    pub files: Vec<SkillFile>,
    pub skill_paths: Vec<String>,
}

const GITHUB_API: &str = "https://api.github.com";
const SKILL_FILE_NAME: &str = "SKILL.md";

impl RemoteSkillUtil {
    pub fn new(sys_operation_id: impl Into<String>) -> Self {
        Self {
            sys_operation_id: sys_operation_id.into(),
            client: reqwest::Client::new(),
        }
    }

    pub fn sys_operation_id(&self) -> &str {
        &self.sys_operation_id
    }
    pub fn set_sys_operation_id(&mut self, sys_operation_id: impl Into<String>) {
        self.sys_operation_id = sys_operation_id.into();
    }

    /// Download a file from GitHub. Mirrors java `downloadFileFromGitHub`.
    pub async fn download_file_from_github(
        &self,
        tree: &GitHubTree,
        file_path: &str,
        token: Option<&str>,
    ) -> Result<Vec<u8>, GitHubError> {
        let query = build_query(&[("ref", tree.tree_ref.as_str())]);
        let url = format!(
            "{}/repos/{}/{}/contents/{}{}",
            GITHUB_API, tree.repo_owner, tree.repo_name, file_path, query
        );
        let mut req = self
            .client
            .get(&url)
            .header("Accept", "application/vnd.github.raw");
        if let Some(tok) = token.filter(|t| !t.is_empty()) {
            req = req.header("Authorization", format!("Bearer {}", tok));
        }
        let resp = req.send().await.map_err(|e| {
            GitHubError::with_cause(
                format!("Failed to download file from GitHub: {}", file_path),
                Box::new(e),
            )
        })?;
        let status = resp.status();
        if status.as_u16() != 200 {
            return Err(GitHubError::new(format!(
                "HTTP {} while downloading {}",
                status.as_u16(),
                file_path
            )));
        }
        Ok(resp
            .bytes()
            .await
            .map_err(|e| {
                GitHubError::with_cause(
                    format!("Failed to read body for {}", file_path),
                    Box::new(e),
                )
            })?
            .to_vec())
    }

    /// Download skills from GitHub into a local skills directory. Mirrors java
    /// `uploadSkillFromGitHub`. Returns the list of skill directory paths.
    pub async fn upload_skill_from_github(
        &self,
        tree: &GitHubTree,
        skills_dir: &str,
        token: Option<&str>,
    ) -> Result<Vec<String>, GitHubError> {
        log::info!(
            "Uploading skills from GitHub: {}/{}",
            tree.repo_owner,
            tree.repo_name
        );
        let search = self.search_github_for_skills(tree, token).await?;
        let base_dir: PathBuf = if skills_dir.trim().is_empty() {
            PathBuf::new()
        } else {
            PathBuf::from(skills_dir)
        };
        for skill_file in &search.files {
            let data = self
                .download_file_from_github(tree, &skill_file.path, token)
                .await?;
            let target = base_dir.join(&skill_file.relative_path);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    GitHubError::with_cause(
                        format!(
                            "Failed to write downloaded skill file: {}",
                            target.display()
                        ),
                        Box::new(e),
                    )
                })?;
            }
            std::fs::write(&target, &data).map_err(|e| {
                GitHubError::with_cause(
                    format!(
                        "Failed to write downloaded skill file: {}",
                        target.display()
                    ),
                    Box::new(e),
                )
            })?;
        }
        log::info!(
            "Remote skill upload completed for {}/{}",
            tree.repo_owner,
            tree.repo_name
        );
        Ok(search.skill_paths)
    }

    /// Search a GitHub tree for skill directories containing `SKILL.md`.
    pub async fn search_github_for_skills(
        &self,
        tree: &GitHubTree,
        token: Option<&str>,
    ) -> Result<SearchResult, GitHubError> {
        let mut files = self.list_github_files(tree, token).await?;
        files.sort_by(|a, b| a.path.cmp(&b.path));

        // Group blobs by their parent directory.
        let mut files_by_parent: Vec<(PathBuf, Vec<GitHubBlob>)> = Vec::new();
        for file in &files {
            let path = PathBuf::from(&file.path);
            let parent = match path.parent() {
                Some(p) => p.to_path_buf(),
                None => continue,
            };
            if let Some((_, group)) = files_by_parent.iter_mut().find(|(p, _)| *p == parent) {
                group.push(file.clone());
            } else {
                files_by_parent.push((parent, vec![file.clone()]));
            }
        }

        let mut skill_files = Vec::new();
        let mut skill_paths = Vec::new();

        for (parent, siblings) in &files_by_parent {
            let has_skill_file = siblings.iter().any(|f| {
                PathBuf::from(&f.path)
                    .file_name()
                    .map(|n| n == SKILL_FILE_NAME)
                    .unwrap_or(false)
            });
            if !has_skill_file {
                continue;
            }
            if parent.components().count() == 0 {
                continue;
            }

            let base_skill_name = parent
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let base_skill_path = PathBuf::from(&base_skill_name);
            skill_paths.push(base_skill_path.to_string_lossy().to_string());

            for file in siblings {
                let file_path = PathBuf::from(&file.path);
                let rel = parent.strip_prefix("/").unwrap_or(parent);
                let relative = match file_path.strip_prefix(rel) {
                    Ok(p) => p,
                    Err(_) => file_path.as_path(),
                };
                let relative_path = base_skill_path.join(relative);
                skill_files.push(SkillFile {
                    path: file.path.clone(),
                    relative_path: relative_path.to_string_lossy().replace('\\', "/"),
                });
            }
        }

        Ok(SearchResult {
            files: skill_files,
            skill_paths,
        })
    }

    /// List all files in a GitHub tree. Mirrors java `listGitHubFiles`.
    pub async fn list_github_files(
        &self,
        tree: &GitHubTree,
        token: Option<&str>,
    ) -> Result<Vec<GitHubBlob>, GitHubError> {
        let normalized = normalize_directory(&tree.directory);
        self.recursively_list_github_files(tree, PathBuf::new(), &normalized, token)
            .await
    }

    /// Recursively list GitHub files. Boxed because async fns can't be directly
    /// recursive in Rust (the future size would be unbounded); mirrors java
    /// `recursivelyListGitHubFiles`.
    fn recursively_list_github_files<'a>(
        &'a self,
        tree: &'a GitHubTree,
        current_directory: PathBuf,
        remaining_directory: &'a str,
        token: Option<&'a str>,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<GitHubBlob>, GitHubError>> + Send + 'a>,
    > {
        Box::pin(async move {
            let tree_url = format!(
                "{}/repos/{}/{}/git/trees/{}",
                GITHUB_API, tree.repo_owner, tree.repo_name, tree.tree_ref
            );
            let params: &[(&str, &str)] = if remaining_directory.is_empty() {
                &[("recursive", "1")]
            } else {
                &[]
            };
            let data = self.read_github_json(&tree_url, token, params).await?;

            if remaining_directory.is_empty() {
                let truncated = data
                    .get("truncated")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if truncated {
                    log::warn!("Warning: file results truncated. Results can be incomplete");
                }
                let mut files = Vec::new();
                if let Some(tree_arr) = data.get("tree").and_then(|v| v.as_array()) {
                    for item in tree_arr {
                        if item.get("type").and_then(|v| v.as_str()) != Some("blob") {
                            continue;
                        }
                        let p = item.get("path").and_then(|v| v.as_str()).unwrap_or("");
                        let resolved = current_directory.join(p);
                        let normalized = resolved.to_string_lossy().replace('\\', "/");
                        files.push(GitHubBlob { path: normalized });
                    }
                }
                return Ok(files);
            }

            let remaining_path = PathBuf::from(remaining_directory);
            let next_directory = remaining_path
                .components()
                .next()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .unwrap_or_default();
            let next_remainder: String = remaining_path
                .components()
                .skip(1)
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/");

            if let Some(tree_arr) = data.get("tree").and_then(|v| v.as_array()) {
                for item in tree_arr {
                    if item.get("type").and_then(|v| v.as_str()) != Some("tree") {
                        continue;
                    }
                    if item.get("path").and_then(|v| v.as_str()) != Some(next_directory.as_str()) {
                        continue;
                    }
                    let sha = item.get("sha").and_then(|v| v.as_str()).unwrap_or("");
                    let mut next_tree = tree.copy();
                    next_tree.set_tree_ref(sha);
                    next_tree.set_directory(&next_remainder);
                    return self
                        .recursively_list_github_files(
                            &next_tree,
                            current_directory.join(&next_directory),
                            &next_remainder,
                            token,
                        )
                        .await;
                }
            }

            Err(GitHubError::new(format!(
                "Directory {} not found in {}",
                next_directory,
                current_directory.display()
            )))
        })
    }

    async fn read_github_json(
        &self,
        url: &str,
        token: Option<&str>,
        params: &[(&str, &str)],
    ) -> Result<serde_json::Value, GitHubError> {
        let full_url = format!("{}{}", url, build_query(params));
        let mut req = self
            .client
            .get(&full_url)
            .header("Accept", "application/vnd.github+json");
        if let Some(tok) = token.filter(|t| !t.is_empty()) {
            req = req.header("Authorization", format!("Bearer {}", tok));
        }
        let resp = req.send().await.map_err(|e| {
            GitHubError::with_cause(
                format!("Failed to query GitHub API: {}", full_url),
                Box::new(e),
            )
        })?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| {
            GitHubError::with_cause(
                format!("Failed to read GitHub API response: {}", full_url),
                Box::new(e),
            )
        })?;
        let data: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
            GitHubError::with_cause(
                format!("Failed to parse GitHub API response: {}", full_url),
                Box::new(e),
            )
        })?;
        if !(200..300).contains(&status.as_u16()) {
            let message = data.get("message").and_then(|v| v.as_str()).unwrap_or("");
            let msg = if message.is_empty() {
                format!("HTTP {}", status.as_u16())
            } else {
                message.to_string()
            };
            return Err(GitHubError::new(msg));
        }
        if let Some(msg) = data.get("message").and_then(|v| v.as_str()) {
            if !msg.is_empty() {
                return Err(GitHubError::new(msg));
            }
        }
        Ok(data)
    }
}

/// Build a URL query string `?k=v&k2=v2` (percent-encoded). Mirrors java
/// `buildQuery`.
pub fn build_query(params: &[(&str, &str)]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let mut query = String::from("?");
    for (i, (k, v)) in params.iter().enumerate() {
        if i > 0 {
            query.push('&');
        }
        query.push_str(&urlencoding::encode(k));
        query.push('=');
        query.push_str(&urlencoding::encode(v));
    }
    query
}

/// Normalize a directory path: strip leading/trailing `/`, `\`→`/`.
/// Mirrors java `normalizeDirectory`.
pub fn normalize_directory(directory: &str) -> String {
    if directory.trim().is_empty() {
        return String::new();
    }
    let mut s = directory.replace('\\', "/");
    while s.starts_with('/') {
        s.remove(0);
    }
    while s.ends_with('/') {
        s.pop();
    }
    s
}

// ---------------------------------------------------------------------------
// SkillUtil
// ---------------------------------------------------------------------------

/// High-level utility combining `SkillManager` + `RemoteSkillUtil`.
///
/// Java `com.openjiuwen.core.singleagent.skills.SkillUtil`. The java
/// `registerSkills(Object skillPath, BaseAgent agent)` body ignores `agent`
/// and only unwraps `skillPath` (`String`/`List<String>`); the Rust port takes
/// a `&Value` path holder (string or array of strings) and drops the unused
/// agent param.
pub struct SkillUtil {
    skill_manager: SkillManager,
    remote_skill_util: RemoteSkillUtil,
}

const SKILL_PROMPT_CONTENT: &str = "\nTo help you better complete tasks, the following skill knowledge is equipped:\n{}\nYou can use the readFile tool to read the corresponding SKILL.md file to obtain the relevant skill.\n";

impl SkillUtil {
    pub fn new(sys_operation_id: impl Into<String>) -> Self {
        let sysop = sys_operation_id.into();
        Self {
            skill_manager: SkillManager::new(sysop.clone()),
            remote_skill_util: RemoteSkillUtil::new(sysop),
        }
    }

    pub fn set_sys_operation_id(&mut self, sys_operation_id: impl Into<String>) {
        let sysop = sys_operation_id.into();
        self.skill_manager.set_sys_operation_id(sysop.clone());
        self.remote_skill_util.set_sys_operation_id(sysop);
    }

    pub fn skill_manager(&self) -> &SkillManager {
        &self.skill_manager
    }
    pub fn skill_manager_mut(&mut self) -> &mut SkillManager {
        &mut self.skill_manager
    }
    pub fn remote_skill_util(&self) -> &RemoteSkillUtil {
        &self.remote_skill_util
    }

    /// Register skills from a path holder. `skill_path` may be a JSON string or
    /// an array of strings (java `Object` instanceof `String`/`List`).
    /// The java `agent` param is dropped (unused in the body).
    pub fn register_skills(&mut self, skill_path: &serde_json::Value) {
        if let Some(path) = skill_path.as_str() {
            self.skill_manager.register(path, None, false);
        } else if let Some(arr) = skill_path.as_array() {
            for item in arr {
                if let Some(s) = item.as_str() {
                    self.skill_manager.register(s, None, false);
                }
            }
        }
    }

    /// Register remote skills from GitHub. Mirrors java
    /// `registerRemoteSkills`.
    pub async fn register_remote_skills(
        &mut self,
        skills_dir: &str,
        github_tree: &GitHubTree,
        token: Option<&str>,
    ) -> Result<Vec<String>, GitHubError> {
        self.remote_skill_util
            .upload_skill_from_github(github_tree, skills_dir, token)
            .await
    }

    /// Check if any skills are registered.
    pub fn has_skill(&self) -> bool {
        self.skill_manager.count() > 0
    }

    /// Generate a formatted prompt string describing all registered skills.
    /// Mirrors java `getSkillPrompt`.
    pub fn get_skill_prompt(&self) -> String {
        let system_prompt = "You are an agent equipped with various skills to solve problems.\n\
            Before attempting any task, read the relevant skill document (SKILL.md) \
            using readFile and follow its workflow.\n";
        let skills = self.skill_manager.get_all();
        let mut skills_info = String::new();
        for (i, skill) in skills.iter().enumerate() {
            skills_info.push_str(&format!(
                "{}.Skill name: {}; Skill description: {}; Skill directory file path: {}\n",
                i, skill.name, skill.description, skill.directory
            ));
        }
        let skill_text = format!("{}{}", SKILL_PROMPT_CONTENT, skills_info);
        format!("{}\n{}", system_prompt, skill_text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Unique temp dir per test (avoids a `tempfile` dev-dep). Each call
    /// increments a counter to guarantee non-colliding paths.
    fn temp_test_dir() -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("ojiuwen-skills-{}-{}", pid, n));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// RAII guard that removes the test dir on drop.
    struct TmpGuard(PathBuf);
    impl Drop for TmpGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tmp_skill_md(dir: &Path, name: &str, content: &str) -> PathBuf {
        let skill_dir = dir.join(name);
        fs::create_dir_all(&skill_dir).unwrap();
        let path = skill_dir.join("SKILL.md");
        let mut f = fs::File::create(&path).unwrap();
        f.write_all(content.as_bytes()).unwrap();
        path
    }

    // ---- Skill ----

    #[test]
    fn skill_display_and_repr() {
        let s = Skill::new("search", "searches the web", "/skills/search");
        assert_eq!(
            s.to_string(),
            "Skill: search\nDescription: searches the web\nDirectory: /skills/search"
        );
        let repr = s.to_repr();
        assert!(repr.starts_with(
            "[Skill: search / Description: searches the web / Directory: /skills/search]"
        ));
    }

    #[test]
    fn skill_repr_truncates_long_description() {
        let long = "x".repeat(40);
        let s = Skill::new("n", long.clone(), "/d");
        let repr = s.to_repr();
        assert!(repr.contains("xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx..."));
        assert!(!repr.contains(&long)); // full long not present
    }

    #[test]
    fn skill_serde_roundtrip() {
        let s = Skill::new("a", "b", "c");
        let st = serde_json::to_string(&s).unwrap();
        let back: Skill = serde_json::from_str(&st).unwrap();
        assert_eq!(s, back);
    }

    // ---- GitHubTree ----

    #[test]
    fn github_tree_defaults_and_copy() {
        let t = GitHubTree::new("owner", "repo");
        assert_eq!(t.repo_owner(), "owner");
        assert_eq!(t.repo_name(), "repo");
        assert_eq!(t.tree_ref(), "HEAD");
        assert_eq!(t.directory(), "");
        let c = t.copy();
        assert_eq!(c, t);
        assert_ne!(std::ptr::addr_of!(c), std::ptr::addr_of!(t)); // distinct
    }

    // ---- GitHubError ----

    #[test]
    fn github_error_message_and_bridge() {
        let e = GitHubError::new("boom");
        assert_eq!(e.message(), "boom");
        assert_eq!(e.to_string(), "boom");
        let base: BaseError = (&e).into();
        assert_eq!(base.status(), StatusCode::AgentToolExecutionError);
        assert_eq!(base.message(), "boom");
    }

    // ---- SkillManager: registration + duplicate guard ----

    #[test]
    fn register_direct_skill_md() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(
            &tmp,
            "search",
            "---\ndescription: search the web\n---\nbody\n",
        );
        let mut mgr = SkillManager::new("sysop");
        mgr.register(&tmp.join("search").to_str().unwrap(), None, false);
        assert_eq!(mgr.count(), 1);
        assert!(mgr.has("search"));
        assert_eq!(mgr.get("search").unwrap().description(), "search the web");
    }

    #[test]
    fn register_duplicate_without_overraise_raises() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(
            &tmp,
            "search",
            "---\ndescription: search the web\n---\nbody\n",
        );
        let mut mgr = SkillManager::new("sysop");
        let path = &tmp.join("search").to_string_lossy().to_string();
        mgr.register(&path, None, false);
        // second register without overwrite → error swallowed + warning, no panic
        mgr.register(&path, None, false);
        // registry retains the first registration
        assert!(mgr.has("search"));
    }

    #[test]
    fn register_with_overwrite_replaces() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "search", "---\ndescription: v1\n---\nbody\n");
        let mut mgr = SkillManager::new("sysop");
        let path = &tmp.join("search").to_string_lossy().to_string();
        mgr.register(&path, None, false);
        // re-register with overwrite should not error
        mgr.register(&path, None, true);
        assert_eq!(mgr.count(), 1);
    }

    #[test]
    fn register_scans_subdirs_for_skill_md() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        // root dir with subdirs each containing SKILL.md
        tmp_skill_md(&tmp, "a", "---\ndescription: alpha\n---\nx\n");
        tmp_skill_md(&tmp, "b", "---\ndescription: beta\n---\nx\n");
        let mut mgr = SkillManager::new("sysop");
        mgr.register(&tmp.to_str().unwrap(), None, false);
        assert!(mgr.has("a"));
        assert!(mgr.has("b"));
        assert_eq!(mgr.count(), 2);
    }

    #[test]
    fn register_empty_path_noops() {
        let mut mgr = SkillManager::new("sysop");
        mgr.register("", None, false);
        assert_eq!(mgr.count(), 0);
    }

    #[test]
    fn unregister_and_clear() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "x", "---\ndescription: x\n---\nb\n");
        let mut mgr = SkillManager::new("sysop");
        let path = &tmp.join("x").to_string_lossy().to_string();
        mgr.register(&path, None, false);
        assert!(mgr.has("x"));
        mgr.unregister("x");
        assert!(!mgr.has("x"));
        mgr.clear_all();
        assert_eq!(mgr.count(), 0);
    }

    #[test]
    fn get_all_in_order_dedup_by_name() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "first", "---\ndescription: 1\n---\n");
        tmp_skill_md(&tmp, "second", "---\ndescription: 2\n---\n");
        let mut mgr = SkillManager::new("sysop");
        mgr.refresh_incrementally(&[tmp.to_path_buf()]);
        let all = mgr.get_all_in_order();
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["first", "second"]); // sorted by dir name
    }

    #[test]
    fn refresh_incrementally_removes_stale() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "keep", "---\ndescription: k\n---\n");
        tmp_skill_md(&tmp, "drop", "---\ndescription: d\n---\n");
        let mut mgr = SkillManager::new("sysop");
        mgr.refresh_incrementally(&[tmp.to_path_buf()]);
        assert!(mgr.has("keep"));
        assert!(mgr.has("drop"));
        // remove one subdir and refresh again
        fs::remove_dir_all(&tmp.join("drop")).unwrap();
        mgr.refresh_incrementally(&[tmp.to_path_buf()]);
        assert!(mgr.has("keep"));
        assert!(!mgr.has("drop"));
    }

    #[test]
    fn build_snapshot_signature_lists_skill_dirs() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "a", "---\ndescription: alpha\n---\n");
        let mgr = SkillManager::new("sysop");
        let sig = mgr.build_snapshot_signature(&[tmp.to_path_buf()]);
        assert_eq!(sig.len(), 1);
        assert!(sig[0].0.contains("a"));
        assert!(sig[0].1 >= 0);
    }

    // ---- YAML front-matter parser (loadDescription) ----

    #[test]
    fn load_description_inline_scalar() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        let path = &tmp.join("SKILL.md");
        fs::write(&path, "---\ndescription: hello world\n---\nbody\n").unwrap();
        assert_eq!(load_description(&path), Some("hello world".to_string()));
    }

    #[test]
    fn load_description_quoted_inline() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        let path = &tmp.join("SKILL.md");
        fs::write(&path, "---\ndescription: \"quoted value\"\n---\nbody\n").unwrap();
        assert_eq!(load_description(&path), Some("quoted value".to_string()));

        let path2 = &tmp.join("Skill.md");
        fs::write(&path2, "---\ndescription: 'single quoted'\n---\n").unwrap();
        assert_eq!(load_description(&path2), Some("single quoted".to_string()));
    }

    #[test]
    fn load_description_literal_block_scalar() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        let path = &tmp.join("SKILL.md");
        fs::write(
            &path,
            "---\ndescription: |\n  line one\n  line two\n---\nbody\n",
        )
        .unwrap();
        let got = load_description(&path).unwrap();
        assert!(got.contains("line one"));
        assert!(got.contains("line two"));
    }

    #[test]
    fn load_description_folded_block_scalar() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        let path = &tmp.join("SKILL.md");
        fs::write(&path, "---\ndescription: >\n  folded\n  lines\n---\nbody\n").unwrap();
        let got = load_description(&path).unwrap();
        // folded → lines joined with a space
        assert!(got.contains("folded lines"));
    }

    #[test]
    fn load_description_strip_chomp_block() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        let path = &tmp.join("SKILL.md");
        fs::write(
            &path,
            "---\ndescription: |-\n  keep\n  no trailing newline\n---\nbody\n",
        )
        .unwrap();
        let got = load_description(&path).unwrap();
        assert!(got.contains("keep"));
        assert!(got.contains("no trailing newline"));
    }

    #[test]
    fn load_description_no_front_matter_returns_none() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        let path = &tmp.join("SKILL.md");
        fs::write(&path, "just a body, no yaml\n").unwrap();
        assert_eq!(load_description(&path), None);
    }

    #[test]
    fn load_description_missing_file_returns_none() {
        assert_eq!(load_description(Path::new("/nonexistent/SKILL.md")), None);
    }

    #[test]
    fn load_description_with_bom() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        let path = &tmp.join("SKILL.md");
        let mut content = String::from("\u{FEFF}");
        content.push_str("---\ndescription: bom stripped\n---\n");
        fs::write(&path, content).unwrap();
        assert_eq!(load_description(&path), Some("bom stripped".to_string()));
    }

    // ---- RemoteSkillUtil pure-logic helpers ----

    #[test]
    fn build_query_empty_and_nonempty() {
        assert_eq!(build_query(&[]), "");
        let q = build_query(&[("ref", "HEAD"), ("recursive", "1")]);
        assert_eq!(q, "?ref=HEAD&recursive=1");
    }

    #[test]
    fn build_query_percent_encodes() {
        let q = build_query(&[("ref", "feature/x y")]);
        assert!(q.starts_with("?ref="));
        assert!(q.contains("feature"));
        assert!(q.contains("x"));
        // space encoded, not literal
        assert!(!q.contains(' '));
    }

    #[test]
    fn normalize_directory_strips_slashes_and_backslashes() {
        assert_eq!(normalize_directory("/a/b/"), "a/b");
        assert_eq!(normalize_directory("\\a\\b\\"), "a/b");
        assert_eq!(normalize_directory(""), "");
        assert_eq!(normalize_directory("   "), "");
        assert_eq!(normalize_directory("a/b/c"), "a/b/c");
    }

    #[test]
    fn search_result_default_and_serde() {
        let r = SearchResult::default();
        assert!(r.files.is_empty());
        assert!(r.skill_paths.is_empty());
        let s = serde_json::to_string(&r).unwrap();
        let back: SearchResult = serde_json::from_str(&s).unwrap();
        assert_eq!(r, back);
    }

    // ---- SkillUtil ----

    #[test]
    fn skill_util_register_skills_from_string() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "search", "---\ndescription: search web\n---\n");
        let mut su = SkillUtil::new("sysop");
        su.register_skills(&json!(&tmp.join("search").to_string_lossy()));
        assert!(su.has_skill());
    }

    #[test]
    fn skill_util_register_skills_from_array() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "a", "---\ndescription: alpha\n---\n");
        tmp_skill_md(&tmp, "b", "---\ndescription: beta\n---\n");
        let mut su = SkillUtil::new("sysop");
        let pa = &tmp.join("a").to_string_lossy().to_string();
        let pb = &tmp.join("b").to_string_lossy().to_string();
        su.register_skills(&json!([pa, pb]));
        assert!(su.skill_manager().has("a"));
        assert!(su.skill_manager().has("b"));
    }

    #[test]
    fn skill_util_register_skills_ignores_non_string_non_array() {
        let mut su = SkillUtil::new("sysop");
        su.register_skills(&json!(42));
        su.register_skills(&json!({}));
        su.register_skills(&json!(null));
        assert!(!su.has_skill());
    }

    #[test]
    fn skill_util_get_skill_prompt_includes_registered_skills() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "search", "---\ndescription: search web\n---\n");
        let mut su = SkillUtil::new("sysop");
        su.register_skills(&json!(&tmp.join("search").to_string_lossy()));
        let prompt = su.get_skill_prompt();
        assert!(prompt.contains("Skill name: search"));
        assert!(prompt.contains("search web"));
        assert!(prompt.contains("readFile"));
    }

    #[test]
    fn skill_util_get_skill_prompt_empty_when_no_skills() {
        let su = SkillUtil::new("sysop");
        let prompt = su.get_skill_prompt();
        // still has the system preamble
        assert!(prompt.contains("equipped with various skills"));
        // but no numbered skill entries
        assert!(!prompt.contains("0.Skill name"));
    }

    #[test]
    fn skill_util_set_sys_operation_id_propagates() {
        let mut su = SkillUtil::new("sysop1");
        su.set_sys_operation_id("sysop2");
        assert_eq!(su.skill_manager().sys_operation_id(), "sysop2");
        assert_eq!(su.remote_skill_util().sys_operation_id(), "sysop2");
    }
}
