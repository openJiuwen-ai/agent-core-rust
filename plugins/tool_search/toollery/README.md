# Toollery Tool-Search Plugin（TaiChu 移植版）

> 来源：TaiChu 仓 `plugins/jiuwen_core/toollery`（方案文档：TaiChu `docs/capabilities/toollery_plugin.md`）
> 移植目标：`plugins/tool_search/toollery`（本目录）
> 插件类别：`tool_search`（C ABI v3，`ToolSearchVTable`）
> crate 名：`toollery_search`（cdylib + rlib）

Toollery 是一个 **Skill 检索 / gating 插件**：在每轮 prompt 前根据用户请求和运行设备检索
Skill 候选，并对本轮可见的 Skill 集合进行临时收窄（gate）。Tool 定义始终由宿主完整提供，
Toollery 不生成、不索引、不裁剪 Tool。

核心特性：

- **Skill-only 检索**：只为 Skill metadata 建索引；Tool 不参与 fingerprint、metadata proxy、
  embedding 或召回。
- **dlopen 动态库 + C ABI + JSON 协议**：宿主通过 `plugin_entry` 装载，`ToolSearchVTable`
  的单一方法 `tool_search(instance, input_json, out)` 承载全部操作。
- **Fail-open**：插件加载、初始化、检索或协议解析失败时，prompt 继续走原始工具/技能集合，
  绝不阻断 Agent。
- **Session 隔离 + 共享资产**：插件按 `session_id` 保存 runtime 状态；proxy catalog 与持久化
  index 按 persistence root 共享，用 catalog revision 防止 session 使用过期内存索引。

---

## 1. 移植说明（与 TaiChu 原版的差异）

| 项 | TaiChu 原版 | 本移植 |
|---|---|---|
| plugin C ABI（`PluginHandle`/`ToolSearchVTable`/`PLUGIN_ABI_VERSION` 等） | `libs/taichu-plugin` | `openjiuwen-core`（`openjiuwen_core::plugin`，ABI 同为 v3） |
| 宿主能力胶水（`BuiltinPlugin`/`BuiltinToolSearch`/`PluginHostServices`/`PluginEmbeddingProvider`/`CatalogPublicationContext`） | `libs/taichu-plugin/src/host_services.rs` + `plugin_mgr/load.rs` | **vendored** 到 `src/host_services.rs`（仅保留 toollery 用到的面；数据库/模型调用能力未移植） |
| 受管 HTTP 执行器（`ExecutorHttpClient` + 重试/诊断） | `libs/taichu-network-executor` | **vendored** 到 `src/net_exec.rs`（最小实现，保留 30s 总限、最多 3 次尝试、500ms/1s 封顶 8s 退避、仅重试 429 与可重试网络失败、脱敏诊断） |
| `host_bridge.rs`（prompt hook 宿主桥） | `host-bridge` feature，依赖 TaiChu `core/agent-session` | 文件原样保留作参考；本仓无 `agent-session`，feature 为不可构建的标记，模块不参与编译 |
| workspace 归属 | TaiChu 根 workspace `exclude`（独立 workspace） | 同样保持**独立 workspace**（Cargo.toml 顶部空 `[workspace]`），不进入 jiuwen-core 根 workspace 构建 |
| 默认 embedding 端点 | 开发构建内置 MaaS DashScope 地址（`bundled-default-remote-endpoint`，默认开） | 保持一致；发布构建可去掉该 feature 移除默认地址 |

其余源码（`src/lib.rs`、`src/protocol.rs`、`src/engine/**`、`resources/`）与 TaiChu 原版逐行一致，
仅适配了上述依赖的导入路径。

## 2. 目录结构

