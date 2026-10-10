---
name: openjiuwen-core-rule-check
description: 检查 openjiuwen-core/src 是否违反依赖分层规则一~四（自上而下、不允许反向依赖），输出按生产/测试分类的违例清单
---

# openjiuwen-core 依赖分层规则检查

> **正本就在仓内**（`jiuwen-core/.claude/skills/openjiuwen-core-rule-check/`，2026-10-08 起）：
> 与 `check.sh`、规则全文一并随仓库分发，团队成员 clone 即可用，**修订在此进行**。
> `~/code/hupii_docs/skills/openjiuwen-core-rule-check/` 是**归档副本**（勿在其中单独演进）；
> 此处改完再整份拷一份过去，保持镜像。

对 `crates/openjiuwen-core/src`（仅非 `jiuwen-` 前缀模块）执行规则一~四的
机器断言。规则全文见仓内
`.claude/rules/jiuwen-core-openjiuwen-core-structure-rules.md`（归档副本在
`~/code/hupii_docs/`）。

## 规则速记（2026-10-08 第二轮修订版）

- **规则一（主干分层，禁止反向）**：
  `{a2a/server, runner} → {duplexagent, single_agent} → controller → {session, context, memory} → {tools, models, store} → common`
- **第 3 层为 `{controller, graph, operator}` 三个平行模块**（2026-10-08 定层）：
  graph 是图执行内核（出边只到第 0–2 层：common 25 / session 22 / store 3），
  operator 是原子执行单元（common 11 / models 8 / session 7 / tools 4），三者
  **互不引用**（实测零）。**唯一成对例外**：`controller ↔ single_agent`
  （§3 注记，Java 包结构强制的类型环；`single_agent` 侧白名单四型
  `BaseAbilityManager` / `AgentCard` / `ReActAgent` / `ReActAgentConfig`）。
- **第 1 层为 `{tools, models, store, sys_operation, plugin}`**（后两者 2026-10-08
  定层）：sys_operation 出边只有 common（被 context/runner 消费）；plugin 零出边、
  零消费方（保留并定层）。`models → tools::tool_info::{ToolInfo, McpToolInfo}`
  已收编合法（§3 注记），第 1 层其余互引仍按违例报。
- **第 4 层另有 `workflow`**，与 agent 编排带**平行**（不在带内）：可依赖第 0–2 层
  全部 + `graph` + `global_resource_registry` 的模型视图；**仅 `components/` 子目录**
  可依赖 `single_agent`。
- **规则二（远程访问旁路）**：`{duplexagent, single_agent} → remote_agent_access →
  a2a/client`（+ `a2a/common` 共用面）；agent 编排层不得直连 `a2a/*`。**成文例外**：
  `duplexagent` 的三个 Java 镜像文件（`remote_a2a_stream_bridge.rs`、
  `delegation/remote_a2a_progress_event_parser.rs`、
  `delegation/remote_agent_delegation_rail.rs`）可直连 `a2a/client` + `a2a/common`。
- **规则三**：`{duplexagent, single_agent, multi_agent} → global_resource_registry`（旧名
  `global_tool_registry` / `global_model_registry` 为其两个视图的 re-export 别名，两个名字都要盯）。
- **规则四**：`runner → global_resource_registry`；**规则四之二**：`{multi_agent, runner} → multi_agent_bridge`。

## 执行

```bash
bash .claude/skills/openjiuwen-core-rule-check/check.sh
```

（脚本默认到 `~/code/jiuwen-core/crates/openjiuwen-core/src` 下执行检查，
仓库在别处时用 `JIUWEN_CORE_HOME` 环境变量指定。）

配套**机器门禁**（`cargo test -p openjiuwen-core` 即跑，权威口径：过滤注释 +
在首个 `#[cfg(test)]` 处截断）：`tests/arch_store_layers.rs`（断言一）、
`arch_memory_layers.rs`（十~十三）、`arch_multi_agent_layers.rs`（multi_agent 四条 + 端口 D9 白名单 +
**断言十六**：`single_agent` 不得命名 `duplexagent`，文件级除名 `single_agent/rail/mod.rs`，2026-10-10 新增）、
`arch_graph_independence.rs`（**断言十四**：graph 不得依赖第 3 层及以上）、
`arch_controller_layers.rs`（**断言十五**：controller 层界 + 成对例外四型白名单，2026-10-08 新增）。

