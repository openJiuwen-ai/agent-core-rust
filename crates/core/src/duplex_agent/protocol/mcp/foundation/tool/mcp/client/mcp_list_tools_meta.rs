//! Request-scoped tools/list metadata. Keep one snapshot through pagination and reconnect.
use rmcp::{
    model::{Meta, PaginatedRequestParams, Tool},
    service::RoleClient,
    Peer, ServiceError,
};
use serde_json::{Map, Value, Value as Object};
use std::future::Future;
tokio::task_local! { static LIST_META: Option<Meta>; }

/// Scope the supplier snapshot to this tools/list operation, not an OS thread or client.
pub async fn with_list_tools_meta<F: Future>(
    metadata: Option<Map<String, Value>>,
    future: F,
) -> F::Output {
    LIST_META
        .scope(metadata.filter(|v| !v.is_empty()).map(Meta), future)
        .await
}
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

type Fields = Map<String, Value>;
type Supplier<T> = Arc<dyn Fn() -> Option<T> + Send + Sync>;

/// 当前请求优先，版本探测和重连时回退到服务器快照。内部空映射表示不发送元数据。
#[derive(Default)]
struct ListMetaRegistry {
    supplier: RwLock<Option<Supplier<Fields>>>,
    servers: RwLock<HashMap<String, Fields>>,
}

impl ListMetaRegistry {
    fn set_supplier(&self, supplier: Supplier<Map<String, Object>>) {
        let previous = self.supplier.write().unwrap().replace(supplier);
        drop(previous);
    }

    fn current(&self) -> Map<String, Object> {
        if let Ok(snapshot) = LIST_META.try_with(Clone::clone) {
            return snapshot.map(|m| m.0).unwrap_or_default();
        }
        // 不持锁调用宿主，允许回调重入并替换供应器。
        let supplier = self.supplier.read().unwrap().clone();
        supplier
            .and_then(|s| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s()))
                    .ok()
                    .flatten()
            })
            .unwrap_or_default()
    }

    fn bind_server(&self, server_id: &str, meta: Map<String, Object>) {
        if server_id.trim().is_empty() {
            return;
        }
        let mut servers = self.servers.write().unwrap();
        if meta.is_empty() {
            servers.remove(server_id);
        } else {
            servers.insert(server_id.into(), meta);
        }
    }

    fn current_for(&self, server_id: &str) -> Map<String, Object> {
        let request = self.current();
        if !request.is_empty() || server_id.trim().is_empty() {
            return request;
        }
        self.servers
            .read()
            .unwrap()
            .get(server_id)
            .cloned()
            .unwrap_or_default()
    }
}

static REGISTRY: LazyLock<ListMetaRegistry> = LazyLock::new(ListMetaRegistry::default);
fn non_empty(fields: Fields) -> Option<Fields> {
    (!fields.is_empty()).then_some(fields)
}

/// 查询工具清单时使用的会话和服务器元数据。
pub struct McpListToolsMeta;
impl McpListToolsMeta {
    /// 安装会话元数据提供器，传入 None 清除。
    pub fn set_supplier(supplier: Option<Supplier<Fields>>) {
        if let Some(supplier) = supplier {
            REGISTRY.set_supplier(supplier);
        } else {
            let previous = REGISTRY.supplier.write().unwrap().take();
            drop(previous);
        }
    }
    /// 返回非空的请求快照。
    pub fn current() -> Option<Fields> {
        non_empty(REGISTRY.current())
    }
    /// 更新服务器级快照，空值清除已有数据。
    pub fn bind_server(server_id: &str, meta: Option<Fields>) {
        REGISTRY.bind_server(server_id, meta.unwrap_or_default());
    }
    /// 删除指定服务器的快照。
    pub fn unbind_server(server_id: &str) {
        REGISTRY.servers.write().unwrap().remove(server_id);
    }
    /// 优先读取当前请求，再读取服务器快照。
    pub fn current_for(server_id: &str) -> Option<Fields> {
        non_empty(REGISTRY.current_for(server_id))
    }
}
tokio::task_local! { static LIST_SNAPSHOT:(String,Option<Fields>); }