```text
plugins/tool_search/toollery/
├── Cargo.toml                       # 独立 workspace；仅 path 依赖 openjiuwen-core
├── README.md                        # 本文档
├── resources/toollery/manuals/      # 测试 fixture / 历史基线（skills/ + tools/ + index.json）
└── src/
    ├── lib.rs                       # plugin_entry、ToolSearchVTable、session state、builtin 装配
    ├── protocol.rs                  # init_session / refresh_catalog / decide / mode / drop JSON 协议
    ├── host_bridge.rs               # TaiChu 宿主 prompt hook 桥（仅参考，本仓不编译）
    ├── host_services.rs             # [移植新增] vendored 宿主能力胶水（embedding/HTTP/builtin trait）
    ├── net_exec.rs                  # [移植新增] vendored 受管 HTTP 执行器（重试 + 脱敏诊断）
    └── engine/
        ├── config.rs                # ToolleryConfig、mode、policy、embedding 配置
        ├── docs.rs                  # tool / skill manual 数据结构
        ├── index.rs                 # embedding index
        ├── pipeline.rs              # 检索、聚合、打分、shortlist 管线
        ├── runtime.rs               # runtime 组装、persistence、resource hub
        ├── closure.rs               # 依赖 closure 扩展
        ├── persistence.rs           # catalog/manifest/index 持久化与跨进程文件锁
        ├── tool_domains.rs          # 工具域过滤
        ├── types.rs                 # QueryEmbeddingInput、ToolleryDecision 等类型
        └── backends/
            ├── flat_index.rs        # 平面暴力向量索引
            ├── host.rs              # 宿主提供的 embedding backend
            └── remote.rs            # OpenAI 兼容远程 embedding backend
```

TaiChu 宿主侧关键文件（移植时对应物）：

| TaiChu 文件 | 作用 |
|---|---|
| `libs/taichu-plugin/src/plugin_sdk/mod.rs` | `PluginKind::ToolSearch`、`ToolSearchVTable`、`PLUGIN_ABI_VERSION`（→ 本仓 `crates/openjiuwen-core/src/plugin/plugin_sdk/mod.rs`） |
| `core/agent-plugin/src/tool_search_bridge.rs` | `ToolSearchPromptHook`：把 loaded plugin 包装成 prompt hook caller |
| `core/taichu-core-sdk/src/runtime.rs` | 发现 `tool_search` plugin 后安装 prompt hook |
| `core/agent-session/src/session.rs` | `ToolleryHook` trait、`AgentSession::prompt` 前后调用点（→ 本仓参考 `src/host_bridge.rs`） |

## 3. 加载与装配流程（TaiChu 中的接线方式）

1. `.taichu.json` 通过 `plugins.tool_search = "toollery"` 激活 slot。
2. `plugin.json` / `plugin.example.json` 在 `plugins.installs.tool_search.toollery.installPath`
   声明动态库路径（或声明 `builtin: true` 走 Rust builtin 装配）。
3. `RuntimeBuilder::with_plugins` 调用 `core/agent-plugin::load_plugins_with_slots`。
4. `PluginManager` dlopen toollery 动态库并解析 `plugin_entry`。
5. loader 校验 `PLUGIN_ABI_VERSION` 和 `PluginKind::ToolSearch`。
6. 宿主构造 `ToolSearchPromptHookConfig`（注入 manuals dir、config file、tool domains），
   经 `SessionManagerModules.with_toollery_hook` 把 hook 安装到后续 session。
7. `AgentSession::prompt` 在 LLM 调用前执行 `before_prompt`（调用 toollery `decide`），
   prompt 后执行 `after_prompt` 恢复临时状态。

```text
maybe_check_compaction_before_send()
-> flush_pending_attachments_to_agent()
-> toollery_hook.before_prompt(session, text)   # init_session → decide → 应用 skill filter
-> agent.prompt_text(text)
-> toollery_hook.after_prompt(outcome)          # 恢复 active tools、清空 skill filter
```

`before_prompt` 的关键步骤：

1. 从 `AgentSession` 采集 registered catalog、active tools、visible skills、device 和 agent role。
2. `init_session` 恢复共享资产，并把 Skill metadata 拆成语义文档写入 `proxy-catalog.json`
   （名称/描述、`when_to_use`、trigger；不依赖 provider，Tool metadata 不进入此流程）。
3. 发带最新可见 keys 的 `decide`；能力覆盖不完整、`index_not_ready`、revision 不一致或
   `embedding_fallback:*` 时，插件返回 no-apply（fail-open）。
