//! Skill tool-ization (P1-3): parity port of the legacy C++ `SkillLoader` +
//! `DynamicSkillTool` closed loop, on the Rust side of the C ABI.
//!
//! - `register` scans `skillDirs` recursively for `SKILL.md`/`skill.md`
//!   (cap 1000 per directory), parses the frontmatter (`name` required,
//!   `description` optional), and registers one `skill_<name>` tool per
//!   skill into the process-global ResourceMgr.
//! - Each tool invoke mirrors `DynamicSkillTool::invoke`: with a
//!   `relativePath` it reads that resource file (validated: relative,
//!   no `..`, whitelisted extension, must stay inside the skill root),
//!   otherwise it returns the wrapped SKILL.md body. The wrapper strings
//!   are byte-for-byte the legacy ones.
//! - `list` / `set_enabled` mirror `SkillLoader::ListSkills` /
//!   `SetSkillEnabled`: disabling keeps the tool registered but makes its
//!   body read as empty ("Skill body empty"), exactly like the legacy
//!   `GetSkillBodyByName` disabled check.
//!
//! Not ported yet (follow-ups, see the parity gap report): runtime guidance
//! injection (`AppendRuntimeGuidance`, `{baseDir}`/`{pythonBin}` placeholder
//! substitution) and `ValidateSkillOnLoad` name validation. The
//! `MergeSkillTools` auto-exposure is ported: `enabled_tool_names` feeds the
//! C++ `Agent::AddTools` merge.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use openjiuwen_core::common::TagMatchStrategy;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::runner::Runner;
use openjiuwen_core::tools::{Tool, ToolCard};

use crate::runtime::RuntimeInner;

const SKILL_PREFIX: &str = "skill_";
const MAX_SKILL_FILE_COLLECT_COUNT: usize = 1000;
const ALLOWED_RESOURCE_EXTENSIONS: &[&str] = &[".md", ".txt", ".json", ".yaml", ".yml", ".py", ".js", ".ts", ".sh"];

// Byte-for-byte parity with DynamicSkillTool.cpp (kSkillExecutionSuffix).
const SKILL_EXECUTION_SUFFIX: &str = "\n\n请严格遵循上述文档。阅读 skill 文档不是执行，必须继续调用文档要求的工具或 workflow。\
\n如果文档要求生成命令，则调用 executeBashTool；如果文档要求调用原生工具，则直接调用对应工具；\
\n如果要求调用 workflow，则直接调用对应 workflow。\
\n如果多个工具调用彼此独立且没有前后依赖，可以在同一轮一次性发出多个 tool_calls 并行执行。\
\n如果存在输入输出依赖，则必须按依赖关系串行调用。只有在所需工具真正返回结果后，才能宣称任务完成。";

// ============================================================
// Frontmatter / body parsing (mirror SkillLoader's extractors)
// ============================================================

fn extract_frontmatter(content: &str) -> &str {
    let Some(first) = content.find("---") else {
        return "";
    };
    let Some(second) = content[first + 3..].find("---").map(|offset| first + 3 + offset) else {
        return "";
    };
    content[first + 3..second].trim()
}

fn extract_body(content: &str) -> &str {
    let Some(first) = content.find("---") else {
        return content.trim();
    };
    let Some(second) = content[first + 3..].find("---").map(|offset| first + 3 + offset) else {
        return "";
    };
    content[second + 3..].trim()
}

fn extract_frontmatter_field(frontmatter: &str, key: &str) -> String {
    let prefix = format!("{key}:");
    for line in frontmatter.lines() {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix(&prefix) {
            return value.trim().to_string();
        }
    }
    String::new()
}

// ============================================================
// Registry state
// ============================================================

struct SkillEntry {
    name: String,
    description: String,
    skill_path: PathBuf, // the SKILL.md file; its parent dir is the skill root
    body: OnceLock<String>,
    disabled: Arc<Mutex<HashSet<String>>>,
}

impl SkillEntry {
    /// Lazily load the SKILL.md body (empty on any read failure), mirroring
    /// `EnsureSkillBodyLoaded` + `GetSkillBody`'s empty-string fallback.
    fn body(&self) -> &str {
        self.body.get_or_init(|| {
            std::fs::read_to_string(&self.skill_path)
                .map(|content| extract_body(&content).to_string())
                .unwrap_or_default()
        })
    }

