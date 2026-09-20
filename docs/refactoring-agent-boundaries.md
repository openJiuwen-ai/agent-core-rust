# Agent 公共边界与 ReAct 循环重构

本次落实目标架构中 Single Agent、Duplex、公共 Agent API 和通用循环之间的边界，先在 `openjiuwen-core/src` 内划分模块，不拆分 crates。完整的 12 / 17 crate 方案留待后续处理 Foundation、Session、Controller 等组件的边界后实施。

## 已实现的源码结构

```text
src/
├── agent/
│   ├── mod.rs
│   ├── api/          # 公共接口与共享能力
│   └── single/       # Single Agent 具体实现，包含 legacy / runtime
├── duplexagent/      # Duplex Agent 具体实现
└── react_loop/       # 两种 Agent 共用的循环驱动
```

`agent::single` 和 `duplexagent` 均依赖 `agent::api` 与 `react_loop`，两种 Agent 的实现不直接导入对方模块。公共接口也不导入两种 Agent 的具体实现。`agent::api` 暂时承载原有的共享能力管理、回调、配置和技能支持代码；它还依赖 core 内其他组件，尚未成为可独立发布的 crate。其他模块之间已有的跨层依赖不在本次消环范围内。

原 `src/agent_api`、`src/single_agent` 分别迁入 `src/agent/api`、`src/agent/single`。core 内部源码使用新路径；crate 根保留 `pub use agent::{api as agent_api, single as single_agent}` 作为兼容入口。

整合远程 `main@3003974` 后，新增的 durable runtime 随 Single Agent 迁入 `agent/single/runtime`，旧 `single_agent::runtime` 导入继续指向同一组类型。保留远程新增的可变回调、逐工具改写 / 停止语义与 durable 执行逻辑；runtime 的 rail 回写作用域改为公共 `agent::api::rail_writeback`，不再直接调用 Duplex 的任务作用域。该 durable 状态机仍由自身管理检查点与恢复，并未整体迁入通用迭代驱动。

共享驱动及其 4 个单元测试位于 `crates/openjiuwen-core/src/react_loop/mod.rs`，通过 `pub mod react_loop` 导出。Single 的 invoke / stream 和 Duplex 的 execute_loop 均使用 `crate::react_loop::ReActLoop`，外部调用路径为 `openjiuwen_core::react_loop::ReActLoop`。驱动实现本身仅使用标准库，当前随 core 一起编译。模型调用、工具执行、回调与存储仍由各自适配函数提供；Duplex 的委派、抢占、恢复、后台完成和 UA 提交逻辑继续由 Duplex 管理。

## 公共 API 的调整

- `BaseAgent`、`AgentCard`、rail、回调管理、能力管理和共享 ReAct 配置位于 `openjiuwen_core::agent::api`。
- `ReActAgent`、`ControllerAgent` 与 legacy 实现位于 `openjiuwen_core::agent::single`。
- `agent_api::*`、`single_agent::*` 等原有模块路径通过 re-export 保留。现有 JNI / Python / Node 绑定可以继续使用原路径，新旧路径指向同一类型。
- `BaseAgent` 移除具体能力管理器、提示词构建器与回调管理器的强制访问器。ReActAgent 上仍保留相同名称的固有方法；调用回调的通用代码改用 `callback_firer()`。
- 实现自定义 `BaseAgent` 时，需要将上述访问器移出 trait impl，按需保留为固有方法。这是 trait 实现层面的源码兼容性变更。
- 公共 `AgentRef` 移除 `as_duplex_host_agent` 和 `as_controller_agent`。Duplex 内使用 `DuplexAgentRefExt` 解析可选的类型擦除身份；该扩展属于 Duplex，实现内置 DuplexReActAgent 的识别。自定义 DuplexHostAgent 的直接调用接口保留，额外的擦除身份适配应在 Duplex 边界实现。
- Duplex 的 `BaseAgent::stream` 现在驱动现有控制器流，并保留原始 OutputSchema / 控制器帧。缺少 session 或执行出错时返回 error 帧。
- Duplex 构造函数返回 Arc，以维持调度器的 Weak 引用。接入 Runner 等通用接口时使用 `Box::new(agent_arc) as Box<dyn BaseAgent>`；新增的 Arc trait 实现会在调用和流式输出期间保留宿主。

