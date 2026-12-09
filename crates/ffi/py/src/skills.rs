//! Skills bindings: `SkillManager` and `SkillUtil`.
//!
//! The core module `skills` is private; the public paths are
//! `openjiuwen_core::agents::skills::{SkillManager, SkillUtil}`.
//!
//! `SkillUtil` owns its `SkillManager`, and Python exposes it as the
//! `skill_manager` property — mutations through that property must be visible
//! to `has_skill()` / `get_skill_prompt()` on the owning util. [`ManagerRef`]
//! therefore points either at a standalone manager or back into the util's
//! manager, instead of handing out a copy.

use std::sync::{Arc, Mutex};

use pyo3::prelude::*;

use openjiuwen_core::agents::skills::{SkillManager, SkillUtil};

use crate::util::to_py;

/// Where a `SkillManager` view lives: standalone or inside a `SkillUtil`.
enum ManagerRef {
    Owned(Arc<Mutex<SkillManager>>),
    Util(Arc<Mutex<SkillUtil>>),
}

/// `SkillManager` — the local skill registry (`SKILL.md` front matter).
#[pyclass(name = "SkillManager")]
pub struct PySkillManager {
    inner: ManagerRef,
}

impl PySkillManager {
    /// Run `f` against the manager, whichever owner it lives in.
    ///
    /// A poisoned lock is recovered (`into_inner`): the guard is only held for
    /// pure registry access, so there is no half-updated state to protect.
    fn with<T>(&self, f: impl FnOnce(&mut SkillManager) -> T) -> T {
        match &self.inner {
            ManagerRef::Owned(manager) => {
                let mut guard = manager
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                f(&mut guard)
            }
            ManagerRef::Util(util) => {
                let mut guard = util.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                f(guard.skill_manager_mut())
            }
        }
    }
}

#[pymethods]
impl PySkillManager {
    /// `SkillManager(sys_operation_id)`.
    #[new]
    fn new(sys_operation_id: &str) -> Self {
        Self {
            inner: ManagerRef::Owned(Arc::new(Mutex::new(SkillManager::new(sys_operation_id)))),
        }
    }

    fn set_sys_operation_id(&self, sys_operation_id: &str) {
        self.with(|manager| manager.set_sys_operation_id(sys_operation_id));
    }

    /// Register the skill(s) found under `skill_path`.
    #[pyo3(signature = (skill_path, session_id=None, overwrite=false))]
    fn register(&self, skill_path: &str, session_id: Option<&str>, overwrite: bool) {
        self.with(|manager| manager.register(skill_path, session_id, overwrite));
    }

    fn unregister(&self, name: &str) {
        self.with(|manager| manager.unregister(name));
    }

    /// The skill's metadata as a dict, or `None` when it is not registered.
    fn get(&self, py: Python<'_>, name: &str) -> PyResult<Option<PyObject>> {
        match self.with(|manager| manager.get(name)) {
            Some(skill) => Ok(Some(to_py!(py, &skill)?)),
            None => Ok(None),
        }
    }

    /// All registered skills, in registry order.
    fn get_all(&self, py: Python<'_>) -> PyResult<PyObject> {
        let skills = self.with(|manager| manager.get_all());
        to_py!(py, &skills)
    }

    fn get_names(&self) -> Vec<String> {
        self.with(|manager| manager.get_names())
    }

    fn has(&self, name: &str) -> bool {
        self.with(|manager| manager.has(name))
    }

    fn clear(&self) {
        self.with(|manager| manager.clear());
    }

    fn count(&self) -> usize {
        self.with(|manager| manager.count())
    }

    #[getter]
    fn description(&self) -> String {
        self.with(|manager| manager.description().to_string())
    }

    #[setter]
    fn set_description(&self, description: &str) {
        self.with(|manager| manager.set_description(description));
    }

    fn __repr__(&self) -> String {
        format!(
            "SkillManager(count={})",
            self.with(|manager| manager.count())
        )
    }
}

/// `SkillUtil` — `SkillManager` + `RemoteSkillUtil` facade (prompt building).
#[pyclass(name = "SkillUtil")]
pub struct PySkillUtil {
    inner: Arc<Mutex<SkillUtil>>,
}

#[pymethods]
impl PySkillUtil {
    /// `SkillUtil(sys_operation_id)`.
    #[new]
    fn new(sys_operation_id: &str) -> Self {
        Self {
            inner: Arc::new(Mutex::new(SkillUtil::new(sys_operation_id))),
        }
    }

    fn set_sys_operation_id(&self, sys_operation_id: &str) {
        self.lock().set_sys_operation_id(sys_operation_id);
    }

    /// The owning `SkillManager` (shares state with this util).
    #[getter]
    fn skill_manager(&self) -> PySkillManager {
        PySkillManager {
            inner: ManagerRef::Util(self.inner.clone()),
        }
    }

    /// Whether any skill is registered.
    fn has_skill(&self) -> bool {
        self.lock().has_skill()
    }

    /// The formatted skill prompt for all registered skills.
    fn get_skill_prompt(&self) -> String {
        self.lock().get_skill_prompt()
    }

    fn __repr__(&self) -> String {
        format!("SkillUtil(count={})", self.lock().skill_manager().count())
    }
}

impl PySkillUtil {
    fn lock(&self) -> std::sync::MutexGuard<'_, SkillUtil> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PySkillManager>()?;
    m.add_class::<PySkillUtil>()?;
    Ok(())
}