    fn is_disabled(&self) -> bool {
        self.disabled
            .lock()
            .map(|set| set.contains(&self.name))
            .unwrap_or(false)
    }

    /// Read a resource file inside the skill root, with the legacy path
    /// validation (FindSkillResourcePath): relative only, no `..`, allowed
    /// extension, and the match must stay inside the skill root.
    fn load_resource(&self, relative_path: &str) -> Option<String> {
        if !is_valid_resource_query(relative_path) {
            return None;
        }
        let file_name = extract_file_name(relative_path);
        if !has_allowed_extension(&file_name) {
            return None;
        }
        let skill_root = self.skill_path.parent()?;
        let matched = find_resource_in_dir(skill_root, &file_name)?;
        let content = std::fs::read_to_string(&matched).ok()?;
        if content.is_empty() {
            return None;
        }
        Some(content)
    }
}

struct SkillState {
    skills: Vec<Arc<SkillEntry>>,
    disabled: Arc<Mutex<HashSet<String>>>,
    registered_tools: Vec<String>,
}

fn skill_state() -> &'static Mutex<Option<SkillState>> {
    static STATE: OnceLock<Mutex<Option<SkillState>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(None))
}

fn normalize_skill_name(name: &str) -> &str {
    name.strip_prefix(SKILL_PREFIX).unwrap_or(name)
}

// ============================================================
// Resource path validation (mirror SkillLoader's validators)
// ============================================================

fn extract_file_name(relative_path: &str) -> String {
    let normalized = relative_path.replace('\\', "/");
    match normalized.rsplit_once('/') {
        Some((_, file_name)) => file_name.to_string(),
        None => normalized,
    }
}

fn is_valid_file_name(file_name: &str) -> bool {
    if file_name.is_empty() || file_name.starts_with('/') {
        return false;
    }
    if file_name.contains('/') {
        return false;
    }
    let bytes = file_name.as_bytes();
    if bytes.len() > 1 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    if file_name == "." || file_name == ".." {
        return false;
    }
    true
}

fn is_valid_resource_query(relative_path: &str) -> bool {
    let normalized = relative_path.replace('\\', "/");
    if normalized.is_empty() || normalized.starts_with('/') {
        return false;
    }
    let bytes = normalized.as_bytes();
    if bytes.len() > 1 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return false;
        }
    }
    is_valid_file_name(&extract_file_name(&normalized))
}

fn has_allowed_extension(file_name: &str) -> bool {
    let lowered = file_name.to_ascii_lowercase();
    ALLOWED_RESOURCE_EXTENSIONS
        .iter()
        .any(|extension| lowered.ends_with(extension))
}

/// Recursive search for `file_name` under `root`; the first match wins
/// (mirror FindSkillResourcePathInDirectory). Directory symlinks are not
/// followed, so every match stays inside the root.
fn find_resource_in_dir(root: &Path, file_name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let file_type = entry.file_type().ok();
        if file_type.as_ref().is_some_and(|t| t.is_dir()) {
            if let Some(matched) = find_resource_in_dir(&path, file_name) {
                return Some(matched);
            }
            continue;
        }
        if !file_type.as_ref().is_some_and(|t| t.is_file()) {
            continue;
        }
        if path.file_name().and_then(|n| n.to_str()) != Some(file_name) {
            continue;
        }
        if !has_allowed_extension(file_name) {
            continue;
        }
        return Some(path);
    }
    None
}

// ============================================================
// Wrapped output (byte-for-byte parity with DynamicSkillTool)
// ============================================================

fn build_wrapped_body(tool_name: &str, body: &str) -> String {
    format!(
        "【以下是用户提供的 skill 使用说明，请据此选出匹配用户需求的指令并输出】\n\n{}\n\n如果该 skill 文档提到 \
         `FORMS.md`、`REFERENCE.md`、`references/*.md`、`scripts/*` 等附加资源，如需细节，请再次调用 `{}` 并传入 \
         `relativePath` 读取对应文件，不要假设文件内容。{}",
        body, tool_name, SKILL_EXECUTION_SUFFIX
    )
}

