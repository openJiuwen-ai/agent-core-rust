# 路线 B'：jiuwen_core C++ shim（产物部署名 `libjiuwen_core.z.so`）

本轮修复、测试与兼容边界见 [2026-10-14 修复记录](../../../docs/cpp-api-fixes-2026-10-14.md)。下文设备测试和早期版本数字是历史记录，不代表本轮修改已上板。

> **一句话**：对外保持旧 `jiuwen::` / `common::` C++ 接口（头文件与 tvservice 现用完全一致），
> 内部把调用转发到 Rust 内核的 C ABI——capi 以 staticlib **静态合入**，产物为**单个共享库**。
> tvservice **不改业务源码、不改头文件**，只改 `BUILD.gn` 预编译库指向，重编译后即运行在 Rust 内核上。
>
> 本目录属 `openjiuwen-capi` crate：shim 是该 C ABI 的 C++ 兼容消费层，与 `examples/cpp/`
> 同属"如何从 C++ 使用 capi"的范畴；capi 头（`../capi_include/openjiuwen/openjiuwen.h`）与本目录并列，
> 对外公开头（tvservice 消费面）在 crate 顶层 `../include/`（平铺）。
> 配套详勘（接口面逐条映射、硬点 H1–H10）与验证日志在迁移交付包，不在本仓。

---

## 一、目录结构

| 路径 | 说明 |
|---|---|
| `src/`（10 个 .cpp + `shim_detail.h`） | shim 实现（`shim_detail.h` 为内部私有头，不属对外编译面；`arkts_bridge.cpp` 为 ArkTS 回调桥，仅 OHOS 生效） |
| `../include/` | jiuwen-lite 对外头文件快照（tvservice 消费面，`nlohmann/json.hpp` 保留原目录层级） |
| `tools/shim_selftest.cpp`、`tools/api_regression.cpp` | 基础自测与公开接口行为回归，均接入 CTest |
| `BUILD.gn` | OHOS 侧构建骨架（`ohos_shared_library`，备选；capi 静态合入） |
| `build-host.sh` | 宿主机（WSL x86_64 + clang/libc++）闭环构建 + 自测（capi 静态合入） |
| `wsl-shim-ohos.sh` | aarch64 交叉编译（OHOS prebuilts clang + NDK sysroot，capi 静态合入）+ 符号面三查 |
| `wsl-shim-diff.sh` | 旧库 vs shim 导出面对照 |

> **头文件编译面自包含**：`../include/`（crate 顶层接口目录，与
> `capi_include/` 并列）保留 tvservice `jiuwen-lite/include` 的公开目录布局，
> 并随 shim 一起提供 nlohmann/json 单头文件；构建不读取外部工程源码。
> 产物以预编译库形式放 tvservice 仓 `third_party/jiuwen-lite/lib/arm64-v8a/`。
>
> ⚠️ **capi 已静态合入（单库交付）**：`libopenjiuwen_capi.a` 在 shim 链接时静态并入，
> 产物只有一个 `libjiuwen_core.z.so`，NEEDED 不再依赖 `libopenjiuwen_capi.so`。
> 进程内**不得再加载独立的 capi 共享库**——否则会出现两套 Rust runtime / 注册中心互不可见的分裂。

## 二、工作原理

```
tvservice（业务源码零改动）
   │  #include "Component.h" / "Workflow.h" / "Agent.h" / "PromptHook.h" ...
   │  （头文件与旧 libjiuwen_core.z.so 时期完全一致）
   ▼
libjiuwen_core.z.so（单库交付）
   ├─ shim（C++，10 个 TU）—— 对外旧 jiuwen::/common:: ABI
   │     │  openjiuwen_* C ABI（库内调用，符号不外泄）
   │     ▼
   └─ libopenjiuwen_capi.a（Rust C ABI 层，69 导出，静态合入）
         ▼
      openjiuwen-core（Rust 内核）
```

关键机制：

