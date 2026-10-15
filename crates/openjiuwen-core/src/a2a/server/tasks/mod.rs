//! A2A task persistence — mirrors Java `com.openjiuwen.extensions.a2a.server.tasks`
//! (`A2aTaskStore` / `RedisA2aTaskStore`).

pub mod a2a_task_store;
// 随 `store-redis` 刀（§3.2 store 组，P6 落）：本文件是 **`redis` crate 在 `a2a`
// 内的唯一落点**（`RealRedisBackend` 的宿主）。`a2a_server` 的闭包已带
// `store-redis`（该实现是服务端托管能力的一部分），故启用 a2a 服务端时行为不变。
#[cfg(feature = "store-redis")]
pub mod redis_a2a_task_store;
