//! Account-scoped atomic state, independent of the shared Channel/Cron schema.
use crate::{Error, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Account {
    pub token: String,
    pub bot_id: String,
    pub base_url: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Context {
    pub token: String,
    pub updated_at: i64,
    pub generation: String,
    pub budget: u32,
    pub blocked: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Progress {
    pub fingerprint: String,
    pub offset: usize,
    pub in_flight: bool,
    pub expires_at: i64,
    pub complete: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct State {
    pub schema_version: u32,
    pub instance_id: String,
    pub account: Option<Account>,
    pub login_required: bool,
    pub bindings: BTreeMap<String, String>,
    pub cursor: String,
    pub contexts: BTreeMap<String, Context>,
    pub seen: VecDeque<(String, String)>,
    pub controls: BTreeSet<String>,
    pub deliveries: BTreeMap<String, Progress>,
}
pub(super) struct Store {
    path: PathBuf,
    state: Mutex<State>,
    _lock: File,
}
impl Store {
    pub fn open(dir: &Path, instance: &str) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("session.lock"))?;
        lock.try_lock_exclusive()
            .map_err(|_| Error::Conflict("WeChat account state already owned".into()))?;
        let path = dir.join("session.json");
        let state: State = if path.exists() {
            if path.metadata()?.len() > 8 * 1024 * 1024 {
                return Err(Error::Invalid("WeChat state exceeds 8 MiB".into()));
            }
            serde_json::from_slice(&std::fs::read(&path)?)?
        } else {
            State {
                schema_version: 1,
                instance_id: instance.into(),
                account: None,
                login_required: false,
                bindings: BTreeMap::new(),
                cursor: String::new(),
                contexts: BTreeMap::new(),
                seen: VecDeque::new(),
                controls: BTreeSet::new(),
                deliveries: BTreeMap::new(),
            }
        };
        if state.schema_version != 1 || state.instance_id != instance {
            return Err(Error::Invalid(
                "WeChat state version/instance mismatch; retained unchanged".into(),
            ));
        }
        Ok(Self {
            path,
            state: Mutex::new(state),
            _lock: lock,
        })
    }
    pub fn read<T>(&self, f: impl FnOnce(&State) -> T) -> Result<T> {
        let s = self
            .state
            .lock()
            .map_err(|_| Error::Service("WeChat state poisoned".into()))?;
        Ok(f(&s))
    }
    pub fn update<T>(&self, f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| Error::Service("WeChat state poisoned".into()))?;
        let mut next = guard.clone();
        let result = f(&mut next)?;
        let bytes = serde_json::to_vec(&next)?;
        if bytes == serde_json::to_vec(&*guard)? && self.path.exists() {
            return Ok(result);
        }
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(Error::Invalid(
                "WeChat state full; archive completed delivery history".into(),
            ));
        }
        let mut tmp = tempfile::NamedTempFile::new_in(self.path.parent().expect("state parent"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.path).map_err(|e| Error::Io(e.error))?;
        *guard = next;
        #[cfg(unix)]
        File::open(self.path.parent().expect("state parent"))?.sync_all()?;
        Ok(result)
    }
}
