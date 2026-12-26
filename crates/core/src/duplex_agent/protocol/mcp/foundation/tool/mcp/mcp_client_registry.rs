//! Registration identity is checked inside the same critical section as
//! replacement. A disconnect from an old connection cannot remove its successor.
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};
type Clients<T> = HashMap<String, (String, Arc<T>)>;
/// 按服务 ID 保存客户端实例，服务名称唯一时允许按名称查找。
pub struct McpClientRegistry<T: ?Sized = dyn super::McpClient>(RwLock<Clients<T>>);
impl<T: ?Sized> Default for McpClientRegistry<T> {
    fn default() -> Self {
        Self(RwLock::new(HashMap::new()))
    }
}
impl<T: ?Sized> McpClientRegistry<T> {
    /// 添加或替换指定 ID 的客户端。空白 ID 不会注册。
    pub fn register(&self, id: &str, name: &str, client: Arc<T>) {
        if !id.trim().is_empty() {
            let old = self
                .0
                .write()
                .unwrap()
                .insert(id.into(), (name.into(), client));
            drop(old)
        }
    }
    /// 仅当 ID 未注册或仍指向同一实例时登记，返回是否成功。
    pub fn register_if_absent_or_current(&self, id: &str, name: &str, client: Arc<T>) -> bool {
        if id.trim().is_empty() {
            return false;
        }
        let mut map = self.0.write().unwrap();
        if map.get(id).is_some_and(|(_, c)| !Arc::ptr_eq(c, &client)) {
            return false;
        }
        map.insert(id.into(), (name.into(), client));
        true
    }
    /// 仅移除符合预期的客户端，未指定实例时按 ID 移除。返回是否移除了记录。
    pub fn unregister(&self, id: &str, expected: Option<&Arc<T>>) -> bool {
        let mut map = self.0.write().unwrap();
        if let Some(c) = expected {
            if !map.get(id).is_some_and(|(_, old)| Arc::ptr_eq(c, old)) {
                return false;
            }
        }
        let old = map.remove(id);
        drop(map);
        old.is_some()
    }
    /// 优先按 ID 查找，查不到时匹配唯一的非空服务名称。名称不唯一时返回空。
    pub fn resolve(&self, id: &str, name: &str) -> Option<Arc<T>> {
        let map = self.0.read().unwrap();
        if let Some((_, c)) = map.get(id) {
            return Some(c.clone());
        }
        if name.trim().is_empty() {
            return None;
        }
        let mut matches = map.values().filter(|(n, _)| n == name);
        let c = matches.next()?.1.clone();
        matches.next().is_none().then_some(c)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_disconnect_and_ambiguous_name() {
        let r = McpClientRegistry::default();
        let old = Arc::new(1);
        r.register("a", "tools", old.clone());
        r.register("a", "tools", Arc::new(2));
        r.register("b", "tools", Arc::new(3));
        assert!(!r.unregister("a", Some(&old)));
        assert!(!r.register_if_absent_or_current("a", "tools", old));
        assert!(r.resolve("", "tools").is_none());
        assert_eq!(*r.resolve("a", "").unwrap(), 2);
        r.unregister("a", None);
        assert_eq!(*r.resolve("", "tools").unwrap(), 3);
    }
}

pub(crate) static SDK_CLIENTS: std::sync::LazyLock<McpClientRegistry> =
    std::sync::LazyLock::new(McpClientRegistry::default);
