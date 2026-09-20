pub mod bundle;
pub mod mcp;
use crate::{
    runtime::*,
    services::workspace::{error, io, revision},
    tools::files::FileService,
};
use openjiuwen_core::single_agent::skills::SkillManager;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillEntry {
    pub name: String,
    pub description: String,
    pub source: PathBuf,
    pub revision: String,
}
#[derive(Clone)]
pub struct SkillsService {
    files: FileService,
    roots: Vec<PathBuf>,
}
impl SkillsService {
    pub fn new(files: FileService, roots: Vec<PathBuf>) -> Self {
        Self { files, roots }
    }
    pub fn discover(&self, ctx: &ToolExecutionContext) -> Result<Vec<SkillEntry>> {
        let mut manager = SkillManager::new(ctx.identity.session_id.clone());
        let mut entries = vec![];
        for root in &self.roots {
            let root = self.files.workspace.resolve(ctx, root, false)?;
            let mut dirs = vec![];
            for entry in fs::read_dir(&root).map_err(io)? {
                if dirs.len() >= 512 {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "skill discovery budget exceeded",
                    ));
                }
                let entry = entry.map_err(io)?;
                if !entry.file_name().to_string_lossy().starts_with('.')
                    && entry.file_type().map_err(io)?.is_dir()
                {
                    dirs.push(entry.path());
                }
            }
            dirs.sort();
            for dir in dirs {
                let source = dir.join("SKILL.md");
                if !source.exists() {
                    continue;
                }
                let metadata = fs::symlink_metadata(&source).map_err(io)?;
                if metadata.file_type().is_symlink() || !metadata.is_file() {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "skill definition must be a regular file without links",
                    ));
                }
                let (source, bytes) = self.files.bytes(ctx, &source)?;
                if bytes.len() > 128 * 1024 {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "skill metadata exceeds budget",
                    ));
                }
                manager.register_path(&dir, Some(&ctx.identity.session_id), false);
                let skill = manager
                    .find_skill_by_directory(&dir.to_string_lossy())
                    .ok_or_else(|| {
                        error(
                            ErrorKind::InvalidInput,
                            "skill registration failed or duplicate name",
                        )
                    })?;
                entries.push(SkillEntry {
                    name: skill.name().into(),
                    description: skill.description().into(),
                    source,
                    revision: revision(&bytes),
                });
            }
        }
        Ok(entries)
    }
    fn selected(
        &self,
        ctx: &ToolExecutionContext,
        name: &str,
        expected: &str,
    ) -> Result<SkillEntry> {
        let entry = self
            .discover(ctx)?
            .into_iter()
            .find(|s| s.name == name)
            .ok_or_else(|| error(ErrorKind::NotFound, "skill not found"))?;
        if entry.revision != expected {
            return Err(error(ErrorKind::Conflict, "skill changed; refresh catalog"));
        }
        Ok(entry)
    }
    pub fn resources(
        &self,
        ctx: &ToolExecutionContext,
        name: &str,
        expected: &str,
    ) -> Result<Vec<SkillResource>> {
        let entry = self.selected(ctx, name, expected)?;
        let root = entry.source.parent().unwrap();
        let mut pending = vec![root.to_path_buf()];
        let mut resources = vec![];
        let mut total = 0;
        let mut visited = 0;
        while let Some(dir) = pending.pop() {
            for item in fs::read_dir(dir).map_err(io)? {
                visited += 1;
                if visited > bundle::MAX_FILES.saturating_mul(bundle::MAX_PATH_DEPTH + 1) {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "skill directory budget exceeded",
                    ));
                }
                let item = item.map_err(io)?;
                let kind = item.file_type().map_err(io)?;
                if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "skill resources cannot be links or special files",
                    ));
                }
                if kind.is_dir() {
                    pending.push(item.path());
                    continue;
                }
                let path = item.path();
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .ok_or_else(|| {
                        error(ErrorKind::Unsupported, "skill resource path must be UTF-8")
                    })?
                    .to_owned();
                bundle::relative(&relative)?;
                let (_, bytes) = self.files.bytes(ctx, &path)?;
                total += bytes.len();
                if resources.len() >= bundle::MAX_FILES
                    || total > bundle::MAX_BYTES
                    || bytes.len() > bundle::MAX_FILE_BYTES
                {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "skill resource budget exceeded",
                    ));
                }
                resources.push(SkillResource {
                    path: relative,
                    bytes: bytes.len(),
                    revision: revision(&bytes),
                });
            }
        }
        resources.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(resources)
    }
    pub fn read_resource(
        &self,
        ctx: &ToolExecutionContext,
        name: &str,
        expected: &str,
        path: &str,
        resource_revision: &str,
    ) -> Result<String> {
        bundle::relative(path)?;
        let entry = self.selected(ctx, name, expected)?;
        let root = entry.source.parent().unwrap();
        let mut candidate = root.to_path_buf();
        for part in std::path::Path::new(path).components() {
            candidate.push(part);
            let meta = fs::symlink_metadata(&candidate).map_err(io)?;
            if meta.file_type().is_symlink() {
                return Err(error(
                    ErrorKind::InvalidInput,
                    "skill resource cannot be a link",
                ));
            }
        }
        let (_, bytes) = self.files.bytes(ctx, &candidate)?;
        if bytes.len() > 1024 * 1024 {
            return Err(error(
                ErrorKind::InvalidInput,
                "skill resource exceeds budget",
            ));
        }
        if revision(&bytes) != resource_revision {
            return Err(error(
                ErrorKind::Conflict,
                "skill resource changed; refresh resources",
            ));
        }
        String::from_utf8(bytes)
            .map_err(|_| error(ErrorKind::Unsupported, "resource is binary; use file tools"))
    }
    pub fn read(&self, ctx: &ToolExecutionContext, name: &str, expected: &str) -> Result<String> {
        let entry = self
            .discover(ctx)?
            .into_iter()
            .find(|s| s.name == name)
            .ok_or_else(|| error(ErrorKind::NotFound, "skill not found"))?;
        let (_, bytes) = self.files.bytes(ctx, &entry.source)?;
        if revision(&bytes) != expected {
            return Err(error(ErrorKind::Conflict, "skill changed; refresh catalog"));
        }
        String::from_utf8(bytes).map_err(|_| error(ErrorKind::Unsupported, "skill must be UTF-8"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillResource {
    pub path: String,
    pub bytes: usize,
    pub revision: String,
}
