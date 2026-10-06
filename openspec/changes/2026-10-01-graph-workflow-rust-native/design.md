# Design: graph-workflow-rust-native

> 完整设计见仓外文档 `D:\code\hupii_docs\jiuwen-core-graph-workflow-rust化-详细设计稿.md`（约 2500 行）。
> 本文只记录**决定方案形态的架构决策**与**关键事实**，供日后回溯。

## 1. 已核实的关键事实

1. **R-2/R-3 的适用对象是 JNI 侧 2 个 POJO**，不是引擎。原文：`workflow` **(2 classes)**，`core-rust-sink/design.md:181` 逐类核实为 `WorkflowCard`(201) + `WorkflowChunk`(15)。JNI 侧无 graph 目录。
2. **Python 是原版，Java 是有损移植**。Java 注释逐类写着 `Mirrors Python's openjiuwen.core.graph.xxx`（1000+ 处）；能力丢失见 proposal「基准」表。
3. **Rust 现有 `graph/` 零引用 `crate::workflow`**（已 grep 核实）—— 故 D1「消除反向依赖」**在 Rust 侧不是重构，而是定义时放对位置**。Python 侧的反向边（4 文件）是需要在移植时设计掉的。
4. **`StatusCode` 缺 1 项**：`PregelGraphSuperStepExecutionError`（Python `112104`）。按引用点统计（非前缀猜）：Python `graph/`+`workflow/` 实际引用 68 项，Rust 已有 67 项。
5. **crate 有 `CallbackFramework`**（`runner/callback/framework.rs:72`，含 `trigger_until`），但在 `runner` 层、生产代码不可回指（`lib.rs:19-24`）。

## 2. 架构决策（D1–D9）

| # | 决策 | 要点 |
|---|---|---|
| **D1** | 分层：`graph ← workflow` 单向 | 共享类型（`ComponentAbility`/`CompIOConfig`）落 **`graph/io.rs`**；workflow 侧拓扑经 **`StreamTopology` trait** 倒置；`Drawable` 归 **workflow/visualization**（Python 侧本是函数内延迟 import）。**Rust 侧靠定义位置 + 架构门禁保证，无需搬迁** |
| **D2** | 并发：tokio async | Python asyncio 与 tokio 同构。**先用 `current_thread` + `Rc<RefCell>` 保真**，再评估是否加锁/actor 化（Python 全包零锁，靠单线程协作式） |
| **D3** | 错误：统一 `Result` | `GraphError { Interrupt(Vec<Interrupt>), Cancelled, RecursionLimit{..}, Execution(BaseError) }`。**`Vec<Interrupt>` 必须支持多个**（Java 丢失）。消除异常↔返回值↔异常的三态转换 |
| **D4** | 取消：`CancellationToken` + 协作式 | **最高风险项**。Python `CancelledError` 是 `BaseException`、穿透 await 栈且**可捕获**（用于把被取消节点写进 `PendingNode`）；Rust drop-based 取消无对应信号 |
| **D5** | 状态：`GraphState` 6 字段强类型 | 现有 Rust 骨架把它退化成 opaque `Value`（信息丢失）。`PendingNode.exception` 必须从 `List[Exception]` 改为**纯数据** |
| **D6** | 节点函数：trait object | `Arc<dyn NodeFn>`，固定签名。消除 Python `inspect.signature` 与 Java 90 行反射参数注入 |
| **D7** | 共享类型落位 | 见 D1；`StreamSchema` 留 `session/stream.rs`（Python 原位）；`WorkflowChunk` 留 `workflow/mod.rs`（唯一有依据的 `workflow → session` 边） |
| **D8** | 条件表达式：pest grammar 重写 | **不抄任何一侧**。Python 靠 stdlib `ast` 三段式 hack，Java 手写 674 行。用户可见语法封闭（`&&`/`||`/`length()`/`is_empty()`/`not_in`/`${var}` + 算术/比较/下标），用 grammar 表达是天然 token。护栏（长度/深度/集合大小/幂指数/dunder 黑名单）逐条对齐 |
| **D9** | 可视化：只做 Mermaid 文本 | 不直连 `mermaid.ink`（Java 引入的外网运行时依赖）；PNG/SVG 走 provider trait |

## 3. 需"照搬 or 修正"的产品决策（待定，实施到对应阶段时确认）

三处 Python 疑似设计问题，**不在本变更内擅自修正**：

1. `PregelLoop._save_state_on_error` **只在异常路径写 checkpoint**（正常超步不落盘）→ 恢复是 at-least-once
2. 递归预算**按恢复点重置**（`max_step = state.step + LIMIT`）→ 可反复中断绕过总步数上限
3. `GraphState(TypedDict)` 的 `Annotated[list, operator.add]` 声明**无代码读取**（死声明）

## 4. 不移植清单（Java 特有 / 死代码）

`workflow/components/`（605 行别名包）、`internal/LegacyWorkflowComponentSupport`（152 行反射垫片）、`ComponentExecutionHelper` + `ComponentExecutionParams`（死代码）、`GraphMemoryExampleSupport`（死代码）、`NodeTask` 反射参数注入（~90 行）、`GraphInterruptRuntimeWrapper` + 3 处 `unwrapGraphInterrupt`、`MermaidRenderer` 的 HTTP 直连、`GraphNodeState.merge()`（死方法）、双重 `ComponentAbility` 枚举。
