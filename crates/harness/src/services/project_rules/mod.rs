//! Deterministic rules, refreshed from content at each model boundary.
use crate::{
    runtime::*,
    services::workspace::{error, key, revision},
    tools::files::FileService,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuleSpec {
    pub filename: PathBuf,
    pub priority: i32,
    pub required: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuleEntry {
    pub source: PathBuf,
    pub scope: PathBuf,
    pub priority: i32,
    pub revision: String,
    pub content: String,
    pub omitted_bytes: usize,
    pub required: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectRulesSnapshot {
    pub workspace: WorkspaceBinding,
    pub entries: Vec<RuleEntry>,
    pub revision: String,
    pub truncated: bool,
}
#[derive(Clone)]
pub struct ProjectRulesProvider {
    files: FileService,
    specs: Vec<RuleSpec>,
    max_bytes: usize,
    contexts: Arc<Mutex<BTreeMap<String, ToolExecutionContext>>>,
}
impl ProjectRulesProvider {
    /// Filename and precedence are host/product policy. No implicit global files or includes.
    pub fn new(files: FileService, specs: Vec<RuleSpec>, max_bytes: usize) -> Result<Self> {
        if max_bytes == 0
            || specs.len() > 32
            || specs.iter().any(|s| {
                s.filename.is_absolute()
                    || s.filename
                        .components()
                        .any(|c| matches!(c, Component::ParentDir | Component::RootDir))
            })
        {
            return Err(error(ErrorKind::InvalidInput, "invalid rule policy"));
        }
        Ok(Self {
            files,
            specs,
            max_bytes,
            contexts: Arc::new(Mutex::new(BTreeMap::new())),
        })
    }
    pub fn bind(&self, ctx: ToolExecutionContext) -> Result<()> {
        self.files.workspace.snapshot(&ctx)?;
        let mut contexts = self.contexts.lock().unwrap();
        if let Some(old) = contexts.get(&key(&ctx.identity)) {
            if old.workspace != ctx.workspace {
                return Err(error(ErrorKind::Conflict, "rules run binding changed"));
            }
        }
        contexts.insert(key(&ctx.identity), ctx);
        Ok(())
    }
    fn load_entry(
        &self,
        ctx: &ToolExecutionContext,
        path: &Path,
        spec: &RuleSpec,
        entries: &mut Vec<RuleEntry>,
        seen: &mut std::collections::BTreeSet<PathBuf>,
        depth: usize,
    ) -> Result<()> {
        if depth > 8 || entries.len() >= 256 {
            return Err(error(
                ErrorKind::InvalidInput,
                "rule include limit exceeded",
            ));
        }
        let (source, bytes) = self.files.bytes(ctx, path)?;
        if !seen.insert(source.clone()) {
            return Ok(());
        }
        let raw = String::from_utf8(bytes.clone())
            .map_err(|_| error(ErrorKind::Unsupported, "rules must be UTF-8"))?
            .replace("\r\n", "\n");
        let Some(body) = scoped_content(&raw, &source, &ctx.workspace.cwd, &ctx.workspace.root)?
        else {
            return Ok(());
        };
        let mut kept = Vec::new();
        let mut includes = Vec::new();
        let mut fenced = false;
        for line in body.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                fenced = !fenced;
            }
            let include = if fenced {
                None
            } else {
                trimmed
                    .strip_prefix("@include ")
                    .or_else(|| trimmed.strip_prefix('@').filter(|s| !s.starts_with('@')))
            };
            if let Some(spec) = include {
                let spec = spec.trim().trim_matches('"').trim_matches('\'');
                let target = if let Some(rest) = spec.strip_prefix("~/") {
                    PathBuf::from(
                        std::env::var_os("HOME")
                            .ok_or_else(|| error(ErrorKind::InvalidInput, "home unavailable"))?,
                    )
                    .join(rest)
                } else {
                    source.parent().unwrap().join(spec)
                };
                // All includes pass the same binding boundary; no automatic external reads.
                let target = self.files.workspace.resolve(ctx, &target, true)?;
                if target.is_file() {
                    includes.push(target);
                }
            } else {
                kept.push(line);
            }
        }
        let content = kept.join("\n");
        entries.push(RuleEntry {
            source: source.clone(),
            scope: source
                .parent()
                .unwrap()
                .strip_prefix(&ctx.workspace.root)
                .unwrap_or(Path::new(""))
                .to_path_buf(),
            priority: spec.priority,
            revision: revision(&bytes),
            content,
            omitted_bytes: 0,
            required: spec.required,
        });
        for include in includes {
            self.load_entry(ctx, &include, spec, entries, seen, depth + 1)?;
        }
        Ok(())
    }
    pub fn load(
        &self,
        ctx: &ToolExecutionContext,
        directory: &Path,
    ) -> Result<ProjectRulesSnapshot> {
        let dir = self.files.workspace.resolve(ctx, directory, false)?;
        if !dir.is_dir() || !dir.starts_with(&ctx.workspace.root) {
            return Err(error(
                ErrorKind::InvalidInput,
                "rule scope must be a project directory",
            ));
        }
        let mut dirs = dir
            .ancestors()
            .take_while(|d| d.starts_with(&ctx.workspace.root))
            .collect::<Vec<_>>();
        dirs.reverse();
        let mut entries = vec![];
        for directory in dirs {
            for spec in &self.specs {
                let pattern = directory.join(&spec.filename);
                let paths = if pattern.file_name().is_some_and(|n| n == "*.md") {
                    let parent = pattern.parent().unwrap();
                    if !parent.exists() {
                        continue;
                    }
                    let parent = self.files.workspace.resolve(ctx, parent, false)?;
                    let mut paths = std::fs::read_dir(parent)
                        .map_err(|_| error(ErrorKind::Storage, "rules directory unavailable"))?
                        .take(257)
                        .map(|entry| {
                            entry
                                .map(|e| e.path())
                                .map_err(|_| error(ErrorKind::Storage, "rule discovery failed"))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    if paths.len() > 256 {
                        return Err(error(ErrorKind::InvalidInput, "too many rule files"));
                    }
                    paths.retain(|p| p.extension().is_some_and(|e| e == "md") && p.is_file());
                    paths.sort();
                    paths
                } else {
                    vec![pattern]
                };
                for path in paths {
                    if !path.exists() {
                        continue;
                    }
                    self.load_entry(
                        ctx,
                        &path,
                        spec,
                        &mut entries,
                        &mut std::collections::BTreeSet::new(),
                        0,
                    )?;
                }
            }
        }
        entries.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then(
                    a.scope
                        .components()
                        .count()
                        .cmp(&b.scope.components().count()),
                )
                .then(a.source.cmp(&b.source))
        });
        let required = entries
            .iter()
            .filter(|e| e.required)
            .map(|e| e.content.len())
            .sum::<usize>();
        if required > self.max_bytes {
            return Err(error(
                ErrorKind::InvalidInput,
                "required project rules exceed context budget",
            ));
        }
        let mut remaining = self.max_bytes - required;
        for entry in entries.iter_mut().filter(|e| !e.required) {
            if entry.content.len() > remaining {
                let mut n = remaining;
                while !entry.content.is_char_boundary(n) {
                    n -= 1;
                }
                entry.omitted_bytes = entry.content.len() - n;
                entry.content.truncate(n);
            }
            remaining -= entry.content.len();
        }
        let truncated = entries.iter().any(|e| e.omitted_bytes > 0);
        let rev = revision(&serde_json::to_vec(&entries).unwrap());
        Ok(ProjectRulesSnapshot {
            workspace: ctx.workspace.clone(),
            entries,
            revision: rev,
            truncated,
        })
    }
}
impl ContextStateProvider for ProjectRulesProvider {
    fn snapshot(&self, identity: &RunIdentity) -> Result<HashMap<String, Value>> {
        let ctx = self
            .contexts
            .lock()
            .unwrap()
            .get(&key(identity))
            .cloned()
            .ok_or_else(|| error(ErrorKind::NotFound, "rules context not bound"))?;
        let value = serde_json::to_value(self.load(&ctx, &ctx.workspace.cwd)?).unwrap();
        Ok(HashMap::from([("project_rules".into(), value)]))
    }
}

/// Strip YAML frontmatter and evaluate paths against the active cwd (Python code semantics).
pub fn scoped_content<'a>(
    raw: &'a str,
    source: &Path,
    cwd: &Path,
    root: &Path,
) -> Result<Option<&'a str>> {
    let Some(rest) = raw.strip_prefix("---\n") else {
        return Ok(Some(raw));
    };
    let Some(end) = rest.find("\n---") else {
        return Err(error(
            ErrorKind::InvalidInput,
            "unterminated rule frontmatter",
        ));
    };
    let meta: serde_json::Value = serde_yaml::from_str(&rest[..end])
        .map_err(|_| error(ErrorKind::InvalidInput, "invalid rule frontmatter"))?;
    let body = rest[end + 4..].trim_start_matches('\n');
    let patterns: Vec<&str> = match &meta["paths"] {
        serde_json::Value::String(s) => vec![s],
        serde_json::Value::Array(a) => a.iter().filter_map(|v| v.as_str()).collect(),
        serde_json::Value::Null => return Ok(Some(body)),
        _ => return Err(error(ErrorKind::InvalidInput, "invalid paths rule")),
    };
    let base = source
        .ancestors()
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n == ".jiuwen" || n == ".claude")
        })
        .and_then(|p| p.parent())
        .unwrap_or_else(|| {
            if source.starts_with(root) {
                source.parent().unwrap()
            } else {
                root
            }
        });
    let Ok(relative) = cwd.strip_prefix(base) else {
        return Ok(None);
    };
    let target = relative.to_string_lossy().replace('\\', "/");
    let candidates = vec![
        target.clone(),
        format!("{target}/"),
        format!("{target}/__dir__"),
        if target.is_empty() {
            ".".into()
        } else {
            target.clone()
        },
    ];
    Ok(patterns
        .iter()
        .any(|p| {
            candidates
                .iter()
                .any(|c| glob_matches(p.trim_start_matches("./"), c))
        })
        .then_some(body))
}
fn glob_matches(pattern: &str, value: &str) -> bool {
    let (p, v) = (pattern.as_bytes(), value.as_bytes());
    let (mut i, mut j, mut star, mut start) = (0, 0, None, 0);
    while j < v.len() {
        if i < p.len() && (p[i] == v[j] || p[i] == b'?') {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == b'*' {
            star = Some(i);
            i += 1;
            start = j;
        } else if let Some(s) = star {
            start += 1;
            j = start;
            i = s + 1;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == b'*' {
        i += 1;
    }
    i == p.len()
}

#[cfg(test)]
mod scoped_tests {
    use super::*;
    #[test]
    fn paths_are_evaluated_against_active_cwd_and_frontmatter_is_stripped() {
        let raw = "---\npaths: ['src/**']\n---\nRun source checks";
        let source = Path::new("/project/.jiuwen/rules/checks.md");
        let root = Path::new("/project");
        assert_eq!(
            scoped_content(raw, source, Path::new("/project/src"), root).unwrap(),
            Some("Run source checks")
        );
        assert_eq!(
            scoped_content(raw, source, Path::new("/project/docs"), root).unwrap(),
            None
        );
        assert_eq!(
            scoped_content("---\ninvalid", source, root, root)
                .unwrap_err()
                .kind,
            ErrorKind::InvalidInput
        );
    }
}