## 结果解读

1. 每个命中行前缀 `PROD` / `TEST`（按 `#[cfg(test)]` 门控位置判定）：
   - **PROD = 生产代码违例**，过线标准为零；
   - **TEST = test-gated 引用**，允许存在，但必须在规则文档 §5 显式记录。
2. **既定在案项不算新违例**（对照规则文档 §5 表格核对状态）：
   - `#4` session→workflow —— **已修 2026-10-08**（步 1 `050c9ea`）；
   - `#7` store 测试→session ×12（test-gated，生产零口径）；
   - `#8` models→tools ToolInfo ×6、`#9` controller→single_agent ×10、
     `#10` duplexagent→a2a ×5 —— **2026-10-08 第二轮全部收编关单**（§3 注记）；
   - `#13` session→graph 仅测试 ×3（`#[cfg(test)]` 内 `crate::graph::GraphInterrupt`，生产零口径）；
   - #11 端口余 1 处 test-gated `crate::runner`（`global_resource_registry.rs:200`）；
   - `model_call_id_context.rs` test-gated `rrc` 共入回归引用（刻意保留）。
   **§5 至此再无未处置的存量违例。**
3. **同层引用的口径**（2026-10-08 改写，原文此处自相矛盾）：
   - 第 4 层带内 `{duplexagent, single_agent, multi_agent}` 互引**合法**（§3 注记）；
   - 第 3 层 `{controller, graph, operator}` 三者**互不引用**；唯一例外是
     `controller ↔ single_agent` 的成对边（§3 注记，白名单四型）；
   - 第 2 层组内 `session` / `context` / `memory` **互不引用**——**例外**：单向
     `context → session` 已收编合法（§3 注记，2026-10-08）；`memory` 与另两者互不引用
     （断言十/十二把守）；
   - 第 1 层组内 `models → tools::tool_info::{ToolInfo, McpToolInfo}` 已收编合法；
     `tools` / `models` / `store` / `sys_operation` / `plugin` 五者间其余互引**仍按违例报**
     （`store` 侧由 `arch_store_layers.rs` 白名单把守）；
   - **`workflow` 不在第 4 层带内**，它对 `duplexagent` / `multi_agent` 的同层边无豁免
     （`components/ → single_agent` 是 §3 注记的**组件级**豁免，不是带内边）。
4. **拍板合法边**（规则文档 §3 注记）命中时不算违例：session→store、
   session→models、store→models、`models→tools::tool_info::{ToolInfo,McpToolInfo}`、
   `controller ↔ single_agent`（四型）、`duplexagent` 三文件的 a2a client 面、
   `workflow/components → single_agent`（**仅 components/**）。
   **`store → graph` / `session → graph` 的旧注记已于 2026-10-08 作废**——命中即违例
   （graph 已是第 3 层）。
5. **端口文件自身**：`global_resource_registry.rs` 合法依赖 = `common`（`TagMatchStrategy`）
   + 两个视图类型 `tools::Tool` / `models::model::Model` + **`single_agent` 三型**
   `AgentCard` / `BaseAgent` / `AgentFactory`（D9 例外，白名单由
   `arch_multi_agent_layers.rs` 判定）+ 测试内 session 类型；`multi_agent_bridge.rs`
   无例外。
6. 行首 `//` / `//!` 的 doc 注释路径已被脚本过滤；若发现 doc-only 边
   （如 doc 链接里的 `crate::a2a::…`），单独列出并建议顺手清理。

## 输出格式

按断言分组：断言号 → 命中行（`PROD/TEST file:line`）→ 每断言 PROD/TEST
计数 → 结论（过线 / 违例清单，新违例对照在案项标注"新增"）。

新发现的 PROD 违例应在报告后**追加到规则文档 §5 表格**（编号顺延、注明
发现日期），必要时同步《jiuwen-core-models-tools-session-store依赖收紧-方案与计划》。
**待定层模块现为 0**（`plugin` / `operator` / `sys_operation` 已于 2026-10-08 定层）；
再出现未归类模块时，先按规则文档 §7.3 补规则再动代码，别让门禁替规则做决定。