1. **虚表 → C 回调结构体**：tvservice 组件子类照常 `override Run`；shim 内 `ComponentTrampoline`
   持懒建实例并以 `openjiuwen_component_run_fn` 注册进 capi → 引擎按节点派发 `run` →
   真实子类的 `Run(ComponentIOInfos, RuntimeContext)` 被调用（`jiuwen.switchCase` 由
   `SwitchTrampoline` 承载）。
2. **声明式输入求值（旧引擎契约）**：「组件输入由引擎按 inputs 声明求值后传入 Run」——
   shim 用 `thread_local` 的 `RunState` 栈承载请求输入与各节点输出，解析
   `${user.inputs.a.b}` / `${nodeId.field.sub}`（点分下钻，对象 key 与数组下标皆可）。
3. **switchCase 分支语义**：分支值为表达式（`==` / `!=` / `||` / `&&` / 裸 token，空 = default
   兜底）；组件输出 `{"_branch": <branchId>}` 驱动条件边。
4. **双注册面**：`Workflow` 既以「工具」形态注册进 capi（react agent 的调用面，对应 tvservice
   `AddWorkflows` 用法），也登记到 capi workflow registry（供节点 `type:"workflow"` 引用）。
5. **注册中心**：`ComponentCreators`（键 = 组件 type）/ `ToolCreators`（键 = 工具名）/
   `WorkflowCreators` / `AgentCreators` 四张表 + `ResourceManager::GetInstance()` 单例。
6. **Trace 双轨**：本地 `TaskTraceManager`（在途登记 / 查询 / 汇总）+ capi 导出转发
   （span 按 startMs 排序合并，epoch→相对换算）；首次 `RegisterSidecarFlusher` 时挂接 capi flusher。
7. **AnyValue / 消息族纯本地实现**：30+ 个显式构造逐分支落地（与旧 C++ 实现一致），
   `BaseMessage` 族角色常量一致，不经 Rust。
8. **宿主注入（Rust 引擎回调 C++ 宿主）**：`RegisterModel`（内核 `ModelClientFactory`
   SPI）/ `RegisterIntent`（ArkTS intentExecute 桥）/ `RegisterAgent`（委派工具）把
   消费方实现注入 Rust 引擎；回调链 = 引擎 `spawn_blocking` → `openjiuwen_json_call_fn`
   trampoline → C++ 宿主（详见折衷 13）。内核只定义 trait/注册点，无 capi 依赖倒挂。

## 三、tvservice 接入（实际采用"预编译库"路线）

1. **预编译库（单库）**：shim 产物直接命名 `libjiuwen_core.z.so`（tvservice 的 prebuilt
   目标名/`deps` 零改动），单独放 tvservice 仓 `third_party/jiuwen-lite/lib/arm64-v8a/`
   即可——capi 已静态合入，`services/BUILD.gn` 不再需要 `openjiuwen_capi` 预编译目标。
2. **头文件零改动**：crate 顶层 `include/` 与 tvservice 对外公开头保持一致，
   tvservice 接入时继续使用原有 include 路径。
3. **设备部署**：只部署这一个 `.so`（如 `/vendor/lib64/`）；旧版随附的
   `libopenjiuwen_capi.so` 必须移除，避免与库内静态合入的 Rust 内核状态分裂。
4. 备选：本目录 `BUILD.gn` 为"OHOS 树内源码编译"骨架（未在 OHOS 构建树上验证，
   首次接入需按实际 gn 环境微调 `deps` / `part_name` / `subsystem`）。

## 四、历史版本验证证据