4. 有 `decision` 时写 interaction log；有 `apply` 时仅追加本轮召回的 Skill 元数据，
   tools 保持不变。

## 4. JSON 协议（`src/protocol.rs`，schema_version = 1）

单一 C ABI 方法承载全部操作，输入输出均为 UTF-8 JSON 字符串。

| op | 用途 | 关键字段 |
|---|---|---|
| `init_session` | 恢复共享资产并初始化当前 session runtime | `session_id`、`workspace_dir`、`persistence_dir`、`config`、`tool_domains`、`capabilities` |
| `refresh_catalog` | 发布 cache miss 的生成结果并刷新共享 index | `session_id`、`capabilities`、`generated_proxy_catalog` |
| `decide` | 根据本轮 query 计算 skill shortlist | `session_id`、`query.query_text`、`agent_role`、`runs_on`、`capabilities` |
| `set_mode` | 覆盖当前 session mode | `session_id`、`mode_override` |
| `get_mode` | 查询当前 session mode | `session_id` |
| `drop_session` | 删除 plugin 内部 session runtime | `session_id` |

`capabilities` 是宿主在 prompt 前采集的最小真实能力快照：

| 字段 | 说明 |
|---|---|
| `active_tools` | 当前 session 实际 active tool 名称集合；仅用于诊断，不参与检索 |
| `visible_skills` | 当前可见 skill 名称集合（来自 `AgentSession::get_visible_skill_names()`） |
| `agent_role` | `main` / `subagent` 等 interaction role |
| `parent_session_id` | child session 的父 session id；root session 为 `null` |
| `device_type` | 当前 runtime device type |
| `runs_on` | 归一化执行环境标签，如 `pc` / `phone` / `cloud` |
| `capability_fingerprint` | Skill catalog + generation recipe 内容指纹；不含 Tool metadata、model、凭据或 session id |
| `catalog` | 当前已注册 Skill 元数据；`tools` 为空 |

响应字段：`ok` / `mode` / `decision`（完整 `ToolleryDecision`，用于 trace）/ `apply`（可选应用计划，
存在时宿主才收窄本轮 Skill 候选）/ `always_on_skills` / `error` / `missing_capabilities`。

`apply` 的结构：

| 字段 | 说明 |
|---|---|
| `skill_filter` | 本轮允许展示的 skill 名称集合 |
| `active_tools` | 兼容与诊断字段；宿主不用它裁剪 Tool |
| `restore_after_prompt` | prompt 后是否恢复原始 active tools 并清理 skill filter |

## 5. Mode 语义与默认配置

| Mode | 行为 |
|---|---|
| `Disabled` | 不写 `decision`，不产生 `apply` |
| `DryRun` | 计算 `decision` 并写 trace，不修改 tools / skills（只观察召回质量） |
| `GateTest` | **默认模式**；计算 `decision`，从 shortlist 派生 `apply`，只检索本轮 skills 并追加元数据；tools 保持完整 |
| `RankOnly` | 协议和配置枚举已存在，prompt 渲染排序尚未接入 |
| `HybridGateRank` | 协议和配置枚举已存在，完整 gate + rank 渲染尚未接入 |

`ToolleryConfig::default()` 关键默认值：

| 配置 | 默认值 |
|---|---|
| `mode` | `GateTest` |
| `scope` | `Hybrid` |
| `policy` | `HybridGateRank` |
| `skill_top_k` | `30` |
| `proxy_score_floor` | `0.1` |
| `on_failure` | `BaselineOnly` |
| `persist_index` | `true` |
| `always_on_tools` | `SkillLoad`、`web_search`（仅 decision baseline，不控制模型 Tool 可见性） |
| `always_on_skills` | `[]`（GateTest 下常驻 Skill metadata，固定在历史消息之前，不占召回 Top-K） |
| `embedding` | 开发构建默认 remote、`text-embedding-v4`、MaaS OpenAI 兼容端点；发布构建不携带默认地址，必须显式配置 remote 或选 `Host` |

