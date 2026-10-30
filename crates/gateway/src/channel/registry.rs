//! Stable channel instance routing and capability lookup.
use super::ChannelAdapter;
use crate::{model::Target, Error, Result};
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};

#[derive(Clone, Default)]
pub struct ChannelRegistry(Arc<RwLock<BTreeMap<String, Arc<dyn ChannelAdapter>>>>);
impl ChannelRegistry {
    pub(super) fn register(&self, id: String, adapter: Arc<dyn ChannelAdapter>) -> Result<()> {
        if id.trim().is_empty() {
            return Err(Error::Invalid("empty instance ID".into()));
        }
        let mut r = self
            .0
            .write()
            .map_err(|_| Error::Service("registry poisoned".into()))?;
        if r.contains_key(&id) {
            return Err(Error::Conflict("duplicate channel instance".into()));
        }
        r.insert(id, adapter);
        Ok(())
    }
    pub fn get(&self, id: &str) -> Result<Arc<dyn ChannelAdapter>> {
        self.0
            .read()
            .map_err(|_| Error::Service("registry poisoned".into()))?
            .get(id)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("channel instance {id}")))
    }
    pub fn check_scheduled_target(&self, target: &Target) -> Result<()> {
        if !self.get(&target.instance_id)?.capabilities().proactive_text {
            return Err(Error::Denied("channel cannot send scheduled text".into()));
        }
        Ok(())
    }

    pub(super) fn adapters(&self) -> Result<Vec<(String, Arc<dyn ChannelAdapter>)>> {
        Ok(self
            .0
            .read()
            .map_err(|_| Error::Service("registry poisoned".into()))?
            .iter()
            .map(|(id, adapter)| (id.clone(), adapter.clone()))
            .collect())
    }
}
