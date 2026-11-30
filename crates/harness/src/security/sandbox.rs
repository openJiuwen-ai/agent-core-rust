use crate::{
    runtime::{ErrorKind, Result, ToolExecutionContext},
    services::workspace::{error, io, WorkspaceService},
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
/// OS process containment, shared by Shell/Git/search, LSP and MCP.
/// Files remain mediated by WorkspaceService; roots are immutable host configuration.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxPolicy {
    pub executable: PathBuf,
    #[serde(default)]
    pub read_roots: Vec<PathBuf>,
    #[serde(default)]
    pub write_roots: Vec<PathBuf>,
    #[serde(default)]
    pub network: bool,
}
impl SandboxPolicy {
    pub fn validate(&self) -> Result<()> {
        let expected = if cfg!(target_os = "macos") {
            Path::new("/usr/bin/sandbox-exec")
        } else if cfg!(target_os = "linux") {
            Path::new("/usr/bin/bwrap")
        } else {
            return Err(error(
                ErrorKind::Unsupported,
                "sandbox platform unsupported",
            ));
        };
        if self.executable != expected
            || !self.executable.is_file()
            || self.read_roots.len() > 64
            || self.write_roots.len() > 16
            || self.read_roots.iter().chain(&self.write_roots).any(|p| {
                !p.is_absolute()
                    || !p.is_dir()
                    || p.canonicalize().is_ok_and(|p| p == Path::new("/"))
            })
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "invalid OS sandbox configuration",
            ));
        }
        Ok(())
    }
    pub fn wrap(
        &self,
        ctx: &ToolExecutionContext,
        program: &Path,
        args: &[String],
    ) -> Result<(PathBuf, Vec<String>)> {
        self.validate()?;
        let mut reads = self
            .read_roots
            .iter()
            .map(|p| p.canonicalize().map_err(io))
            .collect::<Result<Vec<_>>>()?;
        let mut writes = self
            .write_roots
            .iter()
            .map(|p| p.canonicalize().map_err(io))
            .collect::<Result<Vec<_>>>()?;
        writes.extend([
            ctx.workspace.root.clone(),
            ctx.workspace.data_dir.clone(),
            ctx.workspace.temp_dir.clone(),
        ]);
        reads.extend(
            [
                PathBuf::from("/usr"),
                PathBuf::from("/bin"),
                PathBuf::from("/System"),
                PathBuf::from("/Library"),
                PathBuf::from("/lib"),
                PathBuf::from("/lib64"),
            ]
            .into_iter()
            .filter(|p| p.exists()),
        );
        reads.extend(writes.clone());
        if cfg!(target_os = "macos") {
            let quote = |p: &Path| serde_json::to_string(&p.to_string_lossy()).unwrap();
            let mut profile=String::from("(version 1)(deny default)(import \"system.sb\")(allow process*)(allow sysctl-read)(allow mach-lookup)(allow file-read-metadata)(allow file-read* (literal \"/dev/null\") (literal \"/dev/urandom\") (literal \"/dev/random\"))(allow file-write* (literal \"/dev/null\"))");
            for path in reads {
                profile.push_str(&format!("(allow file-read* (subpath {}))", quote(&path)));
            }
            for path in writes {
                profile.push_str(&format!("(allow file-write* (subpath {}))", quote(&path)));
            }
            if self.network {
                profile.push_str("(allow network*)");
            }
            let mut wrapped = vec!["-p".into(), profile, program.to_string_lossy().into_owned()];
            wrapped.extend_from_slice(args);
            Ok((self.executable.clone(), wrapped))
        } else {
            let mut wrapped = vec![
                "--die-with-parent".into(),
                "--new-session".into(),
                "--unshare-all".into(),
                "--proc".into(),
                "/proc".into(),
                "--dev".into(),
                "/dev".into(),
            ];
            if self.network {
                wrapped.push("--share-net".into());
            }
            reads.sort();
            reads.dedup();
            writes.sort();
            writes.dedup();
            for path in reads {
                if !writes.contains(&path) {
                    wrapped.extend([
                        "--ro-bind".into(),
                        path.to_string_lossy().into_owned(),
                        path.to_string_lossy().into_owned(),
                    ]);
                }
            }
            for path in writes {
                wrapped.extend([
                    "--bind".into(),
                    path.to_string_lossy().into_owned(),
                    path.to_string_lossy().into_owned(),
                ]);
            }
            wrapped.extend([
                "--chdir".into(),
                ctx.workspace.cwd.to_string_lossy().into_owned(),
                "--".into(),
                program.to_string_lossy().into_owned(),
            ]);
            wrapped.extend_from_slice(args);
            Ok((self.executable.clone(), wrapped))
        }
    }
}
impl WorkspaceService {
    pub fn with_sandbox(self, policy: SandboxPolicy) -> Result<Self> {
        policy.validate()?;
        *self.sandbox.lock().unwrap() = Some(policy);
        Ok(self)
    }
    pub fn command(
        &self,
        ctx: &ToolExecutionContext,
        program: &Path,
        args: &[String],
    ) -> Result<(PathBuf, Vec<String>)> {
        self.snapshot(ctx)?;
        match self.sandbox.lock().unwrap().as_ref() {
            Some(policy) => policy.wrap(ctx, program, args),
            None => Ok((program.to_path_buf(), args.to_vec())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbitrary_launcher_is_rejected_without_local_fallback() {
        let policy = SandboxPolicy {
            executable: "/bin/sh".into(),
            read_roots: vec![],
            write_roots: vec![],
            network: false,
        };
        assert!(policy.validate().is_err());
    }
}