## 6. 使用方法（来自 TaiChu 仓）

### 6.1 激活 slot（`.taichu.json`）

```json
{
  "plugins": {
    "tool_search": "toollery"
  }
}
```

### 6.2 embedding 配置（`.taichu.json` 顶层 `toollery` 段）

来自 TaiChu `.taichu.example.json`：

```json
{
  "plugins": {"multi_agent": "jiuwen"},
  "toollery": {
    "embedding": {
      "api_key": "sk-your-dashscope-key",
      "base_url": "https://dashscope.aliyuncs.com/compatible-mode/v1",
      "model": "text-embedding-v4"
    }
  }
}
```

要点：

- `Remote` 模式必须显式传完整的 `base_url`、`model` 和 `api_key`；`api_key` 为空或缺失时
  Toollery 保持禁用（`init_session` 返回固定 configuration error，fail-open 不阻断会话）。
- Toollery **不会**从 `DASHSCOPE_API_KEY` 或旧 `.taichu.json providers[0].api_key` 静默补 key。
- 开发构建保留 MaaS 默认地址；发布 HAR 由
  `build_device_without_flutter.sh --exclude-internal-test-endpoints` 在编译期移除该默认地址。

HarmonyOS 端可显式选择宿主 embedding（走 Rust↔ArkTS tool executor 通道，固定 capability
`toollery_embedding`，宿主用 `registerHostToolExecutor("toollery_embedding", executor)` 注册）：

```json
{
  "embedding": {
    "kind": "Host",
    "provider_id": "huawei-label-analyzer",
    "backend_id": "doc-embedding-v1",
    "dimension": 1024,
    "max_batch_size": 16
  }
}
```

`Host` 模式约束：`provider_id`/`backend_id` 必须非空，`dimension` 非零正整数（1–256 之外报固定
配置错误）；宿主响应 identity 与向量维度必须与配置完全一致，三者共同构成持久化 manifest 的
backend identity，任一变化触发全量索引重建。缺 provider 或配置非法时 Host backend 直接不可用，
**不回退** `Remote`。

### 6.3 OHOS 内置安装声明（`plugin.json`）

```json
{
  "plugins": {
    "installs": {
      "tool_search": {
        "toollery": {
          "version": "0.1.0",
          "description": "Toollery skill/tool shortlisting plugin",
          "builtin": true,
          "compileBuiltin": true
        }
      }
    }
  }
}
```

TaiChu 构建脚本（`ci/scripts/build-ohos.sh`）对 `builtin: true` + `compileBuiltin: true` 的安装项
会启用 `builtin-toollery-tool-search` feature 并把 `libtoollery_search.so` 编进宿主。

### 6.4 桌面 / 开发调试动态库安装

```json
{
  "plugins": {
    "installs": {
      "tool_search": {
        "toollery": {
          "installPath": "target/release/toollery_search.dll",
          "version": "0.1.0",
          "description": "Toollery skill/tool shortlisting plugin"
        }
      }
    }
  }
}
```

`installPath` 指向已构建的动态库；不同平台扩展名为 `.dylib`（macOS）、`.so`（Linux/OHOS）、
`.dll`（Windows）。注意：需要远端 embedding 的生产安装必须走 `builtin=true`/`compileBuiltin=true`
（Rust host HTTP capability 只对 builtin 生效）；动态库安装仅适合不触发远端 embedding 的
兼容调试。

### 6.5 常驻 Skill metadata（`always_on_skills`）

宿主可在 `toolleryConfig` 对象中设置：

```json
{
  "always_on_skills": ["calendar", "mail"]
}
```

- 名称用 catalog 逻辑名（不是目录名或 Tool 名）；非法类型、空白名称在解析时拒绝。
- 仅 `GateTest` 生效：与当前 `visible_skills` 及已注册 catalog 求交，去重按名排序；
  不可见或未注册的条目不授予能力。
- 普通召回先排除常驻项再应用分数阈值和 `skill_top_k`；最终候选是两者并集；
  常驻项不占 Top-K，但占用 capability 子预算与最终请求总预算。

### 6.6 共享资产与持久化布局

