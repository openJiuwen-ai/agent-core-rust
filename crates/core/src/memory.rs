//! The `memory` subsystem — the Rust port of `openjiuwen.core.memory`.
//!
//! # Layering
//!
//! Layer 2, alongside `session` and `context`:
//!
//! ```text
//! {session, context, memory} -> {tools, models, store} -> common
//! ```
//!
//! `memory` may name `{common, tools, models, store, graph}` and nothing above
//! it — `jiuwen-core-openjiuwen-core-structure-rules.md` §1/§4, assertions
//! 10/11. The port's plan is `jiuwen-core-memory-rust化-方案与计划.md`; the
//! `§`/`Y`/`D` references below point into it.
//!
//! # Three parallel engines
//!
//! Upstream holds three mutually independent memory implementations (§4.2 —
//! the whole package has one real cross-engine import, `lite -> long_term`'s
//! conflict checker):
//!
//! | engine | module | consumer |
//! |---|---|---|
//! | long-term memory | `long_term` | the workflow write / retrieval components |
//! | knowledge-graph memory | `graph` | nothing in this crate |
//! | file-based coding memory | `lite` | the harness, through the injected view |
//!
//! Each engine body is a submodule of the engine it belongs to; the three land
//! with their own commits (see *Status* below) and share only
//! [`crate::store`]'s storage faces and [`long_term_memory_contract`].
//!
//! They are independent at runtime too: nothing wires the three together. The
//! layer-2 rules therefore apply to `crate::memory` as a whole, while a
//! dependency between the three is an ordinary submodule edge (§4.2 ④).
//!
//! # Injected faces
//!
//! Upstream reaches seven ABCs under `foundation.store` / `retrieval.embedding`,
//! plus the runner's memory-event callback and the harness workspace. None of
//! those is ported (§1.4), so each becomes a mirrored data model plus an
//! injected `trait` (§3.2) — the same treatment
//! `workflow/components/resource/retrieval_backend.rs` gives `retrieval`.
//!
//! The six **storage** faces that lived here moved up to layer 1 in the W batch
//! (*jiuwen-core-存储血统与命名对照*, D1): they now live in [`crate::store`]
//! (`db` / `message` / `vector` / `index` / `embedding` / `reranker`, alongside
//! the KV face that was already there), because a storage face belongs where
//! the storage mechanism is — `structure-rules` §7.2. `memory` consumes them
//! from there (L2 → L1).
//! The other two edges stay here: [`memory_events`] and
//! `lite::workspace_view`（`lite` 随 `memory-lite` 刀出图，故此处用代码体
//! 而非 intra-doc 链接）。
//!
//! Two faces are *not* in `crate::store`, deliberately: the graph engine's
//! `MemoryGraphStore` is graph-only vocabulary and stays in [`graph`] (W batch
//! D3), and `memory`'s own SQL vocabulary (`SqlDbStore` / `SqlMessageStore`)
//! stays in [`long_term`].
//!
//! # Shared contract
//!
//! [`long_term_memory_contract`] is the surface the two workflow resource
//! components consume — the mirrors of the upstream `LongTermMemory`,
//! `MemInfo` / `MemResult`, `MemoryType` and `AgentMemoryConfig`, plus the
//! injected trait the engine implements. It was defined under `workflow` while
//! the engine was unported and moved down here in Y02 (plan §6.1, decision D5);
//! `workflow/components/resource/long_term_memory.rs` is a re-export of it.
//!
//! # Status
//!
//! Y01 landed the facade skeleton and the injected faces; Y02 moved the
//! `LongTermMemory` contract down from `workflow`; Y03 added the layering gate;
//! Y04 started the long-term engine with its config types; Y05 added its codec
//! and `common/` helpers; Y06 its `manage/mem_model` vocabulary; Y07 its
//! embedded prompt templates. The three engines then landed across Y04–Y21, and
//! Y22–Y24 added the "X 适配层": the [`dreaming`] scheduler and [`external`]'s
//! two providers.

// ===========================================================================
//  对外面（2026-10-11，C12 门面收窄）
// ===========================================================================
//
// 形态：**5 个引擎级分组命名空间 + 根 3 项**（清单文档 §3.2 ⑤ 门面形态建议）。
// 各组**内部子模块一律 `pub(crate)`、组内平铺**（平铺清单写在各组 `mod.rs`）——
// 这是 `agents::rail` / `agents::skills` 那种「保留分组」形态的放大版：全平铺到
// `memory::` 根不现实（Python 消费面跨 40+ 子模块、~150 符号），按引擎分组既收窄
// 深路径，又与 Python 消费侧的心智模型一致。
//
// 本模块**零 FFI 消费方**（`openjiuwen_core::memory` 在全仓非 core 目录零命中，
// harness / workspace 测试亦零），故这是「按 Python 消费面**预防性**收口」，
// 不是被动响应某个真实 crate；对外项只增不减地按 §3.2 ⑤ 表推导。
//
// | 对外路径 | 形态 | 内含 |
// |---|---|---|
// | `memory::long_term` | 分组（组内平铺） | 长期记忆引擎 |
// | `memory::graph` | 分组（组内平铺） | 知识图谱记忆引擎 |
// | `memory::lite` | 分组（组内平铺；`memory_tools` / `coding_memory_tools` 两模块保留） | 文件式编码记忆引擎 |
// | `memory::external` | 分组（组内平铺） | 可插拔外部记忆后端（2/6 已移植） |
// | `memory::dreaming` | 分组（组内平铺） | 空闲期后台调度 |
// | `memory::long_term_memory_contract` | 根项 | 与 workflow 资源组件共用的契约面 |
// | `memory::memory_events` | 根项 | 记忆事件回调面 |
// | `memory::errors` | 根项 | 记忆错误面 |
// —— 分层 feature 刀（§3.2 memory 组，P6 落）：**五个引擎块各随一刀出图**，
//    留在根上的三项（`errors` / `long_term_memory_contract` / `memory_events`）
//    即 `memory-core`（隐式恒开，§3.2 表内标注）——`memory` 门面本身不门控，
//    故任何档位都留一个只有契约面的 `crate::memory`。组内依赖按 §3.3 第 2 条
//    写死在 Cargo.toml（`memory-lite ⇒ memory-longterm`、
//    `memory-external-openjiuwen ⇒ {memory-external, memory-longterm}`）。 ——
#[cfg(feature = "memory-dreaming")]
pub mod dreaming;
pub mod errors;
#[cfg(feature = "memory-external")]
pub mod external;
#[cfg(feature = "memory-graph")]
pub mod graph;
// 随 `memory-lite` 刀（§3.2）：本模块是 `rusqlite` 的**独立**生产落点
// （`lite/manager.rs` 自建 sqlite 索引，不经 `store` 面），故随本刀进图——
// 这一条是 P2 把 `rusqlite` optional 化的必要条件（L0/L1 都不带本刀）。
// 与 `plugin` 同款：能力面在 crate 内零生产消费方，随刀出图不动任何调用点。
#[cfg(feature = "memory-lite")]
pub mod lite;
#[cfg(feature = "memory-longterm")]
pub mod long_term;
pub mod long_term_memory_contract;
#[cfg(feature = "memory-longterm-lite")]
pub mod long_term_memory_lite;
pub mod memory_events;