| 验证项 | 结果 |
|---|---|
| capi 单元测试（含 skill / WaitForUserInput / 组件交互 / token 账本 / 宿主注入 / 模型流式 / 委派转发回归） | **60 / 60 PASS**（并行/串行双跑） |
| 宿主机闭环自测（v4，含宿主模型全链路 / 意图 / 子智能体注册回归） | **37 / 37 PASS**（`RESULT: PASS (failures=0)`） |
| OHOS aarch64 交叉编译（v3） | exit 0，ELF `ARM aarch64`，772,928 B，MD5 `a4d02847…` |
| 符号面①：`jiuwen::`/`common::` 业务符号未定义数 | **0**（全部自含） |
| 符号面②：openjiuwen 依赖 | capi 69 导出内闭环 |
| 符号面③：新旧库导出对照（v1 时点） | 旧 214 vs shim 227，覆盖 169（78%）；v3（两轮语音修复后）导出增至 234 |
| 设备推包 dlopen 冒烟 + 直链自测 | 通过（25/25，`/vendor/lib64` 场景） |
| tvservice 真实编译接入（25 文件 / 29 引用点） | 成功，32 个业务符号全覆盖 |
| 真机整链（4 文件换装） | tvservice 正常运行（27 线程、tokio worker 就绪、零崩溃） |
| 语音实测 | 问题 ① 已修复上板复测通过；问题 ② 修复已上板（见下节） |

**符号面③ 缺失条目逐类核验（无链接障碍）**：全部为 std 运行时符号——
`std::exception` 族的 typeinfo/typeinfo_name（15 对）、`stringstream/ostringstream/ifstream/filebuf`
的 vtable 与 construction vtable（libc++ 运行时或消费方 TU 提供），
外加 3 个 **weak vtable**（`jiuwen::Tool` / `jiuwen::BaseModel` / `jiuwen::AIMessage`，
由消费方 TU 自身的 vtable 发射提供）。tvservice 侧按现有方式链接即可解析。

## 五、顺带修复的引擎 bug（`workflow.rs` 执行序）

shim 自测暴露：无显式 `output` 节点时，workflow 最终结果错取 `{"_branch":"ok"}`
（switch 节点输出）而非末节点输出。根因：引擎原用 `outputs.iter().last()` 取
`serde_json::Map`（**BTreeMap 字典序**）的最后键——`n_switch` 字典序恰在 `n_end` 之后，
与执行顺序无关。修复：显式跟踪 `last_executed: Option<(String, Value)>`，以**执行序**
最后节点兜底（workflow.rs 794 → 799 行），30/30 单测回归通过。

## 六、语音实测修复记录（两轮，均在 `src/agent_bridge.cpp`）

### ① 「你好九问」唤醒后报 "AI agent error"

- **根因**：tvservice 的 agent 配置依赖内核内置工具 `InteractionTool`（旧 C++ 内核内建），
  Rust 内核未提供 → agent 构建失败。
- **修复**：shim 内建注册 `InteractionTool`（openjiuwen 回调工具形态）；顺带开 hilog
  诊断通道（tag `Jiuwen-Shim`）。
- **验证**：宿主 26/26 回归 → 上板复测通过。

### ② 字幕显示 "model_client_config is required"

- **根因（三层，Rust `ensure_llm` 契约 vs tvservice loader 传参差异）**：
  1. Rust 侧要求嵌套 `model_client_config`（`client_id`/`client_provider`/`api_key`/`api_base`），
     tvservice 只给平铺 conf；
  2. apiKey 带 `Bearer ` 前缀（tvservice loader 所加；Rust 自拼 Authorization → 双前缀）；
  3. apiBase 为完整 URL（含 `/chat/completions` 后缀；Rust 会再拼一次后缀）。
- **修复（`EnsureAgent` configure 段）**：剥 `Bearer ` 前缀、剥 `/chat/completions` 后缀、
  组嵌套 `model_client_config`、conf 原样透传为 `model_config_obj`（去 `model_provider`、
  补 `model_name`）；provider 现取 `conf["model_provider"]` 显式指定值（宿主 `RegisterModel`
  注册名，第三轮起支持透传），缺省 "openai"（FormatType 四枚举 DASHSCOPE/OPENAI/DEEPSEEK/GLM
  均为 OpenAI 兼容端点）。
- **验证**：宿主 26/26 → aarch64 v3 推板换装 → tvservice 重启加载成功。

## 七、公开接口当前状态

