//! 每次建连固定一个传输工厂。替换和注销仅影响后续建连。
use std::sync::{Arc, RwLock, Weak};

pub(super) struct McpClientTransportRegistry<P>(RwLock<Option<Arc<P>>>);

impl<P> McpClientTransportRegistry<P> {
    pub(super) const fn new() -> Self {
        Self(RwLock::new(None))
    }

    /// 令牌只保存工厂的身份，不延长旧回调和宿主资源的生命周期。
    pub(super) fn register(&self, provider: P) -> Weak<P> {
        let provider = Arc::new(provider);
        let token = Arc::downgrade(&provider);
        let previous = self.0.write().unwrap().replace(provider);
        drop(previous);
        token
    }

    pub(super) fn clear(&self) {
        let previous = self.0.write().unwrap().take();
        drop(previous);
    }

    pub(super) fn clear_if_current(&self, token: &Weak<P>) -> bool {
        let removed = {
            let mut slot = self.0.write().unwrap();
            slot.take_if(|provider| Weak::ptr_eq(token, &Arc::downgrade(provider)))
        };
        removed.is_some()
    }

    pub(super) fn external(&self, mode: &str) -> Option<Arc<P>> {
        if mode.eq_ignore_ascii_case("default") {
            None
        } else {
            self.0.read().unwrap().clone()
        }
    }
}

#[test]
fn obsolete_registration_cannot_remove_the_current_provider() {
    let registry = McpClientTransportRegistry::new();
    let first = registry.register("old");
    let snapshot = registry.external("").unwrap();
    let second = registry.register("new");
    assert_eq!(*snapshot, "old");
    assert!(registry.external("Default").is_none());
    assert!(!registry.clear_if_current(&first));
    assert_eq!(*registry.external("").unwrap(), "new");
    assert!(registry.clear_if_current(&second));
    assert!(!registry.clear_if_current(&second));
    assert!(registry.external("").is_none());
}
