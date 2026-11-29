//! Agent-card resolvers — mirrors Java
//! `com.openjiuwen.extensions.a2a.client.discovery.card`.

pub mod agent_card_resolver;
// well-known 解析器经 HTTP 拉取卡片（reqwest）：crate 内唯一消费方是
// `remote_agent_access::remoteclient::attach`（`a2a_remote` 刀）——消费方
// 计数 = 1 ⇒ 折叠进该刀（同 `graph` 折叠进 `workflow` 的先例）。
// `AgentCardResolver` trait 无 reqwest 类型，恒在。
#[cfg(feature = "a2a_remote")]
pub mod well_known_agent_card_resolver;

pub use agent_card_resolver::AgentCardResolver;
