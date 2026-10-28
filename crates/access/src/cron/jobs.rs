//! Job management, ownership checks and idempotent schedule creation.
use crate::{
    channel::ChannelRegistry, core_run::CoreDeps, model::*, store::FileAccessStore, Error, Result,
};
use openjiuwen_core::agents::runtime::RunIdentity;
use std::sync::Arc;

pub struct JobService {
    store: Arc<FileAccessStore>,
    registry: ChannelRegistry,
    core: CoreDeps,
    clock: Arc<dyn Clock>,
}
impl JobService {
    pub fn new(
        store: Arc<FileAccessStore>,
        registry: ChannelRegistry,
        core: CoreDeps,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            registry,
            core,
            clock,
        }
    }
    pub fn create(&self, spec: JobSpec, binding: Binding, key: String) -> Result<Job> {
        binding.validate()?;
        self.core.validate_scheduled_policy(&binding)?;
        self.core.policy.check_binding(&binding)?;
        self.registry.check_scheduled_target(&binding.target)?;
        let next = spec.validate(self.clock.now())?;
        if key.is_empty() || key.len() > 65536 {
            return Err(Error::Invalid("invalid creation key".into()));
        }
        self.store.update(|s| {
            if let Some((id, old, b)) = s.creation_keys.get(&key) {
                if old != &spec || b != &binding {
                    return Err(Error::Conflict(
                        "creation key reused with different arguments".into(),
                    ));
                }
                return s
                    .jobs
                    .get(id)
                    .cloned()
                    .ok_or_else(|| Error::Conflict("idempotent job was deleted".into()));
            }
            let id = new_id();
            let job = Job {
                id: id.clone(),
                revision: 1,
                enabled: true,
                spec: spec.clone(),
                binding: binding.clone(),
                next_fire: next,
            };
            s.creation_keys.insert(key, (id.clone(), spec, binding));
            s.jobs.insert(id, job.clone());
            Ok(job)
        })
    }
    pub fn list(&self, owner: &str) -> Result<Vec<Job>> {
        self.store
            .snapshot()?
            .jobs
            .into_values()
            .filter(|j| j.binding.owner == owner)
            .map(|j| {
                self.core.policy.check_binding(&j.binding)?;
                Ok(j)
            })
            .collect()
    }
    pub fn get(&self, id: &str, owner: &str) -> Result<Job> {
        let j = self
            .store
            .snapshot()?
            .jobs
            .get(id)
            .cloned()
            .ok_or_else(|| Error::NotFound(id.into()))?;
        if j.binding.owner != owner {
            return Err(Error::Denied("job owner mismatch".into()));
        }
        self.core.policy.check_binding(&j.binding)?;
        Ok(j)
    }
    pub fn update(&self, id: &str, owner: &str, expected: u64, spec: JobSpec) -> Result<Job> {
        let j = self.get(id, owner)?;
        self.core.validate_scheduled_policy(&j.binding)?;
        self.registry.check_scheduled_target(&j.binding.target)?;
        let next = spec.validate(self.clock.now())?;
        self.store.update(|s| {
            let j = s
                .jobs
                .get_mut(id)
                .ok_or_else(|| Error::NotFound(id.into()))?;
            if j.revision != expected {
                return Err(Error::Conflict("job revision".into()));
            }
            j.spec = spec;
            j.revision = j
                .revision
                .checked_add(1)
                .ok_or_else(|| Error::Conflict("job revision exhausted".into()))?;
            j.next_fire = next;
            Ok(j.clone())
        })
    }
    pub fn set_enabled(&self, id: &str, owner: &str, expected: u64, enabled: bool) -> Result<Job> {
        let j = self.get(id, owner)?;
        let next = j.spec.validate(self.clock.now())?;
        self.store.update(|s| {
            let j = s
                .jobs
                .get_mut(id)
                .ok_or_else(|| Error::NotFound(id.into()))?;
            if j.revision != expected {
                return Err(Error::Conflict("job revision".into()));
            }
            j.enabled = enabled;
            j.revision = j
                .revision
                .checked_add(1)
                .ok_or_else(|| Error::Conflict("job revision exhausted".into()))?;
            if enabled {
                j.next_fire = next;
            }
            Ok(j.clone())
        })
    }
    pub fn remove(&self, id: &str, owner: &str, expected: u64) -> Result<()> {
        self.get(id, owner)?;
        self.store.update(|s| {
            if s.jobs
                .get(id)
                .ok_or_else(|| Error::NotFound(id.into()))?
                .revision
                != expected
            {
                return Err(Error::Conflict("job revision".into()));
            }
            s.jobs.remove(id);
            Ok(())
        })
    }
    pub fn binding_for_run(&self, run: &RunIdentity) -> Result<Binding> {
        let state = self.store.snapshot()?;
        let w = state
            .work
            .get(&run.run_id)
            .ok_or_else(|| Error::Denied("run has no trusted binding".into()))?;
        if w.identity != *run
            || !matches!(w.source, WorkSource::Inbox { .. })
            || w.status != WorkStatus::Running
        {
            return Err(Error::Denied(
                "only an active chat run may manage schedules".into(),
            ));
        }
        Ok(w.binding.clone())
    }
}