## Rail 回写隔离

回写通道位于 `agent::api::rail_writeback`，由公共 `bind_task_scope` 管理。Duplex 从自己的任务作用域绑定它，Single 每次调用也建立独立作用域。

模型/输入/extra 等单槽回写按任务隔离；工具回写按 `(scope, call_id)` 隔离。同名工具调用不会串到另一个任务。作用域退出、Future 取消或 panic 时，清理守卫回收尚未读取的内容；同一作用域的嵌套绑定保留外层数据。

清理守卫直接跨越 task-local 的 await，不再额外包装一层 async Future，避免扩大 durable runtime 的异步状态及 Windows debug 主线程栈占用。

## 验证入口

```powershell
cargo test -p openjiuwen-core --lib react_loop::tests::
cargo test -p openjiuwen-core --lib --test agent_boundaries -- --test-threads=1
cargo test -p openjiuwen-tests --test migrate
cargo check --workspace
cargo build -p openjiuwen-core
```

新增回归覆盖共享驱动提前结束、预算耗尽、恢复起点、错误和取消，Single 的工具往返与流式调用，Duplex 的通用流输出与 Arc 生命周期，以及并发回写、同名 call_id、嵌套作用域和取消清理。`agent_boundaries` 测试阻止两种 Agent 重新直接依赖对方，并检查旧导入路径与公共 API 的类型一致。

### 本机 Windows 测试链接参数

现有 Rust GNU 自带 GCC 链接方案可以完成编译，但本机生成的核心测试和循环测试程序在进入测试框架前发生 `0xc0000005`。用本机已有的 LLVM-MinGW `ld.lld.exe` 重新链接后，循环测试可正常运行。验证命令在临时 PowerShell 进程内使用以下覆盖，不修改全局 Cargo 配置：

```powershell
$taskLlvmBin = Split-Path (Get-Command gcc.exe).Source
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $taskLlvmBin 'ld.lld.exe'
$env:RUSTFLAGS = '-C linker-flavor=ld -C link-self-contained=yes'
```

这里 `gcc.exe` 来自本机已安装的 LLVM-MinGW，其目录同时提供 `ld.lld.exe`。其他机器应根据实际安装位置设置链接器。

核心全量回归使用单测试线程：现有 MCP 测试共用 `McpPendingInputRegistry` 并清空注册表，在默认并发运行时观察到相互干扰；失败用例单独复验通过。本次未修改这些既有测试的注册表实现。

## 远程 main 集成验证结果（2026-09-20）

基于远程 `main@3003974` 验证，移动文件中的 231 个上游测试均保留。CI 已同步 `agent` 目录路径、测试过滤器，以及通用循环、依赖边界和旧公开路径的验证入口。以下结果取代前几轮的测试数量。

| 检查 | 结果 |
| --- | --- |
| 核心单元测试（串行） | 2892 通过，0 失败，11 忽略 |
| Agent 依赖边界与新旧路径兼容 | 2 通过，包含旧 `single_agent::runtime` 路径 |
| 旧公开 API 回归 | 7 通过 |
| 独立迁移测试 crate | 667 通过 |
| workspace 全目标编译检查 | 通过，包含 harness/test-support 与 JNI、Python、Node 绑定 |
| openjiuwen-core 构建 | 通过 |
| CI 格式、脚本语法与完整 PR 差异空白检查 | 通过 |
| durable_react 示例 | 通过：WaitingInput → Completed，12 条持久化事件 |

上述核心相关测试合计 3568 个通过。使用本文的临时 LLVM 链接参数，并在当前测试进程设置 `$env:NO_PROXY = 'localhost,127.0.0.1,::1'`，确保本地 HTTP 测试不经过代理；未修改全局配置。

### Windows 环境对照

额外运行了 harness 单元与合约测试，并在独立的、未修改的 `main@3003974` worktree 使用相同工具链对照：

| 检查 | 本分支 | 未修改 main |
| --- | --- | --- |
| harness 单元测试 | 13 通过，2 失败 | 13 通过，2 失败 |
| harness 合约测试 | 67 通过，22 失败，2 忽略 | 67 通过，22 失败，2 忽略 |

