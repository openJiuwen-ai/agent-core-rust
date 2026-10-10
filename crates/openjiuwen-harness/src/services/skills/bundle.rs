//! Bounded skill packages. Publication uses a single directory rename.
use crate::runtime::*;
use crate::services::workspace::{error, io, revision};
use serde::Serialize;
use serde_yaml::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
pub const MAX_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;
pub const MAX_FILES: usize = 5_000;
pub const MAX_BYTES: usize = 100 * 1024 * 1024;
pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_PATH_DEPTH: usize = 20;

#[derive(Clone, Debug, Serialize)]
pub struct InstalledSkillPackage {
    pub name: String,
    pub description: String,
    pub workspace_path: PathBuf,
    pub revision: String,
    pub resource_count: usize,
}
pub fn relative(path: &str) -> Result<()> {
    if path.is_empty()
        || path.len() > 512
        || path.contains('\\')
        || path.contains('\0')
        || path.split('/').count() > MAX_PATH_DEPTH
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
        || Path::new(path)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(error(
            ErrorKind::InvalidInput,
            "resource must be a relative path without traversal",
        ));
    }
    Ok(())
}
/// Caller validates SKILL.md metadata and holds its catalog mutation lock.
/// Existing entries are never overwritten, including incomplete directories.
pub fn install(root: &Path, name: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    relative(name)?;
    if name.contains('/')
        || name.starts_with('.')
        || name.len() > 80
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(error(
            ErrorKind::InvalidInput,
            "invalid skill directory name",
        ));
    }
    if files.len() > MAX_FILES
        || !files.contains_key("SKILL.md")
        || files.values().map(Vec::len).sum::<usize>() > MAX_BYTES
    {
        return Err(error(
            ErrorKind::InvalidInput,
            "invalid skill package budget or missing SKILL.md",
        ));
    }
    for (path, bytes) in files {
        relative(path)?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err(error(
                ErrorKind::InvalidInput,
                "skill resource exceeds file budget",
            ));
        }
    }
    let meta = fs::symlink_metadata(root).map_err(io)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(error(
            ErrorKind::InvalidInput,
            "skill root must be a directory",
        ));
    }
    let target = root.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(error(ErrorKind::Conflict, "skill package already exists"));
    }
    let stage = root.join(format!(".bundle-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&stage).map_err(io)?;
    let result = (|| {
        for (path, bytes) in files {
            let destination = stage.join(path);
            fs::create_dir_all(destination.parent().unwrap()).map_err(io)?;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(destination)
                .map_err(io)?;
            file.write_all(bytes).map_err(io)?;
            file.sync_all().map_err(io)?;
        }
        // Sync nested directories before publishing the entire package.
        fn sync_tree(path: &Path) -> Result<()> {
            for entry in fs::read_dir(path).map_err(io)? {
                let entry = entry.map_err(io)?;
                if entry.file_type().map_err(io)?.is_dir() {
                    sync_tree(&entry.path())?;
                }
            }
            sync_directory(path).map_err(io)
        }
        sync_tree(&stage)?;
        if fs::symlink_metadata(&target).is_ok() {
            return Err(error(ErrorKind::Conflict, "skill package already exists"));
        }
        fs::rename(&stage, target).map_err(io)?;
        sync_directory(root).map_err(io)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}

fn package_error(message: &str) -> RuntimeError {
    error(ErrorKind::InvalidInput, message)
}

fn storage_error(message: &str) -> RuntimeError {
    error(ErrorKind::Storage, message)
}

fn normalized_path(raw: &str) -> Result<(PathBuf, bool)> {
    if raw.is_empty()
        || raw.contains(['\\', '\0'])
        || raw.starts_with('/')
        || raw.as_bytes().get(1) == Some(&b':')
        || raw.len() > 4096
    {
        return Err(package_error(
            "SKILL_UNSAFE_PATH: ZIP contains an unsafe path",
        ));
    }
    let directory = raw.ends_with('/');
    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed
            .split('/')
            .any(|component| component.is_empty() || component == "." || component == "..")
    {
        return Err(package_error(
            "SKILL_UNSAFE_PATH: ZIP contains an unsafe path",
        ));
    }
    let path = Path::new(trimmed);
    let components = path.components().collect::<Vec<_>>();
    if components.len() > MAX_PATH_DEPTH
        || components
            .iter()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(package_error(
            "SKILL_UNSAFE_PATH: ZIP contains an unsafe path",
        ));
    }
    Ok((path.to_path_buf(), directory))
}

fn validate_mode(mode: Option<u32>, directory: bool) -> Result<()> {
    let Some(mode) = mode else { return Ok(()) };
    let kind = mode & 0o170000;
    if kind != 0 && kind != 0o100000 && !(directory && kind == 0o040000) {
        return Err(package_error(
            "SKILL_UNSAFE_PATH: ZIP links and special files are not allowed",
        ));
    }
    Ok(())
}

fn metadata(path: &Path) -> Result<(String, String, Vec<u8>)> {
    let bytes = fs::read(path).map_err(io)?;
    let raw = String::from_utf8(bytes.clone())
        .map_err(|_| package_error("SKILL_INVALID_METADATA: SKILL.md must be UTF-8"))?;
    let normalized = raw.replace("\r\n", "\n");
    let rest = normalized.strip_prefix("---\n").ok_or_else(|| {
        package_error("SKILL_INVALID_METADATA: SKILL.md must start with YAML frontmatter")
    })?;
    let head = if let Some((head, _)) = rest.split_once("\n---\n") {
        head
    } else if let Some(head) = rest.strip_suffix("\n---") {
        head
    } else {
        return Err(package_error(
            "SKILL_INVALID_METADATA: SKILL.md has unclosed YAML frontmatter",
        ));
    };
    let value: Value = serde_yaml::from_str(head)
        .map_err(|_| package_error("SKILL_INVALID_METADATA: invalid SKILL.md YAML"))?;
    let map = value
        .as_mapping()
        .ok_or_else(|| package_error("SKILL_INVALID_METADATA: SKILL.md YAML must be a mapping"))?;
    let string = |key: &str| {
        map.get(Value::String(key.into()))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                package_error(
                    "SKILL_INVALID_METADATA: SKILL.md YAML requires non-empty name and description",
                )
            })
    };
    let name = string("name")?;
    let description = string("description")?;
    if name.len() > 80
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(package_error("SKILL_INVALID_METADATA: invalid skill name"));
    }
    Ok((name, description, bytes))
}