`persistence_dir` 表示共享数据 root（标准 runtime 显式使用稳定的 `user_data_root`，
同一用户的不同 session workspace 复用一套资产）。插件统一写入：

```text
<persistence_dir>/.taichu/toollery/
├── proxy-catalog.json   # Skill proxy queries、source hash、recipe version；tool_manuals 为空
├── manifest.json        # embedding backend 与 skill: 命名空间下的 manual content hashes
└── index.json           # query text + embedding vectors
```

- `proxy-catalog.json` 是唯一事实源，由 metadata seed 创建并可由 `refresh_catalog` 增强；
  `manifest.json` 和 `index.json` 均可重建。
- Remote vector-space identity 是规范化 `base_url + model` 的脱敏 hash；不含 API key。
- 索引构建需要显式 embedding 配置；进程内按 `persistence_dir + vector-space identity +
  request identity` 共享索引，跨进程在 prompt-time 重读 catalog revision 发现其它进程发布。

### 6.7 Tool Domains

Runtime 把当前可用工具域转换成 Toollery wire domain：

| Domain | 含义 |
|---|---|
| `basic_tool` | 基础内置工具 |
| `grep` | 搜索 / grep 类能力 |
| `bash` | shell / command 类能力 |
| `web` | web / browser / network 类能力 |
| `device` | 端侧设备能力 |
| `cron` | automation / cron 类能力 |
| `skills` | skill 召回与可见性 |
| `agent` | subagent / app-controller 类 agent 能力 |

### 6.8 失败与降级（fail-open）

| 失败点 | 处理 |
|---|---|
| 找不到 `plugin.json` 或 installPath 无效 | loader 记录诊断，runtime 不安装 hook |
| dylib 加载失败 / ABI 不匹配 / kind 不匹配 | loader 记录 warning，返回空 plugin bundle |
| `init_session` 失败 | 当前 prompt 不 gate，后续 prompt 可再次尝试初始化 |
| 远端 embedding 缺少 host-managed HTTP capability | `init_session` 明确失败，不构造裸 client |
| 当前可见能力 metadata proxy 未覆盖 | 补齐前返回 no-decision / no-apply |
| index 正在恢复或刷新 | 返回 `index_not_ready`；后续 prompt 重试 |
| `decide` 调用失败或响应 JSON 无效 | 返回 `ToolleryHookOutcome::noop()` |
| response 无 `apply` | 只写 `decision`，继续投影完整原始 tools / skills |
| prompt 执行完成 | 清理临时 skill filter；历史元数据锚点保留 |

### 6.9 构建与验证命令（TaiChu 口径）

TaiChu 仓内（原路径）：

```bash
cargo check --manifest-path plugins/jiuwen_core/toollery/Cargo.toml
cargo check --manifest-path plugins/jiuwen_core/toollery/Cargo.toml --features host-bridge
cargo test  --manifest-path plugins/jiuwen_core/toollery/Cargo.toml
cargo test  --manifest-path plugins/jiuwen_core/toollery/Cargo.toml --features host-bridge
cargo check -p agent-plugin
cargo test  -p agent-plugin
```

本仓对应命令（`--features host-bridge` 在本仓不可用，见 §1）：

```bash
cargo check --manifest-path plugins/tool_search/toollery/Cargo.toml
cargo test  --manifest-path plugins/tool_search/toollery/Cargo.toml
```

### 6.10 运行时验证关注点

- 启动日志出现 `loaded context_engine=<none> tool_search=toollery`。
- 启动日志出现 `installed tool_search prompt hook`。
- interaction JSONL 中出现 `toollery_decision`（以及跳过时的 `toollery_debug`）。
- `DryRun` 下模型输入仍保留原始 tools / skills。
- `GateTest` 下 prompt 前只用 skill filter 渲染本轮候选；active tools 与 Toollery 执行前完全一致。

## 7. 在 jiuwen-core 中的构建与注册

本目录是**独立 workspace**（与 TaiChu 相同策略），不加入根 `Cargo.toml` 的 members，
`cargo check --workspace` 不受影响。单独构建：

