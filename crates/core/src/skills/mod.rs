//! 技能知识与资产面（第 1 层，恒在）。
//!
//! 2026-11-01（C03b）从 `single_agent/skills.rs` 整体下沉：crate 内依赖只有
//! `common`（`BaseError` 桥接）。本模块不含执行面（无 `Tool::invoke`），因此
//! **不并入 `tools`**；对外仍只经 `agents::skills::*` 转发（历史公开路径），
//! 本批不开 `openjiuwen_core::skills` 根门面。
//!
//! 镜像 Java `com.openjiuwen.core.singleagent.skills`（6 类），文件按主类型拆分：
//! `Skill` / `GitHubTree` / `GitHubError` / `SkillManager` / `RemoteSkillUtil` / `SkillUtil`。

mod github_error;
mod github_tree;
mod remote_skill_util;
mod skill;
mod skill_manager;
mod skill_util;

pub use github_error::GitHubError;
pub use github_tree::GitHubTree;
// 只转呼 `RemoteSkillUtil` 本身：原 `single_agent/skills.rs` 里同列的
// `build_query` / `normalize_directory` / `GitHubBlob` / `SearchResult` /
// `SkillFile` 是 `remote_skill_util` 的内部构件，crate 内外均零命名消费者
// （`single_agent` 是私有模块，本模块对外也只经 `agents::skills` 转发四型）。
pub use remote_skill_util::RemoteSkillUtil;
pub use skill::Skill;
pub use skill_manager::SkillManager;
pub use skill_util::SkillUtil;

/// 用例共享的临时目录夹具（无 `tempfile` dev-dep）。
#[cfg(test)]
pub(crate) mod test_support {
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Unique temp dir per test (avoids a `tempfile` dev-dep). Each call
    /// increments a counter to guarantee non-colliding paths.
    pub(crate) fn temp_test_dir() -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("ojiuwen-skills-{}-{}", pid, n));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// RAII guard that removes the test dir on drop.
    pub(crate) struct TmpGuard(pub(crate) PathBuf);

    impl Drop for TmpGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Write `<dir>/<name>/SKILL.md` and return its path.
    pub(crate) fn tmp_skill_md(dir: &Path, name: &str, content: &str) -> PathBuf {
        let skill_dir = dir.join(name);
        fs::create_dir_all(&skill_dir).unwrap();
        let path = skill_dir.join("SKILL.md");
        let mut f = fs::File::create(&path).unwrap();
        f.write_all(content.as_bytes()).unwrap();
        path
    }
}