逐一比较用例名称与结果，24 个失败均在远程 main 重现。失败集中在 Skill ZIP 安装和 Memory 文件存储；对应目录同步使用 `File::open(directory).sync_all()`，在本机 Windows 上单独探测得到 `PermissionDenied / OS error 5`。这些文件相对远程 main 没有改动，本次未扩展到存储平台适配，也没有将失败计作通过。

依赖 `/bin/sh`、`/usr/bin/git`、`/usr/bin/python3` 的 `person_b` 测试未在原生 Windows 上运行，因此不能将本机结果表述为完整 CI 全部通过。2 个 harness 忽略项和 11 个 core 忽略项同样不计作通过。

durable 示例使用本机默认主线程栈运行，未设置额外栈大小；公共作用域清理的取消、嵌套及并发隔离回归也已通过。

验证日志保存在本地 `target/agent-pr-*`，包括核心最终回归、迁移测试、workspace 检查，以及远程 main 对照结果；这些临时日志不随源码提交。

## Agent 目录归并验证结果（2026-09-20，整合远程 main 前）

公共 API 与 Single Agent 实现已分别归并至 `src/agent/api`、`src/agent/single`，由 `src/agent/mod.rs` 统一声明。`duplexagent` 和 `react_loop` 仍与 `agent` 并列。本轮只调整目录组织和模块引用，不拆分 crates，也未修改 Cargo 清单或锁文件。

| 检查 | 结果 |
| --- | --- |
| 核心单元测试（串行） | 2879 通过，0 失败，11 个既有忽略项 |
| Agent 依赖边界与新旧路径兼容 | 2 通过 |
| 独立迁移测试 crate | 667 通过 |
| workspace 编译检查 | 通过，包含 JNI、Python、Node 绑定 |
| openjiuwen-core 构建 | 通过 |
| 新增模块入口、边界测试格式与差异空白检查 | 通过 |

合计 3548 个测试通过，11 个忽略项未计作通过。core 内部源码已使用 `agent::api` 与 `agent::single` 新路径；原有导入路径由兼容别名和 re-export 保留，边界测试验证新旧路径指向相同类型。

本轮使用上文的临时 LLVM 链接参数；编译仍有仓库现存警告。日志为 `target/agent-layout-core-tests.log`、`target/agent-layout-migration-tests.log`、`target/agent-layout-workspace-check.log` 和 `target/agent-layout-build.log`。

## 循环迁回 core 后的验证结果（2026-09-20）

循环源码、4 个单元测试和 README 已迁至 `crates/openjiuwen-core/src/react_loop`，独立 crate 目录已移除。workspace 成员、core 依赖项和 Cargo.lock 不再包含新增循环包。

- 核心单元测试：2879 通过，0 失败，11 个既有忽略项，包含迁入的 4 个循环测试。
- Agent 依赖边界与兼容路径测试：2 通过。
- `cargo build -p openjiuwen-core`：通过。
- 循环模块格式检查、差异空白检查：通过。

本轮使用上文的临时 LLVM 链接参数和单测试线程；日志为 `target/react-loop-module-tests.log`、`target/react-loop-module-build.log`。

## 首轮 Agent 边界重构验证结果（2026-09-20，循环迁回 core 前）

| 检查 | 结果 |
| --- | --- |
| 独立循环驱动测试 | 4 通过 |
| 核心单元测试（串行） | 2875 通过，0 失败，11 个既有忽略项 |
| Agent 依赖边界与兼容路径 | 2 通过 |
| 独立迁移测试 crate | 667 通过 |
| workspace 编译检查 | 通过，包含 JNI、Python、Node 绑定 |
| openjiuwen-core 最终构建 | 通过，产物 `target/debug/libopenjiuwen_core.rlib` |
| 修改的关键文件格式与差异空白检查 | 通过 |

日志位于本地 `target/refactor-lld-probe.log`、`target/refactor-tests-final.log`、`target/refactor-migration-tests.log` 和 `target/refactor-workspace-check.log`。编译仍有仓库现存警告；本次没有将未运行的忽略项计作通过。