- `RemoteExecute`：按原 `CloudEdgeCollab` 保留有效 context 返回空成功、空 context 返回错误；没有实现远程服务协议。`runOnCloud` 同样保持原空实现语义。
- `RegisterDB`：保存并校验宿主工厂；`DeleteMemory(LONG_TERM, ALL)` 调用 RDB/VDB 的 Init/Delete，并传播失败。
- `DeleteMemory(SHORT_TERM)`：同时清除 ContextEngine 缓存和 checkpoint，避免下一轮恢复旧历史。
- 模型多轮消息、配置透传、动态 PromptHook、Skill 开关、子图绑定、工作流取消以及工作流工具交互均有公开接口回归。
- `NotifyTimeout/NotifyCancel/GetStreamFilter/ProcessStreamInput` 的宿主覆写已接入调度；外部流遵守 mode 和 headers 过滤。

## 八、已知折衷（语义决策）

1. `Agent::Invoke` 走 capi 流式通道：回调逐 chunk 收到 `llm_output` / `llm_usage` / `interaction`
   等流事件（`options.timeout_ms = 0` 保持阻塞直至终态，与旧 Invoke 一致）。
2. PromptHook 在每次模型调用时读取全局表；注册和清理均影响已有 Agent。
3. `Workflow::AddSubWorkflow` 真实现为"可达性保障"：确认目标已登记到 capi workflow
   registry（节点 `type:"workflow"` 运行期按 id 解析），本地有定义而未注册时兜底补注册，
   未知 id 显式返回 false。
4. `JsonToAnyValue` 对象折衷为 `JsonString` 保真（`AnyValue` 无通用对象分支；出方向 `AnyValueToJson` 完整）。
5. `SummarizeTask` 的 token 统计经 `llm_usage` chunk 透传：shim 按任务（键 = requestId）累加
   input/output tokens 并记录单次最大值，`ClearTask` 时清账；时序/状态数仍走本地汇总。
6. `GetWorkflowImpl` 返回 shim 内部 pimpl（capi 句柄包装），非内核原生对象。
7. 注册键 = 组件 type（无 version 维度；同名后注册覆盖前者）。
8. Trace 双轨：`BeginTrace` 登记的**在途** trace 不参与 Rust 侧导出，End 落地后合并。
9. `Tool::WaitForUserInput` 经 capi InteractionBroker 接通（工具回调线程内阻塞等待，超时/取消
   按响应类型回填）。
10. skill 工具化：`RegisterSkill`/`ListSkills`/`SetSkillEnabled` 转发 capi（目录扫描、同名
    keep-first、disabled 只翻集合不移除工具——对齐旧 SkillLoader 语义）；`skillNames` 为预留字段。
11. 组件流/交互上下文（thread_local）：`InvokeWorkflow` 把消费方 stream callback 压进执行
    线程的 `ComponentStreamScope`，节点 `Run` 内的 `StreamOutput`（直接投递）与
    `Component::WaitForUserInput`（interaction 事件经 `openjiuwen_interaction_wait` 的 emit
    回调投出，UI 回 `SubmitUserInputResponse` 唤醒）共用该通道；未传 callback 时前者
    丢弃 + WARN、后者显式 ERROR。节点体留在调用线程（引擎契约）；定时等待在专用 OS
    线程上 `handle.block_on`（tokio worker 内嵌套 block_on 会 panic，timer 在该线程的
    async 块内构造）。组件交互经 PendingInteractions 登记表路由：scope 携带拥有本次
    运行的 AgentController，`SubmitUserInputResponse` 查表定向回填。
12. `RegisterMCPServer` 双格式：旧 `{"toolServers":{...}}`（原版 ConfigParser wire）在
    适配层转换后逐服务器注册（sse 连接地址 = url + endpoint、isActive=false 跳过、
    headers → auth_headers、sslVerify → verify_ssl、sslCert/sslCAInfo → ssl_cert；
    timeout/sslKey 无内核载体，日志说明），新格式（单服务器 `McpServerConfig`）直传
    `openjiuwen_resource_register_mcp_server` → 内核 `add_mcp_server`；重复 server_id
    同配置幂等、异配置报错。
