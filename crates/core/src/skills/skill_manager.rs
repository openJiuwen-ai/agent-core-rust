//! `SkillManager`：本地技能注册表 + `SKILL.md` frontmatter 解析（含增量刷新）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::skills::Skill;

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use crate::skills::test_support::{temp_test_dir, tmp_skill_md, TmpGuard};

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
}