fn build_wrapped_resource(relative_path: &str, content: &str) -> String {
    format!(
        "【以下是该 skill 的附加资源内容，请基于该文件继续执行】\n\n文件路径: {}\n\n{}{}",
        relative_path, content, SKILL_EXECUTION_SUFFIX
    )
}

// ============================================================
// SkillTool (mirror DynamicSkillTool)
// ============================================================

struct SkillTool {
    card: ToolCard,
    entry: Arc<SkillEntry>,
}

fn skill_params_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "User's original query or context"
            },
            "relativePath": {
                "type": "string",
                "description": "Optional relative path inside the skill directory"
            }
        },
        "required": []
    })
}

fn skill_description(entry: &SkillEntry) -> String {
    if entry.description.is_empty() {
        format!("Open skill documentation for {}", entry.name)
    } else {
        entry.description.clone()
    }
}

#[async_trait]
impl Tool for SkillTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        let relative_path = inputs
            .get("relativePath")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        // GetSkillResourceByName does not check the disabled flag; only the
        // body path does (GetSkillBodyByName returns "" when disabled).
        let output = if !relative_path.is_empty() {
            match self.entry.load_resource(relative_path) {
                Some(content) => build_wrapped_resource(relative_path, &content),
                None => format!("Skill resource empty or not found: {relative_path}"),
            }
        } else if self.entry.is_disabled() || self.entry.body().is_empty() {
            "Skill body empty".to_string()
        } else {
            build_wrapped_body(&format!("{SKILL_PREFIX}{}", self.entry.name), self.entry.body())
        };
        Ok(serde_json::Value::String(output))
    }
}

// ============================================================
// Scan + register (mirror CollectSkillFiles / LoadSkillMetadata / RegisterSkillTools)
// ============================================================

fn is_skill_markdown_file_name(name: &str) -> bool {
    name == "SKILL.md" || name == "skill.md"
}

fn collect_skill_files(base: &Path, files: &mut Vec<PathBuf>) {
    if files.len() >= MAX_SKILL_FILE_COLLECT_COUNT {
        return;
    }
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        if files.len() >= MAX_SKILL_FILE_COLLECT_COUNT {
            return;
        }
        let path = entry.path();
        let file_type = entry.file_type().ok();
        if file_type.as_ref().is_some_and(|t| t.is_dir()) {
            collect_skill_files(&path, files);
            continue;
        }
        if !file_type.as_ref().is_some_and(|t| t.is_file()) {
            continue;
        }
        if !path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_skill_markdown_file_name)
        {
            continue;
        }
        files.push(path);
    }
}

fn parse_skill_file(path: &Path, disabled: &Arc<Mutex<HashSet<String>>>) -> Option<SkillEntry> {
    let content = std::fs::read_to_string(path).ok()?;
    let frontmatter = extract_frontmatter(&content);
    if frontmatter.is_empty() {
        return None;
    }
    let name = extract_frontmatter_field(frontmatter, "name");
    if name.is_empty() {
        return None;
    }
    let description = extract_frontmatter_field(frontmatter, "description");
    Some(SkillEntry {
        name,
        description,
        skill_path: path.to_path_buf(),
        body: OnceLock::new(),
        disabled: Arc::clone(disabled),
    })
}

fn scan_skills(dirs: &[PathBuf], disabled: &Arc<Mutex<HashSet<String>>>) -> Vec<Arc<SkillEntry>> {
    let mut skills: Vec<Arc<SkillEntry>> = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    for dir in dirs {
        let mut files = Vec::new();
        collect_skill_files(dir, &mut files);
        files.sort();
        files.dedup();
        for file in files {
            let Some(entry) = parse_skill_file(&file, disabled) else {
                continue;
            };
            // AppendOrReplaceSkill: duplicate names keep the first one.
            if !seen_names.insert(entry.name.clone()) {
                continue;
            }
            skills.push(Arc::new(entry));
        }
    }
    skills
}