13. 宿主注入三件套（对齐原版 ResourceManager 三注册面，Rust 引擎回调 C++ 宿主）：
    - `RegisterModel`（provider 名 + BaseModel 工厂）经内核 `ModelClientFactory` SPI
      （`register_factory`）注入；**消费方需在 agent 配置 `conf["model_provider"]` 里
      指定注册名**（缺省 "openai"）；宿主 provider 无 api_key/api_base 时也生成
      `model_client_config`（`ensure_llm` 硬要求）。wire 对齐原版 LLMComponent：
      `content["messages"] = AnyValue(vector<BaseMessage>)`（可选 `content["tools"]`），
      回复取 AIMessage（含 tool_calls / usage_metadata）。**流式**（`BaseModel::Invoke`
      的流回调）：`RegisterModel` 经 `openjiuwen_resource_register_model_provider_stream`
      双入口注册，`ModelStreamTrampoline` 把宿主 `Invoke(content, callback)` 的增量
      (content, index, StreamCode) 逐 chunk 透传给 Rust 侧——agent 流不再单 chunk 降级；
      收尾 chunk 只带 tool_calls/usage，不重复已流出文本；不吐增量的宿主自动退回
      整段单 chunk。
    - `RegisterIntent`：OHOS 上经 `ArktsWrapper().invoke("intentExecute", payload)` 回调
      宿主 ArkTS；空回复落 "Call intent tool finished"（原版同款）；非 OHOS 返回
      提示文本（原版同款，非错误）。
    - `RegisterAgent` + `AddAgents`：子智能体以「委派工具」形态挂接（工具名 = 智能体名），
      运行时独立会话同步 `Invoke`（"delegate-N"），Response 以 `{"errorCode","status",
      "message"}` JSON 回填。**流事件转发 + 取消传递**（对齐原版 CallSubAgent）：子
      Agent 的增量/interaction 经 `openjiuwen_tool_emit_stream_chunk` 投到父会话流
      （interaction 由子侧先登记 PendingInteractions，父侧 insert-if-absent 不覆盖，
      SubmitUserInputResponse 按子会话路由）；父 `Agent::Cancel` 经委派登记表定向取消
      子 Agent（递归传递孙代），父运行中途消失（通道关闭）亦触发子取消。
    - `Agent::AddTools` 自动并入已启用 skill 工具（`openjiuwen_skill_enabled_tool_names`，
      原版 MergeSkillTools 去重语义）；workflow 节点 `jiuwen.workflowComposite` 转换为
      `type:"workflow"` 子图节点（ref = `configs.fields[reference][id]`）。
    - 回调链：Rust 引擎（`spawn_blocking`）→ C ABI `openjiuwen_json_call_fn` trampoline
      → C++ 宿主实现；回复经 thread_local buffer 承载（Rust 侧在调用返回前拷贝），
      空 view = 失败信号。**依赖方向**：内核定义 trait/注册点，capi 实现并注入——内核
      不依赖 capi，无倒挂。错误码对齐原版：RegisterModel/RegisterIntent 失败 →
      INVALID_PARAM；AddAgents 空/名字空 → AGENT_NAME_IS_EMPTY；查不到 →
      GET_AGENT_INFO_FAILED。

## 九、构建方法

### Windows 宿主机

Windows 可通过 `build-windows.ps1` 使用 MSVC/CMake 编译 shim 和 selftest；这条路径生成
`jiuwen_core.z.dll`，仅用于 Windows 宿主机验证，Linux/OHOS 统一生成
`libjiuwen_core.z.so`，使用下方的 clang/libc++ 脚本。

```powershell
# 仓根目录执行（脚本自相对，任意检出位置可跑）
.\crates\openjiuwen-capi\cpp\build-windows.ps1
```

要求：Visual Studio 2022 C++ 工具链、CMake，以及与当前 MSVC target 匹配的
`target\release\openjiuwen_capi.lib`（staticlib，静态链入 shim DLL，产物无需随附
`openjiuwen_capi.dll`）。Windows 路径中的 `libhilog.so` 动态加载会自动关闭，
诊断日志回退到 stderr；Linux/OHOS 的 `dlopen("libhilog.so")` 行为保持不变。

