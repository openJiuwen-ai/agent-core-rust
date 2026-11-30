//! `RemoteSkillUtil`：GitHub 远程技能拉取 / 搜索，及配套 DTO 与纯逻辑 helper。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::skills::{GitHubError, GitHubTree};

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