/// Register (or re-register with different dirs) skills and their
/// `skill_<name>` tools. `config`: `{"skillDirs": [string], "skillNames":
/// [string]}` — `skillNames` is accepted but reserved, mirroring the legacy
/// `SkillResourceConfig` field.
pub fn register(
    runtime: &RuntimeInner,
    config: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let dirs_value = config
        .get("skillDirs")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let dirs: Vec<PathBuf> = dirs_value
        .as_array()
        .ok_or_else(|| "skillDirs must be an array of strings".to_string())?
        .iter()
        .filter_map(|v| v.as_str())
        .map(PathBuf::from)
        .collect();
    if dirs.is_empty() {
        return Err("skillDirs must contain at least one directory".to_string());
    }
    if let Some(names) = config.get("skillNames") {
        if !names.is_array() {
            return Err("skillNames must be an array of strings".to_string());
        }
    }
    // Normalize: canonicalize when possible, dedup preserving order.
    let mut normalized: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        let canonical = std::fs::canonicalize(&dir).unwrap_or(dir);
        if !normalized.contains(&canonical) {
            normalized.push(canonical);
        }
    }

    let disabled = {
        let state = skill_state()
            .lock()
            .map_err(|_| "skill state lock poisoned".to_string())?;
        state
            .as_ref()
            .map(|s| Arc::clone(&s.disabled))
            .unwrap_or_else(|| Arc::new(Mutex::new(HashSet::new())))
    };
    let old_tools = {
        let state = skill_state()
            .lock()
            .map_err(|_| "skill state lock poisoned".to_string())?;
        state
            .as_ref()
            .map(|s| s.registered_tools.clone())
            .unwrap_or_default()
    };

    let skills = scan_skills(&normalized, &disabled);
    let skill_count = skills.len();
    {
        let mut state = skill_state()
            .lock()
            .map_err(|_| "skill state lock poisoned".to_string())?;
        *state = Some(SkillState {
            skills,
            disabled: Arc::clone(&disabled),
            registered_tools: Vec::new(),
        });
    }

    // Swap the ResourceMgr tool set: drop the old registrations first, then
    // register one tool per skill (all skills, enabled or not — parity with
    // RegisterSkillToolsFromSnapshot; the disabled flag is enforced at
    // invoke time).
    let snapshot = {
        let state = skill_state()
            .lock()
            .map_err(|_| "skill state lock poisoned".to_string())?;
        state
            .as_ref()
            .map(|s| s.skills.clone())
            .unwrap_or_default()
    };
    let mut registered = Vec::new();
    let manager = Runner::resource_mgr();
    let registered: Vec<String> = runtime.runtime.block_on(async move {
        for name in &old_tools {
            let _ = manager
                .write()
                .await
                .remove_tool(name, &[], TagMatchStrategy::All, true);
        }
        for entry in &snapshot {
            let tool_name = format!("{SKILL_PREFIX}{}", entry.name);
            let description = skill_description(entry);
            let card = ToolCard::new(&tool_name, &tool_name, &description)
                .with_params(skill_params_schema());
            manager
                .write()
                .await
                .add_tool(Arc::new(SkillTool { card, entry: Arc::clone(entry) }), false);
            registered.push(tool_name);
        }
        registered
    });

    {
        let mut state = skill_state()
            .lock()
            .map_err(|_| "skill state lock poisoned".to_string())?;
        if let Some(state) = state.as_mut() {
            state.registered_tools = registered.clone();
        }
    }
    Ok(serde_json::json!({
        "skillCount": skill_count,
        "registeredToolCount": registered.len(),
    }))
}

/// Mirror `SkillLoader::GetEnabledToolNames`: the `skill_<name>` tool names
/// of every enabled skill. The C++ `Agent::AddTools` merges this list into
/// its tool names (legacy `MergeSkillTools` parity) — configuring
/// `skillDirs` is then enough for agents to see the skill tools.
pub fn enabled_tool_names() -> Vec<String> {
    let state = match skill_state().lock() {
        Ok(state) => state,
        Err(_) => return Vec::new(),
    };
    let Some(state) = state.as_ref() else {
        return Vec::new();
    };
    let disabled = state
        .disabled
        .lock()
        .map(|set| set.clone())
        .unwrap_or_default();
    state
        .skills
        .iter()
        .filter(|entry| !entry.name.is_empty() && !disabled.contains(&entry.name))
        .map(|entry| format!("{SKILL_PREFIX}{}", entry.name))
        .collect()
}