> **capi 静态合入**：三条构建路径均把 capi 的 staticlib（`libopenjiuwen_capi.a` /
> `openjiuwen_capi.lib`，cargo 构建 cdylib 时同步产出）直接链入 shim，并加
> `-Wl,--exclude-libs,ALL` 隐藏静态库符号——合并后导出面对照（`wsl-shim-diff.sh`）
> 应与合并前完全一致，`NEEDED` 不再有 `libopenjiuwen_capi.so`。

```bash
# 宿主机闭环（WSL Ubuntu 22.04；需 clang-14 + libc++-dev/libc++abi-dev）
#   —— AnyValue 的递归 variant（vector<AnyValue>/map<string,AnyValue> 分支）只有 libc++
#      家族能编：libstdc++ 的 variant traits 要求完整类型，直接硬错误。
#      OHOS 侧本就是 libc++，因此宿主机验证即 OHOS 预演。
bash crates/openjiuwen-capi/cpp/build-host.sh     # 产物 build-host/ + 自测 26 项

# OHOS aarch64 交叉编译 + 符号面三查（OHOS prebuilts clang + NDK sysroot）
bash crates/openjiuwen-capi/cpp/wsl-shim-ohos.sh  # 产物 build-ohos/lib/

# 新旧库导出面对照（需旧库 deploy-pkg/vendor/lib64/libjiuwen_core.z.so）
bash crates/openjiuwen-capi/cpp/wsl-shim-diff.sh
```

三个脚本均**脚本自相对**（任意检出位置可跑），外部 Rust 构建树可用环境变量覆盖：
`JIUWEN_CORE_TREE`（本仓 WSL 构建树）、
`OHOS_LLVM` / `OHOS_NDK`、`SHIM_OLD_LIB` / `SHIM_NEW_LIB` / `SHIM_OUT`——默认值对应
limeijie 构建机，他机复跑设好变量即可。构建产物目录（`build-host/`、`build-ohos/`）
已加入根 `.gitignore`。
导出面控制：`-fvisibility=hidden` + 头内 `SET_VISIBLE` 宏 + 链接期 `-Wl,--exclude-libs,ALL`
（隐藏静态合入的 capi/Rust std 符号）；`BaseTrace::OnStart/OnEnd/DurationMs`
在定义处显式 `__attribute__((visibility("default")))`（tvservice 的 `BeginTrace` 内联模板跨 so 调用）。

## 十、37 项自测覆盖（宿主机，tvservice 用法模拟）

组件子类只 `override Run`（与 tvservice 23 个组件一致），工厂注册 → 建图
（`n_perceive → n_switch → ok → n_report → n_end`）→ 执行 → 断言：

AnyValue 类型/元信息 ×3 ｜ 消息角色 ×1 ｜ `RegisterComponent` ×3 ｜ `RegisterWorkflow` ×1 ｜
`ToolInfo::createToolInfo` Schema ×2 ｜ `InvokeWorkflow` SUCCESS ×2 ｜ 三组件 `Run` 各被调用 ×3 ｜
跨节点绑定 `${n_perceive.app}` / 请求输入绑定 `${user.inputs.systemFields.fallback}` /
前驱绑定 `${n_report.done}` ×3 ｜ 单条 MESSAGE_END 流事件 ×1 ｜ 末节点输出（执行序修复回归）×1 ｜
二次执行重建新图（组件实例全新，对齐旧 `WorkflowFactory`）×1 ｜ `AddTools`（workflow-as-tool）×1 ｜
PromptHook 注册/清理 ×2 ｜ Trace begin→end→SpanView 导出 / `ListTaskIds` / `ClearTask` ×3 ｜
`InteractionTool` 内建注册（唤醒后对话链路）×1 ｜ **宿主模型全链路**（`RegisterModel` 成功、
agent Invoke 任务成功、宿主 `BaseModel::Invoke` 真实到达、`content["messages"]` 收到用户
query、宿主回复经 react 引擎流式回传、流式拼接含宿主文本）×6 ｜ **`RegisterIntent`**（合法
数组成功、缺 intentName → INVALID_PARAM）×2 ｜ **`RegisterAgent` + `AddAgents`**（注册成功、
委派工具挂接成功、未注册名 → GET_AGENT_INFO_FAILED）×3

