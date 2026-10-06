# Tasks: graph-workflow-rust-native

## 总览

graph + workflow 完整 Rust 化。**9 个阶段 / 39 个 commit**，按依赖顺序排列。
每个 commit 是**可编译单元**（单独 checkout 必须编译通过 + 测试单线程全绿），
不是"每阶段一个 commit"。

**完整分解（每个 commit 的内容、覆盖的 Python 文件、前置依赖）见设计稿 §11.7**：
`D:\code\hupii_docs\jiuwen-core-graph-workflow-rust化-详细设计稿.md`

## 阶段划分与 milestone

| 阶段 | commit | 内容 | milestone |
|---|---|---|---|
| 0 准备 | C01–C02 | 架构门禁 + 注释修正 + align 扩展 + StatusCode 补齐 | 门禁绿 |
| 1 store 类型 + pregel | C03–C11 | 类型 → channel/router → builder → task → engine | **36 用例** ★ |
| 2 store 落地 | C12–C13 | `GraphState` 结构化重构 | — |
| 3 Vertex | C14–C17 | executable → init/call → 重试 → IO/流式 | **16 retry 用例** ★ |
| 4 stream_actor | C18–C19 | base → manager | — |
| 5 graph 根 | C20–C22 | PregelGraph → CNF 归约 → compile/CompiledGraph | **能跑一张图** ★ |
| 6 workflow 引擎 | C23–C28 | 类型 → 能力推断 → component → 构图 → 执行 | **72 用例** ★ |
| 7 components | C29–C36 | condition → flow → end → loop → sub → llm → resource → tool | **316 用例全对齐** ★ |
| 8 可视化 + FFI | C37–C39 | Drawable → capi → jni | capi/jni 切换 |

## 阶段 0 任务（本变更当前进度）

- [x] **C01** 架构门禁（`tests/arch_graph_independence.rs`）+ `graph/mod.rs`/`workflow/mod.rs` 头注释修正（R-2/R-3 澄清）+ `docs/align/graph_workflow_pairs.tsv` + 校验脚本 + 本 openspec 变更包
- [x] **C02** `StatusCode` 补 `PregelGraphSuperStepExecutionError`（`common/exception.rs` 4 处编辑：变体声明 / `code()` 映射 `112104` / 名称映射 / 消息模板）

## 阶段 1 任务

- [x] **C03** `graph/store/base.rs`：`GraphState`（6 字段强类型）+ `PendingNode`/`PendingError` + async `Store` trait + `create_state` + `GraphStore` 装饰器
- [x] **C04** `graph/pregel/constants.rs` + `config.rs`：常量 + `PregelConfig` + `create_inner`（`0` 与 `None` 都填 10000）
- [x] **C05** `graph/error.rs` + `pregel/message.rs` + `pregel/base.rs`：`GraphError`（**多中断**）+ `enum Message` + `Channel`/`IRouter`/`PregelNode`/`NodeFn`/`NodeCtx`/`NodeOutcome`（改写现有 `pregel.rs`）
- [x] **C06** `graph/hooks.rs`：`GraphHooks` 端口（复用 `global_tool_registry` 先例）
- [x] **C07** `pregel/channels.rs`：**CNF barrier** + `ChannelManager`
- [x] **C08** `pregel/router.rs`：三个 Router + `Selector` trait
- [x] **C09** `pregel/builder.rs`：`BarrierSource` + `add_edge` 三分支
- [x] **C10** `pregel/task.rs`：`TaskExecutorPool`（FIRST_EXCEPTION + 取消）+ `NodeTask`（**引入 `tokio-util`**）
- [x] **C11** `pregel/engine.rs`：`PregelLoop`（五阶段 + save_state_on_error）+ `Pregel`

**milestone**：§3.11 的 36 用例全绿（`test_pregel` 7 + `test_barrier_cnf` 24 + `test_channel` 3 + `test_task` 2）

## 阶段 2–8 任务

见设计稿 §11.7.3–§11.7.9（C12–C39），本文不重复。

## 每 commit 完成标准

```bash
cargo check -p openjiuwen-core 2>&1 | grep -cE '^error'    # 须 0
cargo test -p openjiuwen-core --lib -- --test-threads=1    # 全绿
bash scripts/check-coding-format.sh
```

**禁止**：为了让测试通过而改变 Python 语义。若某行为在 Rust 中确实无法表达，
**明确记录差异 + 理由**，而不是静默偏离。
