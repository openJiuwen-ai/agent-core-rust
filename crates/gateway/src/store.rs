use crate::{model::State, Error, Result};
use fs2::FileExt;
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// One Host owns the entire state file. Keep this Arc alive until all services
/// have stopped. No model/network operations run inside a file transaction.
pub struct FileGatewayStore {
    path: PathBuf,
    state: Mutex<State>,
    _owner: File,
    services: Mutex<BTreeSet<&'static str>>,
}
pub(crate) struct ServiceLease {
    store: Arc<FileGatewayStore>,
    kind: &'static str,
}
impl Drop for ServiceLease {
    fn drop(&mut self) {
        if let Ok(mut s) = self.store.services.lock() {
            s.remove(self.kind);
        }
    }
}
impl FileGatewayStore {
    pub(crate) fn service_active(&self, kind: &'static str) -> Result<bool> {
        Ok(self
            .services
            .lock()
            .map_err(|_| Error::Service("service mutex poisoned".into()))?
            .contains(kind))
    }
    pub(crate) fn claim_service(self: &Arc<Self>, kind: &'static str) -> Result<ServiceLease> {
        let mut services = self
            .services
            .lock()
            .map_err(|_| Error::Service("service mutex poisoned".into()))?;
        if !services.insert(kind) {
            return Err(Error::Conflict(format!("{kind} service already active")));
        }
        Ok(ServiceLease {
            store: self.clone(),
            kind,
        })
    }
    pub fn default_path() -> Result<PathBuf> {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .ok_or_else(|| Error::Invalid("user home missing; provide an explicit path".into()))?;
        Ok(PathBuf::from(home)
            .join(".jiuwen-core")
            .join("cron_jobs.json"))
    }
    pub fn open_exclusive(path: impl AsRef<Path>) -> Result<Self> {
        let path = std::path::absolute(path.as_ref())?;
        let parent = path
            .parent()
            .ok_or_else(|| Error::Invalid("state path has no parent".into()))?;
        std::fs::create_dir_all(parent)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("json.lock"))?;
        lock.try_lock_exclusive().map_err(|e| {
            Error::Conflict(format!("state is already owned or cannot be locked: {e}"))
        })?;
        let state = if path.exists() {
            if path.metadata()?.len() > 16 * 1024 * 1024 {
                return Err(Error::Invalid("state file exceeds MVP 16 MiB limit".into()));
            }
            serde_json::from_slice::<State>(&std::fs::read(&path)?)?
        } else {
            State::default()
        };
        if state.schema_version != 1 {
            return Err(Error::Invalid(
                "unsupported state schema; file retained".into(),
            ));
        }
        for (key, w) in &state.work {
            w.binding.validate()?;
            if key != &w.id || w.identity.run_id != w.id {
                return Err(Error::Invalid("invalid persisted work identity".into()));
            }
        }
        let store = Self {
            path,
            state: Mutex::new(state),
            _owner: lock,
            services: Mutex::new(BTreeSet::new()),
        };
        if !store.path.exists() {
            store.update(|_| Ok(()))?;
        }
        Ok(store)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn snapshot(&self) -> Result<State> {
        self.read(Clone::clone)
    }
    /// A short, synchronous projection; never hold this lock across IO or await.
    pub(crate) fn read<T>(&self, f: impl FnOnce(&State) -> T) -> Result<T> {
        let guard = self
            .state
            .lock()
            .map_err(|_| Error::Service("state mutex poisoned".into()))?;
        Ok(f(&guard))
    }
    pub(crate) fn update<T>(&self, f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| Error::Service("state mutex poisoned".into()))?;
        let mut next = guard.clone();
        let result = f(&mut next)?;
        if serde_json::to_vec(&next)? == serde_json::to_vec(&*guard)? && self.path.exists() {
            return Ok(result);
        }
        next.revision = next
            .revision
            .checked_add(1)
            .ok_or_else(|| Error::Conflict("revision exhausted".into()))?;
        let bytes = serde_json::to_vec_pretty(&next)?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(Error::Invalid(
                "state exceeds MVP 16 MiB limit; archive terminal history".into(),
            ));
        }
        let parent = self.path.parent().expect("absolute path");
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.path).map_err(|e| Error::Io(e.error))?;
        // Once replaced, memory must reflect the visible file even if the
        // directory sync fails. Caller must treat such an error as uncertain.
        *guard = next;
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        Ok(result)
    }
}