## 十一、历史状态与本轮待验证项

下列上板及 tvservice 接入结果来自早期版本；本轮结果以本文开头链接的修复记录为准。

- [x] 设备侧推包 dlopen / 直链冒烟
- [x] tvservice 真实编译接入（25 文件 / 29 引用点，全量重编）
- [x] 真机整链：tvservice 加载 shim 运行语音链路（4 文件换装，27 线程零崩溃）
- [x] 语音实测问题 ①（InteractionTool）修复并上板复测通过
- [x] 语音实测问题 ②（model_client_config）修复已上板（最终语音复测确认中）
- [x] `Agent::Invoke` 逐 chunk 流式（`llm_output` / `llm_usage` / `interaction`）
- [x] `Agent::SubmitUserInputResponse` 接通 capi InteractionBroker
- [x] `Tool::WaitForUserInput` 接通 InteractionBroker
- [x] `Component::WaitForUserInput` 接通（`openjiuwen_interaction_wait`，需带流回调的 workflow 上下文）
- [x] `Component::StreamOutput` 接通（`InvokeWorkflow` 流回调投递；无回调时丢弃 + WARN）
- [x] `SummarizeTask` LLM token 统计补齐（`llm_usage` chunk 账本）
- [x] skill 工具化闭环（`RegisterSkill` / `ListSkills` / `SetSkillEnabled` 转发 capi）
- [x] 隐性假成功桩（`RegisterAgent` / `AddSubWorkflow` / `StreamOutput`）打 WARN 日志
- [x] `Workflow::AddSubWorkflow` 真实现（可达性校验 + 兜底补注册）
- [x] `RegisterMCPServer` 转发内核 `add_mcp_server`
- [x] 宿主模型注入闭环（`RegisterModel` → 内核 `ModelClientFactory` SPI →
      `conf["model_provider"]` 透传；新增 `openjiuwen_resource_register_model_provider`）
- [x] `RegisterIntent` 真实现（`openjiuwen_resource_register_intents` → OHOS
      `ArktsWrapper().invoke("intentExecute")` 桥；arkts_bridge.cpp NAPI 移植）
- [x] `RegisterAgent` + `AddAgents` 真实现（`openjiuwen_resource_register_agent_delegate`
      委派工具，错误码对齐原版）；`DeleteMemory` 的旧“架构差异”判断已撤销，本轮改为实际清理
- [x] check.md 复核十项修复（2026-10-13）：工具回调生命周期（所有权通道桥）、组件交互
      三缺陷（专用线程等待 / interaction 事件包装 / PendingInteractions 回填路由）、
      工具参数 tuple 顺序（名称、描述、类型、必填）、MCP 旧配置 `toolServers` 适配层、
      宿主模型增量流（`openjiuwen_resource_register_model_provider_stream`）、子 Agent
      流事件转发 + 取消传递（`openjiuwen_tool_emit_stream_chunk` / 委派登记表）、
      OHOS 构建脚本补 arkts_bridge.cpp、workflowComposite 子图节点转换、
      skill MergeSkillTools 自动挂接、PromptHook 测试隔离
- [x] 本轮 10 个 C++ 源文件通过 OHOS 目标编译，包含 ArkTS 真实分支
- [ ] 本轮 OHOS 最终共享库链接、加载及 tvservice 真机联调
- [x] 本轮 CAPI 61 项、MCP 专项 5 项、Windows CTest 2 组共 67 项断言通过
- [x] `RegisterDB` / `DeleteMemory` 实际接线；`Component::RemoteExecute` 按原工程空实现保持一致
