# Proposal: graph-workflow-rust-native

## Why

`crates/openjiuwen-core/src/{graph,workflow}` 当前合计 **458 行**，是**接口薄壳**——只下沉了 session/runner 层需要的类型面，文件头注释自陈"引擎留 Java 薄壳"（引 `core-rust-sink` R-2/R-3）。

两件事使这个状态需要改变：

1. **R-2/R-3 的适用范围被误读**。回查 `core-rust-sink` spec 原文，该 requirement 说的是 `workflow` **(2 classes)** —— 指 **JNI 侧 Java 树**的 `WorkflowCard`(201 行) + `WorkflowChunk`(15 行)，**不涉及引擎**（JNI 侧甚至没有 graph 目录）。`design.md:181` 的逐类核实结论也是"rust 0 实现 0 consumer……**0 代码变更，纯文档+核实**"。故 R-2/R-3 从未覆盖引擎；Rust 侧头注释的解读超出了 spec 范围。

2. **出现了真实消费者**。`openjiuwen-capi` 的 `src/workflow.rs:16` 注释自陈 *"the actual workflow execution engine is not part of the Rust core yet"*，用 `WorkflowConfig` + 手工 BFS 拓扑遍历实现了一个简化执行器；`upstream-sync-note.md` 记录了 TV 设备侧 tvservice 依赖的 37 个符号中，`jiuwen::Workflow::{Workflow, AddComponent, AddConnect, AddConditionConnect}` 属当前 capi **无出口**的 21 条之一。"ring 0 consumer = 无下沉必要"的前提不再成立。

## What Changes

把 graph + workflow 的**完整执行能力**移植到 Rust native。

### 基准：Python 原版，不是 Java 移植版

三份代码的谱系：

| | 位置 | 版本 | 规模 |
|---|---|---|---|
| **Python（实现来源）** | `openjiuwen/core/{graph,workflow}` | v0.1.19 | 70 文件 / 11262 行 |
| Java（交叉验证） | `openjiuwen_src/.../core/{graph,workflow}` | v0.1.12 | 202 文件 / 21005 行 |
| Rust（目标） | `crates/openjiuwen-core/src/{graph,workflow}` | — | 458 行骨架 |

**以 Python 为准**，理由是 Java 存在**正确性级别的能力丢失**（已逐项核实）：

| 丢失项 | Python | Java |
|---|---|---|
| CNF barrier（AND-of-OR） | `expected_groups: List[Set[str]]` | 退化为扁平 `Set`，`isReady()` 从"每组命中"变成**严格相等** |
| `_resolve_barrier_groups` 归约算法 | 57 行 BFS + 嵌套分支提升 | **完全无对应代码** |
| `stream_source_groups` 字段 | ✅ | ❌ |
| `Vertex` 重试/超时 | `max_retries` + `_run_executable_with_retry` | **零命中** |
| `tuple[Interrupt, ...]` 多中断 | ✅ | 单个 `Interrupt` |
| 测试用例 | 316 | 112 |

前两项会导致**多分支互斥汇聚时死锁或早触发**。此外 Java 多出的 ~9700 行经逐项核实**不携带任何新增语义能力**（Java 21005 行中空白+注释占 36.4%，其余为语言税/兼容税/并发税）。并发模型上 Python 是 asyncio 原生（graph 87 个 `async def`、`threading` 零使用），与 Rust `tokio` 同构；Java 是同步阻塞 + 线程池，与 Rust 异质。

### 范围

**做**：graph 引擎（Pregel BSP + channel + stream_actor + 中断恢复 + checkpoint）、workflow 层（组件能力矩阵 + 条件求值 + 构图 + 编译）、可视化（Mermaid 文本）、FFI 暴露（capi/jni）。

**不做**：修改 `Jiuwen-BBP`；移植 Java 特有产物（`workflow/components/` 别名包、`LegacyWorkflowComponentSupport` 反射垫片、`ComponentExecutionHelper` 等死代码）；`mermaid.ink` HTTP 直连；reducer/`Annotated` 机制（Python 侧是死声明，无代码读取）；`serde.py`（`create_serializer("json")` 直接 raise，死代码）。

### 规模

约 **11000 行** Python → 预估 **9000–13000 行** Rust（Java 的 ~9700 行税在 Rust 中不产生）。分 **9 个阶段 / 39 个 commit**。

### 新增依赖（仅 2 个）

- **`tokio-util`**（`CancellationToken`）—— Python 用 `asyncio.Task.cancel()`（`CancelledError` 穿透 await 栈且可捕获），Rust 无对应机制，需协作式取消
- **`pest`** —— 条件表达式语法。Python 白嫖 stdlib `ast`（566 行三段式 hack），Java 手写 674 行递归下降；Rust std 无等价 parser

**不需要**：图算法库（petgraph 等——BSP 引擎与 CNF 归约均自研）、Rust 版 langgraph（不存在且语义不匹配）、深拷贝库、反射库、schema 校验库、anyio 等价物（`tokio::time::timeout` 已覆盖）。

## Impact

| 项 | 影响 |
|---|---|
| `crates/openjiuwen-core/src/graph/` | 304 行 → 约 5000 行（含 `pregel/` 目录化） |
| `crates/openjiuwen-core/src/workflow/` | 154 行 → 约 6000 行 |
| `graph` 现有消费者（9 处 session/store） | `GraphStoreState` 结构化重构（`Value` newtype → 包 `GraphState` 6 字段），波及 `store/checkpoint/{mod,inmemory,persistence}.rs` |
| `openjiuwen-capi` | 替换 BFS 简化执行器为真引擎 |
| `openjiuwen-jni` | 新增 graph/workflow 桥 + Java 侧薄壳化 |
| `openjiuwen-py` / `-napi` / `harness` / `plugins` | 零影响（不 expose graph/workflow） |

## 详细设计

**完整设计见仓外文档**（约 2500 行，逐阶段给出 Rust 类型定义、算法伪码、`file:line` 对齐点、39 个 commit 的分解）：

`D:\code\hupii_docs\jiuwen-core-graph-workflow-rust化-详细设计稿.md`
（配套方案文档：`jiuwen-core-graph-workflow-rust化-方案与计划.md`）

本变更包只记录**决策**与**任务分解**，不重复设计细节。