```bash
# 编译检查（产出 cdylib：target/release/toollery_search.dll / libtoollery_search.so）
cargo build --release --manifest-path plugins/tool_search/toollery/Cargo.toml

# 运行测试（含协议、pipeline、persistence、backend、重试契约）
cargo test --manifest-path plugins/tool_search/toollery/Cargo.toml
```

在宿主 `plugin.json` 中注册（与现有 demo 插件同构；根 `plugin.json` 已包含 toollery 条目）：

```json
{
  "plugins": {
    "installs": {
      "tool_search": {
        "jiuwen": { "installPath": "target/release/jiuwen_search.dll", "version": "0.1.0" },
        "toollery": {
          "installPath": "plugins/tool_search/toollery/target/release/toollery_search.dll",
          "version": "0.1.0",
          "description": "Toollery skill/tool shortlisting plugin (ported from TaiChu)"
        }
      }
    }
  }
}
```

宿主装载（openjiuwen-core `PluginManager`）：

```rust
use std::collections::HashMap;
use openjiuwen_core::plugin::PluginManager;

let mut manager = PluginManager::from_config_files(&["plugin.json"])?;
let slots = HashMap::from([("tool_search".to_string(), "toollery".to_string())]);
let failures = manager.load_slots(&slots);
// 通过 manager 的 tool_search 句柄调用：输入 §4 的 JSON，返回同协议 JSON
```

对每个会话的调用序列（宿主侧胶水需自行实现，TaiChu 参考实现在 `src/host_bridge.rs`）：

```text
init_session(session_id, workspace_dir, persistence_dir, config, capabilities)
  → refresh_catalog(generated_proxy_catalog)   # 有 cache miss 时
  → decide(query_text, capabilities)            # 每轮 prompt 前
  → set_mode / get_mode                        # 可选
  → drop_session(session_id)                    # 会话结束
```

## 8. ABI 与内存所有权

- 插件导出唯一符号 `plugin_entry() -> *mut PluginHandle`（`PLUGIN_ABI_VERSION = 3`，
  `PluginKind::ToolSearch = 2`）。
- ABI 只承载 UTF-8 JSON：输入由宿主分配传入；输出为 plugin-owned NUL-terminated 字符串，
  宿主通过 `free_string` 释放。
- 直接调用示例见 `plugins/tool_search/jiuwen/src/lib.rs`（同仓 demo 插件）与
  `crates/openjiuwen-core/examples/plugin_demo.rs`。

## 9. 边界与约束

- Toollery 是工具/技能检索和 gating provider，**不是**通用工具执行 ABI。
- 新工具仍应通过宿主 Tool 注册机制注册；Toollery 不执行工具。
- 插件不能绕过宿主直接改写 tool registry；只能通过 `apply` 请求临时收窄可见集合。
- 宿主不从 `decision` 自行推导 gate 集合；真正应用计划必须由插件显式返回 `apply`。
- `GateTest` 是默认模式，只筛选 skills 且 active tools 保持完整；`DryRun` 用于只观察
  `toollery_decision` 而不应用 gate。
- `RankOnly` / `HybridGateRank` 需要 prompt rendering ranking 接入后才算完整可用。

## 10. Embedding 网络执行边界

生产 Toollery 以 trusted builtin 方式运行时，宿主通过 `PluginHostServices` 注入受管 HTTP
capability；本移植中该边界由 `src/net_exec.rs` 提供等价语义：

- 每个 embedding batch 是一个独立 logical HTTP operation，absolute total deadline 30 秒
  （覆盖 attempt 与 backoff）；
- 最多 3 次物理 attempt，退避 500ms、1s，上限 8s，无 jitter；
- 只显式重试 HTTP 429（经显式状态允许表）和判定可重试的网络失败；5xx 保持一次；
- POST JSON body 按次重建，以 `ExplicitReplaySafe` 明确接受有界 at-least-once replay；
- provider response body、鉴权值和原始网络错误不写日志，失败只暴露稳定状态/类别
  （`HttpDiagnosticsHandle` 仅含脱敏计数与类别）。