/// A reconnect can re-enter the SDK client after a catalog refresh. Keep even
/// an absent snapshot stable and never apply it to another server.
pub(crate) fn snapshot_for(server: &str) -> Option<Fields> {
    LIST_SNAPSHOT
        .try_with(|(key, fields)| (key == server).then(|| fields.clone()))
        .ok()
        .flatten()
        .unwrap_or_else(|| McpListToolsMeta::current_for(server))
}
pub(crate) async fn with_snapshot<F: Future>(server: &str, future: F) -> F::Output {
    LIST_SNAPSHOT
        .scope((server.to_owned(), snapshot_for(server)), future)
        .await
}
pub(crate) async fn list_all(
    peer: &Peer<RoleClient>,
    snapshot: Option<Fields>,
) -> Result<Vec<Tool>, ServiceError> {
    let Some(meta) = snapshot.map(Meta) else {
        return peer.list_all_tools().await;
    };
    let mut tools = Vec::new();
    let mut cursor = None;
    loop {
        let mut params = PaginatedRequestParams::default();
        params.meta = Some(meta.clone());
        params.cursor = cursor;
        let page = peer.list_tools(Some(params)).await?;
        tools.extend(page.tools);
        cursor = page.next_cursor;
        if cursor.is_none() {
            return Ok(tools);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn concurrent_suppliers_are_isolated_and_nested_scope_restores() {
        let run = |id: &str| {
            let mut fields = Map::new();
            fields.insert("tenant".into(), Value::String(id.into()));
            with_list_tools_meta(Some(fields), async {
                tokio::task::yield_now().await;
                with_list_tools_meta(None, async {
                    assert!(McpListToolsMeta::current().is_none());
                })
                .await;
                McpListToolsMeta::current().unwrap()["tenant"].clone()
            })
        };
        let (a, b) = tokio::join!(run("a"), run("b"));
        assert_eq!(a, "a");
        assert_eq!(b, "b");
        assert!(McpListToolsMeta::current().is_none());
    }
}
#[tokio::test]
async fn catalog_snapshot_cannot_override_a_live_request() {
    let server = "meta-test:catalog";
    let data = |tenant: &str| Map::from_iter([("tenant".to_string(), Value::from(tenant))]);
    McpListToolsMeta::bind_server(server, Some(data("bound")));
    with_list_tools_meta(None, async {
        assert!(McpListToolsMeta::current_for("meta-test:other").is_none());
        assert_eq!(
            McpListToolsMeta::current_for(server).unwrap()["tenant"],
            "bound"
        );
        with_list_tools_meta(Some(data("live")), async {
            assert_eq!(
                McpListToolsMeta::current_for(server).unwrap()["tenant"],
                "live"
            );
        })
        .await;
        let snapshot = McpListToolsMeta::current_for(server).unwrap();
        McpListToolsMeta::bind_server(server, Some(Map::new()));
        assert!(McpListToolsMeta::current_for(server).is_none());
        assert_eq!(snapshot["tenant"], "bound");
    })
    .await;
}
#[tokio::test]
async fn retry_cannot_pick_up_a_newer_catalog_or_supplier() {
    let server = "meta-test:retry";
    let fields = Map::from_iter([("vin".to_owned(), Value::from("old"))]);
    with_list_tools_meta(None, async {
        with_snapshot(server, async {
            McpListToolsMeta::bind_server(server, Some(fields.clone()));
            assert!(snapshot_for(server).is_none());
        })
        .await;
        with_snapshot(server, async {
            McpListToolsMeta::unbind_server(server);
            tokio::task::yield_now().await;
            assert_eq!(snapshot_for(server), Some(fields));
            assert!(snapshot_for("meta-test:other").is_none());
        })
        .await;
        assert!(snapshot_for(server).is_none());
    })
    .await;
}

#[test]
fn supplier_can_reenter_and_failure_falls_back_to_bound_catalog() {
    let registry = Arc::new(ListMetaRegistry::default());
    registry.bind_server("s", Map::from_iter([("vin".into(), Value::from("bound"))]));
    let weak = Arc::downgrade(&registry);
    registry.set_supplier(Arc::new(move || {
        weak.upgrade()
            .unwrap()
            .set_supplier(Arc::new(|| Some(Map::new())));
        panic!("supplier failed");
    }));
    assert_eq!(registry.current_for("s")["vin"], "bound");
    assert!(registry.current().is_empty());
    registry.bind_server("s", Map::new());
    assert!(registry.current_for("s").is_empty());
}