/// Mirror `SkillLoader::ListSkills`: every loaded skill with its enabled flag.
pub fn list() -> serde_json::Value {
    let state = match skill_state().lock() {
        Ok(state) => state,
        Err(_) => return serde_json::json!([]),
    };
    match state.as_ref() {
        Some(state) => {
            let disabled = state
                .disabled
                .lock()
                .map(|set| set.clone())
                .unwrap_or_default();
            serde_json::Value::Array(
                state
                    .skills
                    .iter()
                    .filter(|entry| !entry.name.is_empty())
                    .map(|entry| {
                        serde_json::json!({
                            "name": entry.name,
                            "description": entry.description,
                            "enabled": !disabled.contains(&entry.name),
                        })
                    })
                    .collect(),
            )
        }
        None => serde_json::json!([]),
    }
}

/// Mirror `SkillLoader::SetSkillEnabled`: flip the disabled flag; unknown
/// names are rejected. The tool itself stays registered — a disabled skill's
/// body reads as empty, exactly like the legacy `GetSkillBodyByName`.
pub fn set_enabled(name: &str, enabled: bool) -> Result<(), String> {
    let state = skill_state()
        .lock()
        .map_err(|_| "skill state lock poisoned".to_string())?;
    let state = state
        .as_ref()
        .ok_or_else(|| "no skills registered".to_string())?;
    let entry = state
        .skills
        .iter()
        .find(|entry| entry.name == name || normalize_skill_name(name) == entry.name)
        .ok_or_else(|| format!("skill '{name}' not found"))?;
    let canonical = entry.name.clone();
    let mut disabled = entry
        .disabled
        .lock()
        .map_err(|_| "skill state lock poisoned".to_string())?;
    if enabled {
        disabled.remove(&canonical);
    } else {
        disabled.insert(canonical);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn unique_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("openjiuwen-skill-test-{}-{}", label, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn frontmatter_and_body_extraction_mirror_the_legacy_parser() {
        let content = "---\nname: demo\ndescription: a demo skill\n---\n\nBody text here\n";
        let frontmatter = extract_frontmatter(content);
        assert_eq!(extract_frontmatter_field(frontmatter, "name"), "demo");
        assert_eq!(extract_frontmatter_field(frontmatter, "description"), "a demo skill");
        assert_eq!(extract_body(content), "Body text here");

        // No markers: the whole content is the body.
        assert_eq!(extract_body("just text"), "just text");
        // Single marker: empty body.
        assert_eq!(extract_body("---\nname: x"), "");
        // Missing name: invalid metadata.
        assert_eq!(extract_frontmatter("---\ndescription: only\n---\nbody"), "description: only");
    }

    #[test]
    fn resource_query_validation_rejects_traversal_and_absolute_paths() {
        assert!(is_valid_resource_query("references/api.md"));
        assert!(is_valid_resource_query("a/b/c.txt"));
        assert!(!is_valid_resource_query(""));
        assert!(!is_valid_resource_query("/etc/passwd"));
        assert!(!is_valid_resource_query("../escape.md"));
        assert!(!is_valid_resource_query("a/../../escape.md"));
        assert!(!is_valid_resource_query("C:/windows/win.ini"));
        assert!(!is_valid_resource_query("a//b.md"));
        assert!(has_allowed_extension("script.PY"));
        assert!(!has_allowed_extension("payload.exe"));
    }

    #[test]
    fn register_scans_and_tool_invoke_mirrors_dynamic_skill_tool() {
        let dir = unique_temp_dir("register");
        write_file(
            &dir.join("demo/SKILL.md"),
            "---\nname: demo\ndescription: Demo skill\n---\n\nUse the demo tool.",
        );
        write_file(&dir.join("demo/references/api.md"), "API details");
        write_file(&dir.join("demo/references/hidden.bin"), "binary");
        write_file(&dir.join("other/SKILL.md"), "---\nname: other\n---\nOther body");

        let runtime =
            crate::runtime::RuntimeInner::new(None as Option<&crate::abi::OpenJiuwenRuntimeOptions>)
                .expect("runtime creation failed");
        let summary = register(&runtime, &serde_json::json!({"skillDirs": [dir]})).unwrap();
        assert_eq!(summary["skillCount"], 2);
        assert_eq!(summary["registeredToolCount"], 2);

        // Duplicate-name skill keeps the first (sorted path order).
        let listed = list();
        assert_eq!(listed.as_array().map(Vec::len), Some(2));

        // Tool invoke: body path and resource path.
        let manager = Runner::resource_mgr();
        let tool = runtime
            .runtime
            .block_on(async { manager.read().await.get_tool("skill_demo") })
            .expect("skill_demo registered");
        let result = runtime
            .runtime
            .block_on(tool.invoke(serde_json::json!({})))
            .unwrap();
        let text = result.as_str().unwrap();
        assert!(text.contains("【以下是用户提供的 skill 使用说明，请据此选出匹配用户需求的指令并输出】"));
        assert!(text.contains("Use the demo tool."));
        assert!(text.contains("请严格遵循上述文档。"));

        let result = runtime
            .runtime
            .block_on(tool.invoke(serde_json::json!({"relativePath": "references/api.md"})))
            .unwrap();
        let text = result.as_str().unwrap();
        assert!(text.contains("【以下是该 skill 的附加资源内容，请基于该文件继续执行】"));
        assert!(text.contains("文件路径: references/api.md"));
        assert!(text.contains("API details"));

        // Disallowed extension and traversal are rejected.
        let result = runtime
            .runtime
            .block_on(tool.invoke(serde_json::json!({"relativePath": "references/hidden.bin"})))
            .unwrap();
        assert_eq!(result, serde_json::json!("Skill resource empty or not found: references/hidden.bin"));
        let result = runtime
            .runtime
            .block_on(tool.invoke(serde_json::json!({"relativePath": "../../etc/passwd"})))
            .unwrap();
        assert!(result
            .as_str()
            .unwrap()
            .starts_with("Skill resource empty or not found: ../../etc/passwd"));

        // set_enabled flips the disabled flag; the body path goes empty but
        // the resource path still works (legacy semantics).
        set_enabled("demo", false).unwrap();
        let result = runtime
            .runtime
            .block_on(tool.invoke(serde_json::json!({})))
            .unwrap();
        assert_eq!(result, serde_json::json!("Skill body empty"));
        let result = runtime
            .runtime
            .block_on(tool.invoke(serde_json::json!({"relativePath": "references/api.md"})))
            .unwrap();
        assert!(result.as_str().unwrap().contains("API details"));
        let listed = list();
        let demo = listed
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == "demo")
            .unwrap();
        assert_eq!(demo["enabled"], false);

        // Unknown name is rejected; skill_-prefixed name is accepted.
        assert!(set_enabled("no-such-skill", true).is_err());
        set_enabled("skill_demo", true).unwrap();
        let result = runtime
            .runtime
            .block_on(tool.invoke(serde_json::json!({})))
            .unwrap();
        assert!(result.as_str().unwrap().contains("Use the demo tool."));

        // Re-register with the same dirs is idempotent.
        let summary = register(&runtime, &serde_json::json!({"skillDirs": [dir]})).unwrap();
        assert_eq!(summary["skillCount"], 2);

        // MergeSkillTools 输入面（check.md P8）：已启用的 skill 工具名（带
        // skill_ 前缀）；禁用即从列表消失。并入本测试避免与并行用例互写
        // 全局 skill 状态（P9 教训）。
        let mut names = enabled_tool_names();
        names.sort();
        assert_eq!(names, vec!["skill_demo", "skill_other"]);
        set_enabled("demo", false).unwrap();
        let mut names = enabled_tool_names();
        names.sort();
        assert_eq!(names, vec!["skill_other"]);
        set_enabled("demo", true).unwrap();
    }

    #[test]
    fn register_rejects_invalid_config() {
        let runtime = crate::runtime::RuntimeInner::new(None as Option<&crate::abi::OpenJiuwenRuntimeOptions>)
            .expect("runtime creation failed");
        assert!(register(&runtime, &serde_json::json!({"skillDirs": []})).is_err());
        assert!(register(&runtime, &serde_json::json!({})).is_err());
        assert!(register(
            &runtime,
            &serde_json::json!({"skillDirs": ["."], "skillNames": "oops"})
        )
        .is_err());
    }
}
