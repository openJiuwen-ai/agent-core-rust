# 路线 B'：jiuwen_core C++ shim（产物部署名 `libjiuwen_core.z.so`）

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
| `src/`（9 个 .cpp + `shim_detail.h`） | shim 实现（`shim_detail.h` 为内部私有头，不属对外编译面） |
| `../include/` | jiuwen-lite 对外头文件快照（tvservice 消费面，`nlohmann/json.hpp` 保留原目录层级） |
| `tools/shim_selftest.cpp` | 26 项闭环自测（完全模拟 tvservice 用法） |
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
   ├─ shim（C++，9 个 TU）—— 对外旧 jiuwen::/common:: ABI
   │     │  openjiuwen_* C ABI（库内调用，符号不外泄）
   │     ▼
   └─ libopenjiuwen_capi.a（Rust C ABI 层，60 导出，静态合入）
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

## 四、验证证据

| 验证项 | 结果 |
|---|---|
| capi 单元测试（workflow.rs 执行序修复后回归） | **30 / 30 PASS** |
| 宿主机闭环自测（v3，含两轮语音修复回归） | **26 / 26 PASS**（`RESULT: PASS (failures=0)`） |
| OHOS aarch64 交叉编译（v3） | exit 0，ELF `ARM aarch64`，772,928 B，MD5 `a4d02847…` |
| 符号面①：`jiuwen::`/`common::` 业务符号未定义数 | **0**（全部自含） |
| 符号面②：openjiuwen 依赖 | capi 60 导出内闭环 |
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
  补 `model_name`）、显式 `model_provider = "openai"`（FormatType 四枚举
  DASHSCOPE/OPENAI/DEEPSEEK/GLM 均为 OpenAI 兼容端点）。
- **验证**：宿主 26/26 → aarch64 v3 推板换装 → tvservice 重启加载成功。

## 七、桩清单（stub：返回失败/空/成功占位，不阻断调用方）

| 接口 | 桩行为 |
|---|---|
| `Component::WaitForUserInput` | 返回 ERROR（"interaction channel is not wired"） |
| `Component::RemoteExecute` | 返回 code=-1 |
| `Component::StreamOutput` | 返回 true（透传） |
| `Component::RecordAdditionalInfo` | 返回 true |
| `ResourceManager::RegisterModel/RegisterDB/RegisterMCPServer/RegisterIntent/RegisterSkill/ListSkills/SetSkillEnabled` | 返回 SUCCESS 占位（tvservice 当前未用） |
| `Agent::AddAgents` / `SubmitUserInputResponse` / `DeleteMemory` | 存根 |

## 八、已知折衷（语义决策）

1. `Agent::Invoke` 不做逐 chunk 流：阻塞 invoke，回调只收**单条 MESSAGE_END**。
2. PromptHook 为全局表 + **Agent 创建时快照注册**：之后新增的 hook 只影响之后创建的 Agent。
3. `Workflow::AddSubWorkflow` 为登记语义（真实子图由 capi 节点 `type:"workflow"` 承载）。
4. `JsonToAnyValue` 对象折衷为 `JsonString` 保真（`AnyValue` 无通用对象分支；出方向 `AnyValueToJson` 完整）。
5. `SummarizeTask` 的 LLM token 统计省略（时序/状态数仍汇总）。
6. `GetWorkflowImpl` 返回 shim 内部 pimpl（capi 句柄包装），非内核原生对象。
7. 注册键 = 组件 type（无 version 维度；同名后注册覆盖前者）。
8. Trace 双轨：`BeginTrace` 登记的**在途** trace 不参与 Rust 侧导出，End 落地后合并。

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

## 十、26 项自测覆盖（宿主机，tvservice 用法模拟）

组件子类只 `override Run`（与 tvservice 23 个组件一致），工厂注册 → 建图
（`n_perceive → n_switch → ok → n_report → n_end`）→ 执行 → 断言：

AnyValue 类型/元信息 ×3 ｜ 消息角色 ×1 ｜ `RegisterComponent` ×3 ｜ `RegisterWorkflow` ×1 ｜
`ToolInfo::createToolInfo` Schema ×2 ｜ `InvokeWorkflow` SUCCESS ×2 ｜ 三组件 `Run` 各被调用 ×3 ｜
跨节点绑定 `${n_perceive.app}` / 请求输入绑定 `${user.inputs.systemFields.fallback}` /
前驱绑定 `${n_report.done}` ×3 ｜ 单条 MESSAGE_END 流事件 ×1 ｜ 末节点输出（执行序修复回归）×1 ｜
二次执行重建新图（组件实例全新，对齐旧 `WorkflowFactory`）×1 ｜ `AddTools`（workflow-as-tool）×1 ｜
PromptHook 注册/清理 ×2 ｜ Trace begin→end→SpanView 导出 / `ListTaskIds` / `ClearTask` ×3 ｜
`InteractionTool` 内建注册（唤醒后对话链路）×1

## 十一、状态与下一步

- [x] 设备侧推包 dlopen / 直链冒烟
- [x] tvservice 真实编译接入（25 文件 / 29 引用点，全量重编）
- [x] 真机整链：tvservice 加载 shim 运行语音链路（4 文件换装，27 线程零崩溃）
- [x] 语音实测问题 ①（InteractionTool）修复并上板复测通过
- [x] 语音实测问题 ②（model_client_config）修复并上板（最终语音复测确认中）
- [ ] `Agent::Invoke` 逐 chunk 流式、`WaitForUserInput` 等桩的真实现（按业务需要排期）