fn sync_tree(path: &Path) -> Result<()> {
    for entry in fs::read_dir(path).map_err(io)? {
        let entry = entry.map_err(io)?;
        if entry.file_type().map_err(io)?.is_dir() {
            sync_tree(&entry.path())?;
        }
    }
    sync_directory(path).map_err(io)
}

fn sync_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        // Windows does not support opening a directory as a regular File for
        // sync_all(); file contents are already flushed individually above.
        let _ = path;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::File::open(path)?.sync_all()
    }
}

/// Validate, extract, and atomically publish one uploaded ZIP Skill package.
///
/// The archive may contain SKILL.md at its root or beneath wrapper directories,
/// but every file must belong to the single directory containing SKILL.md.
pub fn install_zip(root: &Path, zip_path: &Path, overwrite: bool) -> Result<InstalledSkillPackage> {
    let upload_size = fs::metadata(zip_path).map_err(io)?.len();
    if upload_size == 0 || upload_size > MAX_UPLOAD_BYTES {
        return Err(package_error("SKILL_FILE_TOO_LARGE: ZIP exceeds 50 MiB"));
    }
    let file = fs::File::open(zip_path).map_err(io)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|_| package_error("SKILL_INVALID_PACKAGE: invalid or unsupported ZIP"))?;

    let mut entries = Vec::with_capacity(archive.len());
    let mut files = BTreeSet::new();
    let mut folded_files = BTreeSet::new();
    let mut casefold = BTreeSet::new();
    let mut skill_files = Vec::new();
    let mut total = 0usize;
    let mut file_count = 0usize;
    for index in 0..archive.len() {
        let item = archive
            .by_index(index)
            .map_err(|_| package_error("SKILL_INVALID_PACKAGE: unreadable ZIP entry"))?;
        let (path, directory) = normalized_path(item.name())?;
        validate_mode(item.unix_mode(), directory)?;
        let key = path.to_string_lossy().to_lowercase();
        if !casefold.insert(key) {
            return Err(package_error(
                "SKILL_UNSAFE_PATH: ZIP contains duplicate or case-conflicting paths",
            ));
        }
        if !directory {
            file_count += 1;
            let size = usize::try_from(item.size()).unwrap_or(usize::MAX);
            if file_count > MAX_FILES || size > MAX_FILE_BYTES {
                return Err(package_error(
                    "SKILL_FILE_TOO_LARGE: ZIP file budget exceeded",
                ));
            }
            total = total
                .checked_add(size)
                .ok_or_else(|| package_error("SKILL_FILE_TOO_LARGE: ZIP size overflow"))?;
            if total > MAX_BYTES {
                return Err(package_error(
                    "SKILL_FILE_TOO_LARGE: ZIP expands beyond 100 MiB",
                ));
            }
            for parent in path.ancestors().skip(1) {
                if files.contains(parent) {
                    return Err(package_error(
                        "SKILL_UNSAFE_PATH: ZIP contains a file/directory collision",
                    ));
                }
            }
            files.insert(path.clone());
            folded_files.insert(path.to_string_lossy().to_lowercase());
            if path.file_name().is_some_and(|name| name == "SKILL.md") {
                skill_files.push(path.clone());
            }
        } else if files.contains(&path) {
            return Err(package_error(
                "SKILL_UNSAFE_PATH: ZIP contains a file/directory collision",
            ));
        }
        entries.push((index, path, directory));
    }
    if skill_files.len() != 1 {
        return Err(package_error(
            "SKILL_INVALID_PACKAGE: ZIP must contain exactly one SKILL.md",
        ));
    }
    let skill_root = skill_files[0]
        .parent()
        .unwrap_or(Path::new(""))
        .to_path_buf();
    if skill_root.components().count() > 1 {
        return Err(package_error(
            "SKILL_INVALID_PACKAGE: SKILL.md must be at the ZIP root or in one wrapper directory",
        ));
    }
    for (_, path, directory) in &entries {
        if !skill_root.as_os_str().is_empty() && !path.starts_with(&skill_root) {
            return Err(package_error(
                "SKILL_INVALID_PACKAGE: entries outside the Skill wrapper are not allowed",
            ));
        }
        if !*directory {
            for parent in path.ancestors().skip(1) {
                if folded_files.contains(&parent.to_string_lossy().to_lowercase()) {
                    return Err(package_error(
                        "SKILL_UNSAFE_PATH: ZIP contains a file/directory collision",
                    ));
                }
            }
        }
    }

    let stage = root.join(format!(".bundle-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&stage).map_err(io)?;
    let mut actual_total = 0usize;
    let extraction = (|| -> Result<()> {
        for (index, path, directory) in &entries {
            if !path.starts_with(&skill_root) {
                continue;
            }
            let relative = path.strip_prefix(&skill_root).unwrap();
            if relative.as_os_str().is_empty() {
                continue;
            }
            if relative
                .components()
                .next()
                .is_some_and(|part| part.as_os_str() == ".archive")
            {
                return Err(package_error(
                    "SKILL_RESERVED_PATH: Skill package must not contain root .archive",
                ));
            }
            let destination = stage.join(relative);
            if *directory {
                fs::create_dir_all(&destination).map_err(io)?;
                continue;
            }
            fs::create_dir_all(destination.parent().unwrap()).map_err(io)?;
            let mut source = archive
                .by_index(*index)
                .map_err(|_| package_error("SKILL_INVALID_PACKAGE: unreadable ZIP entry"))?;
            let mut target = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destination)
                .map_err(io)?;
            let mut copied = 0usize;
            let mut buffer = [0u8; 64 * 1024];
            loop {
                let read = source.read(&mut buffer).map_err(|_| {
                    package_error("SKILL_INVALID_PACKAGE: corrupt or encrypted ZIP entry")
                })?;
                if read == 0 {
                    break;
                }
                copied = copied.saturating_add(read);
                actual_total = actual_total.saturating_add(read);
                if copied > MAX_FILE_BYTES || actual_total > MAX_BYTES {
                    return Err(package_error(
                        "SKILL_FILE_TOO_LARGE: ZIP extraction budget exceeded",
                    ));
                }
                target.write_all(&buffer[..read]).map_err(io)?;
            }
            target.sync_all().map_err(io)?;
        }
        Ok(())
    })();
    if let Err(error) = extraction {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }

    let (name, description, skill_bytes) = match metadata(&stage.join("SKILL.md")) {
        Ok(value) => value,
        Err(error) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(error);
        }
    };
    if let Err(error) = sync_tree(&stage) {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }
    let target = root.join(&name);
    let existing = fs::symlink_metadata(&target).ok();
    if let Some(meta) = &existing {
        if meta.file_type().is_symlink() || !meta.is_dir() {
            let _ = fs::remove_dir_all(&stage);
            return Err(package_error("SKILL_UNSAFE_PATH: existing Skill is unsafe"));
        }
        if !overwrite {
            let _ = fs::remove_dir_all(&stage);
            return Err(error(
                ErrorKind::Conflict,
                "SKILL_ALREADY_EXISTS: skill already exists",
            ));
        }
    }

    let backup = root.join(format!(".bundle-backup-{}", uuid::Uuid::new_v4()));
    if existing.is_some() {
        if fs::rename(&target, &backup).is_err() {
            let _ = fs::remove_dir_all(&stage);
            return Err(storage_error("skill backup failed"));
        }
    }
    if let Err(publish_error) = fs::rename(&stage, &target) {
        if existing.is_some() {
            let _ = fs::rename(&backup, &target);
        }
        let _ = fs::remove_dir_all(&stage);
        return Err(storage_error(&format!(
            "skill publish failed: {publish_error}"
        )));
    }
    if sync_directory(root).is_err() {
        if existing.is_some() {
            let failed = root.join(format!(".bundle-failed-{}", uuid::Uuid::new_v4()));
            if fs::rename(&target, &failed).is_ok() {
                let _ = fs::rename(&backup, &target);
                let _ = fs::remove_dir_all(&failed);
            }
        } else {
            let _ = fs::remove_dir_all(&target);
        }
        let _ = sync_directory(root);
        return Err(storage_error("skill publication sync failed"));
    }
    if existing.is_some() {
        let _ = fs::remove_dir_all(&backup);
        let _ = sync_directory(root);
    }
    Ok(InstalledSkillPackage {
        name,
        description,
        workspace_path: target,
        revision: revision(&skill_bytes),
        resource_count: file_count.saturating_sub(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn sandbox() -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("jiuwen-skill-zip-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        path
    }

    fn archive(root: &Path, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = root.join(name);
        let file = fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .unix_permissions(0o100644);
        for (entry, bytes) in entries {
            zip.start_file(*entry, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    fn skill(name: &str, description: &str) -> Vec<u8> {
        format!("---\nname: {name}\ndescription: {description}\n---\n# Skill\n").into_bytes()
    }

    #[test]
    fn imports_root_and_wrapped_packages_with_resources() {
        let temp = sandbox();
        let skills = temp.join("skills");
        fs::create_dir(&skills).unwrap();
        let root_md = skill("root_skill", "根目录技能");
        let root_zip = archive(
            &temp,
            "root.zip",
            &[("SKILL.md", &root_md), ("资料/图.bin", &[0, 1, 2, 255])],
        );
        let installed = install_zip(&skills, &root_zip, false).unwrap();
        assert_eq!(installed.name, "root_skill");
        assert_eq!(installed.description, "根目录技能");
        assert_eq!(installed.resource_count, 1);
        assert_eq!(
            fs::read(skills.join("root_skill/资料/图.bin")).unwrap(),
            [0, 1, 2, 255]
        );

        let wrapped_md = skill("wrapped", "wrapped package");
        let wrapped_zip = archive(
            &temp,
            "wrapped.ZIP",
            &[
                ("wrapper/SKILL.md", &wrapped_md),
                ("wrapper/readme.txt", b"ok"),
            ],
        );
        install_zip(&skills, &wrapped_zip, false).unwrap();
        assert_eq!(fs::read(skills.join("wrapped/readme.txt")).unwrap(), b"ok");
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn conflict_preserves_old_skill_and_overwrite_replaces_it() {
        let temp = sandbox();
        let skills = temp.join("skills");
        fs::create_dir(&skills).unwrap();
        let old_md = skill("demo", "old");
        let old_zip = archive(
            &temp,
            "old.zip",
            &[("SKILL.md", &old_md), ("old.txt", b"old")],
        );
        install_zip(&skills, &old_zip, false).unwrap();

        let new_md = skill("demo", "new");
        let new_zip = archive(
            &temp,
            "new.zip",
            &[("SKILL.md", &new_md), ("new.txt", b"new")],
        );
        let error = install_zip(&skills, &new_zip, false).unwrap_err();
        assert!(error.message.starts_with("SKILL_ALREADY_EXISTS:"));
        assert!(skills.join("demo/old.txt").exists());

        let installed = install_zip(&skills, &new_zip, true).unwrap();
        assert_eq!(installed.description, "new");
        assert!(!skills.join("demo/old.txt").exists());
        assert_eq!(fs::read(skills.join("demo/new.txt")).unwrap(), b"new");
        assert!(fs::read_dir(&skills).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".bundle-")));
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn rejects_invalid_metadata_and_package_layouts() {
        let cases: Vec<(&str, Vec<(&str, Vec<u8>)>, &str)> = vec![
            (
                "missing.zip",
                vec![("readme.md", b"no skill".to_vec())],
                "SKILL_INVALID_PACKAGE",
            ),
            (
                "multiple.zip",
                vec![
                    ("SKILL.md", skill("one", "one")),
                    ("nested/SKILL.md", skill("two", "two")),
                ],
                "SKILL_INVALID_PACKAGE",
            ),
            (
                "yaml.zip",
                vec![("SKILL.md", b"# no frontmatter".to_vec())],
                "SKILL_INVALID_METADATA",
            ),
            (
                "nested-wrapper.zip",
                vec![("one/two/SKILL.md", skill("nested", "bad wrapper"))],
                "SKILL_INVALID_PACKAGE",
            ),
            (
                "outside.zip",
                vec![
                    ("one/SKILL.md", skill("outside", "outside")),
                    ("elsewhere/file", b"bad".to_vec()),
                ],
                "SKILL_INVALID_PACKAGE",
            ),
            (
                "archive.zip",
                vec![
                    ("SKILL.md", skill("reserved", "reserved")),
                    (".archive/index", b"{}".to_vec()),
                ],
                "SKILL_RESERVED_PATH",
            ),
        ];
        for (filename, entries, expected) in cases {
            let temp = sandbox();
            let skills = temp.join("skills");
            fs::create_dir(&skills).unwrap();
            let refs = entries
                .iter()
                .map(|(name, bytes)| (*name, bytes.as_slice()))
                .collect::<Vec<_>>();
            let zip = archive(&temp, filename, &refs);
            let error = install_zip(&skills, &zip, false).unwrap_err();
            assert!(
                error.message.starts_with(expected),
                "{}: {}",
                filename,
                error.message
            );
            assert_eq!(fs::read_dir(&skills).unwrap().count(), 0);
            fs::remove_dir_all(temp).unwrap();
        }
    }

    #[test]
    fn rejects_traversal_case_conflicts_and_file_directory_collisions() {
        let cases: Vec<(&str, Vec<(&str, Vec<u8>)>)> = vec![
            (
                "traversal.zip",
                vec![
                    ("SKILL.md", skill("bad", "bad")),
                    ("../escape", b"bad".to_vec()),
                ],
            ),
            (
                "case.zip",
                vec![
                    ("SKILL.md", skill("bad", "bad")),
                    ("Readme", b"a".to_vec()),
                    ("README", b"b".to_vec()),
                ],
            ),
            (
                "collision.zip",
                vec![
                    ("SKILL.md", skill("bad", "bad")),
                    ("assets", b"a".to_vec()),
                    ("ASSETS/file", b"b".to_vec()),
                ],
            ),
            (
                "windows-absolute.zip",
                vec![
                    ("SKILL.md", skill("bad", "bad")),
                    ("C:/escape", b"bad".to_vec()),
                ],
            ),
        ];
        for (filename, entries) in cases {
            let temp = sandbox();
            let skills = temp.join("skills");
            fs::create_dir(&skills).unwrap();
            let refs = entries
                .iter()
                .map(|(name, bytes)| (*name, bytes.as_slice()))
                .collect::<Vec<_>>();
            let zip = archive(&temp, filename, &refs);
            let error = install_zip(&skills, &zip, false).unwrap_err();
            assert!(
                error.message.starts_with("SKILL_UNSAFE_PATH:"),
                "{}: {}",
                filename,
                error.message
            );
            assert!(!temp.join("escape").exists());
            fs::remove_dir_all(temp).unwrap();
        }
    }

    #[test]
    fn rejects_zip_symlinks() {
        let temp = sandbox();
        let skills = temp.join("skills");
        fs::create_dir(&skills).unwrap();
        let path = temp.join("symlink.zip");
        let file = fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let regular = SimpleFileOptions::default().unix_permissions(0o100644);
        zip.start_file("SKILL.md", regular).unwrap();
        zip.write_all(&skill("bad", "bad")).unwrap();
        zip.add_symlink("link", "outside", SimpleFileOptions::default())
            .unwrap();
        zip.finish().unwrap();
        let error = install_zip(&skills, &path, false).unwrap_err();
        assert!(error.message.starts_with("SKILL_UNSAFE_PATH:"));
        assert_eq!(fs::read_dir(&skills).unwrap().count(), 0);
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn enforces_upload_count_size_and_depth_budgets() {
        let temp = sandbox();
        let skills = temp.join("skills");
        fs::create_dir(&skills).unwrap();

        let oversized_upload = temp.join("oversized.zip");
        let file = fs::File::create(&oversized_upload).unwrap();
        file.set_len(MAX_UPLOAD_BYTES + 1).unwrap();
        assert!(install_zip(&skills, &oversized_upload, false)
            .unwrap_err()
            .message
            .starts_with("SKILL_FILE_TOO_LARGE:"));

        let too_many = temp.join("too-many.zip");
        let file = fs::File::create(&too_many).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        zip.start_file("SKILL.md", options).unwrap();
        zip.write_all(&skill("many", "many files")).unwrap();
        for index in 0..MAX_FILES {
            zip.start_file(format!("resources/{index}"), options)
                .unwrap();
        }
        zip.finish().unwrap();
        assert!(install_zip(&skills, &too_many, false)
            .unwrap_err()
            .message
            .starts_with("SKILL_FILE_TOO_LARGE:"));

        let deep_name = format!("{}/file", vec!["directory"; MAX_PATH_DEPTH].join("/"));
        let deep_md = skill("deep", "deep path");
        let deep = archive(
            &temp,
            "deep.zip",
            &[("SKILL.md", &deep_md), (&deep_name, b"deep")],
        );
        assert!(install_zip(&skills, &deep, false)
            .unwrap_err()
            .message
            .starts_with("SKILL_UNSAFE_PATH:"));

        let large = temp.join("large.zip");
        let file = fs::File::create(&large).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let compressed =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("SKILL.md", compressed).unwrap();
        zip.write_all(&skill("large", "large resource")).unwrap();
        zip.start_file("large.bin", compressed).unwrap();
        let zeros = [0u8; 64 * 1024];
        for _ in 0..=(MAX_FILE_BYTES / zeros.len()) {
            zip.write_all(&zeros).unwrap();
        }
        zip.finish().unwrap();
        assert!(install_zip(&skills, &large, false)
            .unwrap_err()
            .message
            .starts_with("SKILL_FILE_TOO_LARGE:"));

        assert_eq!(fs::read_dir(&skills).unwrap().count(), 0);
        fs::remove_dir_all(temp).unwrap();
    }
}
