# 方案一：SoftBus 发现与 HTTP A2A 总体架构

## 1. 方案范围与结论

本文的最终目标是在**两台华为 HarmonyOS 手机**上完成 Agent 互联 Demo：两台设备分别运行本地 Agent，通过 SoftBus 发现对端，通过 HTTP A2A 完成 Agent Card 获取、普通消息和流式消息调用。

SA 代码不在当前 `jiuwen-va` HAP 构建中编译，而是参考 `jiuwen-hiagent/tvservice` 的 OHOS Native SA 工程组织方式，在**急速空间**中进行独立编译和验证。急速空间使用 **10/8 trunk 版本**，用于验证 SA 的 OHOS 构建、部署、启动、SoftBus 权限及双机真机链路。

本文只讨论方案一：

```text
SoftBus 负责设备/服务发现
A2A 继续使用 HTTP + JSON-RPC + SSE
```

SoftBus 不承载 A2A 请求数据，也不替代 HTTP Client/Server。发现结果需要提供或映射为设备 B 可访问的 IP、端口和服务路径。

目标验证范围：

- 在急速空间的 10/8 trunk 环境中完成 `jiuwen-va/sa` 的独立 OHOS 编译；
- 在两台华为手机上部署并启动 SA；
- 验证 SoftBus 双向服务发现、HTTP endpoint 可达和 A2A Agent Card 获取；
- 验证普通消息、流式消息、设备下线清理和重新发现。


总体结论：

- `jiuwen-va` HAP 继续作为语音助手应用入口；SA 进程及其初始化、SoftBus 和 A2A 管理代码也归 `jiuwen-va` 仓实现，但不放入 HAP UI 业务层。
- `openjiuwen-core` 已有 HTTP A2A Client/Server 及远端 Agent 注册、调用基础能力，主要需要补充面向 SA 的接入编排和 Card 到 Core 能力的绑定闭环。
- `openjiuwen-capi` 当前没有 A2A 接口，需要补充 SA 使用的 C ABI。
- 具体工作按 `jiuwen-va/sa`（独立 C++ SA 工程）、`openjiuwen-capi`（ABI 胶水）和 `openjiuwen-core`（A2A/Core 能力）三个代码仓/目录分配。`jiuwen-va/sa` 不参与 `jiuwen-va` 当前构建，需要时整体复制到 OHOS 工程单独编译。
- A2A Server 由 SA 创建并启动，通过 Executor 将入站请求交给 Agent Core。
- A2A Client 由 SA 在发现远端设备后创建，再 attach 到 Agent Core；之后由 Core 驱动 Agent Card 获取和远端调用。

代码仓库链接：

```text
jiuwen-va: https://gitcode.com/jiuwen-device/jiuwen-va
jiuwen-capi/jiuwen-core: https://gitcode.com/jiuwen_device/jiuwen-core
```

## 2. 总体架构

```mermaid
flowchart TB
    subgraph HAPApp["jiuwen-va HAP（现有构建）"]
        direction TB
        HAP["语音助手 UI / 音频 / 应用流程"]
    end

    subgraph Device["jiuwen-va/sa（独立 OHOS SA 工程）"]
        direction TB
    SA["jiuwen-va/sa<br/>Native SA / 生命周期 / SoftBus"]
        CAPI["openjiuwen-capi<br/>C ABI / opaque handle / 回调"]
        Core["openjiuwen-core / Agent Core<br/>推理 / 本地执行 / 远端能力管理"]
        Client["A2A Client<br/>Agent Card / message / stream / task"]
        Server["A2A Server<br/>HTTP JSON-RPC / SSE / Agent Card"]

        SA -->|创建、启动、停止、销毁| CAPI
        CAPI -->|Runtime / Agent handle| Core
        CAPI -->|Client handle| Client
        CAPI -->|Server handle| Server
        Core <-->|attach / 远端调用与事件| Client
        Server <-->|AgentExecutor / 执行事件| Core
    end

    subgraph RemoteDevice["对端 Native SA 进程"]
        direction TB
        RemoteServer["对端 A2A Server"]
        RemoteClient["对端 A2A Client"]
        RemoteBus["对端 DSoftBus"]
    end

    HAP -->|应用请求 / 结果事件（可选 IPC）| SA
    SA <-->|服务发布、发现、上下线| DSoftBus
    DSoftBus <-->|设备与服务发现| RemoteBus
    Client <-->|HTTP JSON-RPC / SSE| RemoteServer
    RemoteClient <-->|HTTP JSON-RPC / SSE| Server
```

### 2.1 模块职责

| 模块 | 重要功能 |
|---|---|
| `jiuwen-va` HAP | 语音助手 UI、音频和应用流程 |
| `jiuwen-va` SA 宿主 | 创建/管理 Core、A2A Server、A2A Client 和 SoftBus 发现 |
| `openjiuwen-capi` | C ABI、opaque handle 和回调边界 |
| Agent Core | Agent 推理、本地执行和远端能力管理 |
| A2A Server | Agent Card、HTTP JSON-RPC 和 SSE 服务 |
| A2A Client | Agent Card 获取、消息/流式调用和 Task 操作 |
| DSoftBus | 设备/服务发现和节点状态通知 |

## 3. 端到端流程

```mermaid
sequenceDiagram
    participant A as 手机A SA
    participant DB1 as 手机A SoftBus
    participant DB2 as 手机B SoftBus
    participant B as 手机B SA
    participant ACore as 手机A Agent Core
    participant C as 手机A A2A Client
    participant S as 手机B A2A Server
    participant BCore as 手机B Agent Core

    A->>ACore: 初始化 Agent Core
    B->>BCore: 初始化 Agent Core
    B->>S: 创建并启动 Server(bind_address, port, Agent Card)
    S->>BCore: 注册本地 AgentExecutor
    S-->>B: HTTP Server 就绪，暴露 Agent Card URL
    B->>DB2: PublishLNN(A2A capability + endpoint摘要)
    A->>DB1: RefreshLNN(A2A capability)
    DB2-->>DB1: 发现广播
    DB1-->>A: OnDeviceFound(networkId, IP, port)
    A->>C: 创建远端 Client(endpoint/card_url)
    A->>ACore: attach 远端 Client handle
    ACore->>C: 主动发现 Agent Card
    C->>S: GET /.well-known/agent-card.json
    S-->>C: Agent Card
    C-->>ACore: 返回 Agent Card，并注册远端能力
    ACore->>C: 通过已注册 Client handle 调用远端能力
    C->>S: message/send 或 message/stream
    S->>BCore: AgentExecutor.execute
    BCore-->>S: Task/Status/Artifact 事件
    S-->>C: JSON-RPC 或 SSE
    C-->>ACore: 结果/事件
    DB1-->>A: onNodeOffline(networkId)
    A->>ACore: detach 远端 Client handle
    A->>C: 关闭并销毁远端 Client
```

### 3.1 地址说明

`endpoint` 是设备 B 的 HTTP A2A JSON-RPC 地址，例如：

```text
http://<设备B可达IP>:<端口>/a2a/jsonrpc/
```

`card_url` 是 Agent Card 地址，例如：

```text
http://<设备B可达IP>:<端口>/.well-known/agent-card.json
```

`networkId` 只是 SoftBus 的逻辑设备标识，不能直接作为 HTTP URL。设备 A 必须能够通过实际 IP 和端口访问设备 B 的 HTTP Server。

## 4. 按代码仓分配的待实现工作

本方案涉及三个代码仓。已有功能只列出复用关系，不重复分配实现工作。

### 4.1 `jiuwen-va`：SA 工程与平台侧管理

`jiuwen-va` 继续保留现有 HAP、Tauri/Rust host 和 Agent 业务；新增一个**独立的 SA 源码目录**。该目录使用符合 HarmonyOS/OHOS 规范的 C++ 编写，负责系统级生命周期、SoftBus 和 A2A 管理，但不参与当前 `jiuwen-va` 的 Cargo/Tauri 编译。

需要编译 SA 时，将该目录整体拷贝到具备 OHOS SDK、系统服务和 SoftBus 构建环境的工程中，按 OHOS SA 工程方式单独编译、打包和部署。

#### 需要实现

1. **SA 进程和生命周期**
   - 按 OHOS SA 规范提供服务注册、启动、停止和异常恢复入口；
   - 管理 SA 内部资源的初始化和释放顺序；
   - 通过 C API 初始化和停止 `openjiuwen-core` Runtime、A2A Server、A2A Client 管理能力；
   - 不在现有 HAP host 中重复创建同一套 SA Runtime 或 A2A 资源。

2. **本地 A2A Server 管理**
   - 根据本机 Agent Card、监听地址和端口创建 Server；
   - 将本地 Agent/Executor 绑定到 Server；
   - 启动、停止和销毁 Server；
   - 将 Server 的状态和错误接入 SA 日志或状态管理。

3. **SoftBus 服务发现**
   - 启动本机 A2A 服务发布：`PublishLNN`；
   - 启动远端 A2A 服务订阅：`RefreshLNN`；
   - 注册 `OnDeviceFound` 和节点状态回调；
   - 在发现结果中解析设备标识、可达 IP、端口和服务路径；
   - 生成 `endpoint` 和 `card_url`；
   - 对发现结果去重，并处理地址变化、设备上线和离线。

4. **远端 A2A Client 管理**
   - `OnDeviceFound` 后创建远端 Client；
   - 将 Client handle attach 到 Core；
   - 请求 Core 主动获取 Agent Card；
   - 设备信息变化时 update；
   - `onNodeOffline` 后先 detach，再关闭并销毁 Client。

5. **平台配置与安全**
   - 管理 SA 的 bind address、HTTP port、服务摘要和权限；
   - 确认 HML/P2P 或 WLAN 地址可被 HTTP 访问；
   - 处理 SoftBus 权限、设备信任、回调线程和 SA IPC 约束。

#### 建议实现目录

```text
jiuwen-va/
├─ src-tauri/                         # 现有 HAP/Tauri 宿主
├─ crates/jiuwenva-host/              # 现有 Agent/语音业务
└─ sa/                                 # 新增，独立 OHOS SA 源码目录
   ├─ README.md                        # 独立编译、拷贝和部署说明
   ├─ BUILD.gn                         # OHOS 构建入口（不纳入 jiuwen-va 构建）
   ├─ bundle.json                       # SA/系统服务打包配置（按实际模板调整）
   ├─ include/
   │  └─ jiuwen_a2a_sa_service.h       # SA 服务接口
   └─ src/
      ├─ jiuwen_a2a_sa.cpp             # SA 生命周期与服务入口
      ├─ softbus_discovery.cpp         # Publish/Refresh/节点状态回调
      ├─ a2a_manager.cpp               # Server/Client 句柄管理
      └─ sa_ipc_stub.cpp               # 对外 IPC 或系统服务接口
```

`sa/` 目录不加入 `jiuwen-va` 的 Cargo workspace、Tauri 构建或 HAP 产物。需要构建时，整体复制到 OHOS 工程，再补充实际 SDK、系统服务依赖和签名配置。上面文件名是建议划分，最终以 OHOS SA 工程模板为准。

### 4.2 `openjiuwen-capi`：SA 与 Rust Core 的 ABI 胶水

当前 C API 已有 Runtime、ReActAgent、Stream 和 Callback Tool，不需要重复实现。

#### 需要实现

1. **A2A Server C ABI**
   - Server handle 的 `new/start/stop/free`；
   - 绑定本地 Agent 或 Executor；
   - graceful shutdown；
   - Server 状态和错误回调。

   **已实现（最小版）**：`crates/openjiuwen-capi/src/a2a_server.rs` + `include/openjiuwen/openjiuwen.h`，公开：

   - `openjiuwen_a2a_server_new(bind_address, card_json, out handle, out error)`：只校验并保存配置（地址解析 + `build_card_from_json` 预校验），不监听；
   - `openjiuwen_a2a_server_start(handle, agent_id, out error)`：内部构建 `RustA2aExecutor::new(agent_id)`，在进程共享 tokio runtime 上 spawn `serve_with_shutdown`（oneshot 做 graceful shutdown 信号）；重复 start 返回 `INVALID_ARGUMENT`；
   - `openjiuwen_a2a_server_stop(handle, out error)`：发 shutdown 信号并 block 等待 serve 任务退出（幂等；serve/bind 失败在此上报）；在 tokio runtime worker 线程上调用时跳过等待（只发信号），避免 `block_on` panic 跨 FFI；
   - `openjiuwen_a2a_server_free(handle)`：未 stop 时隐式 stop。

   设计简化：`set_executor` 不单独存在——executor 在 start 时由 `agent_id` 构建，按请求在 core 注册表解析本地 Agent，所以 Agent 可以先 start 后注册；状态/错误回调简化为同步返回值与 `openjiuwen_error` 输出（bind 失败等异步错误在 stop 时才可见，与 JNI `nativeServe` 行为一致）。

2. **A2A Client C ABI**
   - Client handle 的 `new/update/close/free`；
   - 配置远端 `endpoint/card_url`；
   - `attach/detach` 到 Agent Core；
   - attach 后主动 `discover_card`；
   - Card、READY、ERROR、OFFLINE 等状态回调。

   **已实现（最小版，V5 调整）**：`crates/openjiuwen-capi/src/a2a_client.rs`。client 生命周期（Card 拉取、client 构建、`device_id` 去重/update、注册）仍在 core 的 attach 入口内部，但按 SA 侧设计，`new`/`free` 已独立为 handle 接口（V5 的有意不兼容变更）：

   - `openjiuwen_a2a_client_new(config_json, out handle, out error)`：新建 opaque client handle——**配置载体**，承载 `RemoteA2aAttachConfig` 全量字段（endpoint/card_path/device_id/agent_id/auth/TLS）；只解析 + 校验 + 保存，**不触网、不注册**；endpoint 空白返回 `INVALID_ARGUMENT`；
   - `openjiuwen_a2a_client_attach(handle, out owned_json /* {"agent_id": ...} */, out error)`：**签名已从 `(config_json, ...)` 改为吃 handle**；用 handle 里存的配置执行 core `attach_remote_a2a_agent` 流程（拉名片→注册，成功即 READY，语义不变）；同一 handle 可重复 attach，即 `device_id` 去重/update 路径；
   - `openjiuwen_a2a_client_free(handle)`：新增，销毁 handle。**free 不隐式 detach**——handle 只是配置载体，core 里的 attach 状态由 `device_id`/`agent_id` 管理，已 attach 的远端 Agent 不受 free 影响，需 `detach` 清理；
   - `openjiuwen_a2a_client_detach(agent_id, out error)`：不变（close 语义并入 detach）；未注册返回 `NOT_FOUND`；
   - `openjiuwen_a2a_client_discover_card(endpoint, out owned_json /* card JSON */, out error)`：不变（独立探测入口，与 handle 无关）。

   READY/ERROR 不做回调，由 attach 的同步返回表达（Card 成功 + 注册完成即 READY）；OFFLINE 由 SA 在 `onNodeOffline` 时主动调用 detach 驱动。attach/detach/discover_card 会 block 调用线程直到 core 调用返回，且不能在 tokio runtime worker 线程（如 tool invoke 回调）内调用。

3. **ABI 边界约定**
   - 使用 opaque handle，不暴露 Rust A2A 类型；
   - 明确异步回调线程、字符串/JSON 所有权、错误释放和销毁顺序；
   - 为普通调用、流事件、取消和 Server Executor 定义稳定的数据结构。

   **已实现（最小版）**：A2A 新增面遵守现有约定——server 为 opaque handle（`openjiuwen_a2a_server_free` 释放且仅一次）；字符串/JSON 入参为 view（仅调用期间有效），出参为 `openjiuwen_owned_json`（调用方用 `openjiuwen_owned_json_free` 释放）；错误经 `openjiuwen_error` 输出、`openjiuwen_error_free` 释放；状态码复用现有枚举（OK/INVALID_ARGUMENT/INVALID_JSON/NOT_FOUND/INTERNAL_ERROR），未新增。本最小版没有跨线程回调（无状态回调函数指针），因此不需要新的回调线程约定；`abi.rs` 未新增结构体。

#### 实现目录

```text
jiuwen-core/crates/openjiuwen-capi/
├─ include/openjiuwen/openjiuwen.h   # 新增 A2A 类型和函数声明
├─ src/lib.rs                        # 新增 C ABI 导出函数
├─ src/a2a_client.rs                 # 建议新增：Client handle 包装
├─ src/a2a_server.rs                 # 建议新增：Server handle 包装
└─ src/abi.rs                        # 扩展状态、回调和数据结构
```

A2A Server 所需依赖（axum、a2a-server-lf 等）是 `openjiuwen-core` 的硬依赖且无 feature 门控，`openjiuwen-capi` 现有依赖已够用，`Cargo.toml` 未改动；OHOS 交叉编译路径另行验证。

### 4.3 `openjiuwen-core`：A2A 与 Agent Core 能力接入

`openjiuwen-core` 内部已经存在远端 Agent 注册和使用的基础代码，本方案不重新实现 HTTP A2A Client/Server。

#### 已有、直接复用

- `A2aClient` 与 `LfA2aClient`：普通、流式、Task 查询和取消；
- `AgentCardResolver` 和 well-known Card 获取；
- A2A Server、JSON-RPC dispatcher、SSE 和 Executor；
- `remote_agent_registry`、`A2aCapableRemoteAgent`、Provider 和远端调用路径；
- `Ability`/Tool 注册和 `Ability::Agent` 的远端分发基础。

#### 需要实现或补齐

1. **统一远端 Agent 接入入口**
   - 提供一个由 C API 调用的 Core 内部入口，接收 SA 创建的 Client handle/远端配置；
   - 将 Client 与远端设备/Agent ID 绑定；
   - 避免让 `jiuwen-va` 直接操作 Rust 内部注册表。

   **已实现（最小版）**：新增 `crates/openjiuwen-core/src/remote_agent_access/remoteclient/attach.rs`，公开：

   - `pub async fn attach_remote_a2a_agent(config: RemoteA2aAttachConfig) -> Result<String, BaseError>`：返回 agent_id；
   - `pub async fn detach_remote_a2a_agent(agent_id: &str) -> Result<(), BaseError>`；
   - `pub fn attached_remote_agent_ids() -> Vec<String>` / `pub fn attached_agent_id_by_device(device_id: &str) -> Option<String>` 查询辅助。

   `RemoteA2aAttachConfig` 字段：`endpoint`、`card_path`、`device_id`、`agent_id`（None 时按 Card `name` → `device_id` 生成）、`auth_headers`、`verify_ssl`、`ssl_cert`、`fetch_timeout_secs`，全部来自配置，不依赖 SoftBus 类型。attach 内部流程：fetch card → 构造 `RemoteAgentDescriptor`（`protocol = A2a`、空 `type_` 由 `RemoteClientFactory` 按协议名解析）→ 构建 client → 组装 `StreamingRemoteAgent` 门面 → `register_remote_agent`。去重/update 语义：维护进程级 `device_id → agent_id` 映射，同一 device 重复 attach 时先构建新 client，成功后注销并 stop 旧注册，再以新 Card 为准登记（Card 标识变化时 agent_id 随之更新）；构建失败则保留旧注册。capi 后续只需对该入口做薄封装。

2. **attach 后主动 Card 发现**
   - attach 完成后主动调用 Card Resolver；
   - 解析并缓存远端 Agent Card；
   - 只有 Card 成功且状态为 READY 后，才把远端能力提供给 Core 规划和调用。

   **已实现（最小版）**：`attach_remote_a2a_agent` 内部先调用 `fetch_well_known_agent_card_with_tls`（`a2a/client/discovery/card/well_known_agent_card_resolver.rs`）主动拉取远端 Agent Card，再完成注册；错误区分两类——网络/拉取失败返回 `SysOperationError`、Card 解析/校验失败返回 `SysOperationCardParamError`，错误信息均带 `endpoint`。拉取到的 Card 以 `kwargs["remote_agent_card"]` 缓存在 `RemoteAgentDescriptor` 上，供后续 Card → Ability/Tool 适配使用。READY 门控当前简化为：Card 拉取成功 + 注册完成即视为 READY，不做额外探活。

3. **Card 到 Core 能力的适配**
   - 将远端 Agent Card 的 Agent 标识、描述、输入输出和 skills 转换为 Core 可登记的 `Ability`/Tool 元数据；
   - 将元数据与实际 A2A Client/remote facade 绑定，避免只有 schema 没有可执行实例；
   - 使 Core 的工具/Agent 分发能够找到对应 Client 并调用。

   **已实现（最小版）**：
   - 转换器 `remote_agent_access/remoteclient/card_adapter.rs`：`remote_card_to_agent_card(card_json, fallback_id)` 把 attach 时缓存的 A2A Card（`kwargs["remote_agent_card"]`）转为 core `AgentCard`。分发键对齐方式：**`id` = attach 解析出的远端 agent_id**（`duplex_mcp_tool_adapter` 的 `Ability::Agent` 分支以 `card.id()` 查 `get_remote_agent`），**`name` = LLM 可见工具名**（Card name，缺省回退 agent_id，并按 `is_remote_agent_tool` 的约定补 `-agent` 后缀）；description 合并 skills 摘要；input_params 固定为 `{query: string, required}`（与远端参数默认值 rail 对齐）。
   - 暴露/摘除入口 `duplexagent/ability/remote_ability_exposure.rs`：`pub async fn expose_remote_ability(local_agent_id, remote_agent_id)` / `remove_remote_ability(...)`（重复暴露幂等：先 remove 再 add；远端未 attach、无缓存 Card、本地 agent 未注册均为明确错误）。**注意**：因 `remote_agent_access` 单向依赖规则（被 duplexagent 消费、不回头），该入口放在 duplexagent 侧而不是 remote_agent_access 门面。
   - 本地 ability manager 可变路径：duplex 注册表 `get_duplex_react_agent` → `DuplexReActAgent::add_agent_shared/remove_agent_shared`（`&self` 共享 inbox 缝，`Arc::get_mut` 不可达的既有模式）；`DuplexAbilityManager` 新增 `shared_agent_cards` inbox，`list_tool_info` 投影（LLM 可见）+ `get_ability` 桥接（分发可达，`dispatch_with_kwargs` 无需改动）。只支持 duplex 注册表：普通 `ReActAgent`/`ControllerAgent` 的 base manager 既不投影也不分发 agent 卡，暴露过去是静默无效操作，故显式报错。

4. **生命周期与动态更新**
   - 支持远端 Agent 的 add、update、remove；
   - 更新 endpoint/Card 时刷新绑定；
   - remove 时先从能力列表和远端注册表移除，再释放 Client 关联；
   - 支持设备重复发现去重（其中 update 去重已由 attach 入口的 `device_id → agent_id` 映射覆盖一部分：同一 device 重复 attach 自动注销旧注册并重建）。

   **已实现（最小版）补充**：remove 的级联摘除已实现——`detach_remote_a2a_agent` 在注销前先经 `RemoteAbilityLifecycle` hook（依赖倒置，attach 不回指 duplexagent）把该远端从所有暴露过的本地 ability manager 摘除；update 的元数据刷新已实现——attach 的 update 分支换卡后，对已暴露的本地 agent 移除旧工具卡并登记新卡（曝光记录带工具名，Card 改名也能正确摘除旧名）。

5. **与现有 Agent Core 的调用闭环**
   - 复用现有远端调用、流事件、Task 和取消逻辑（已有，未动）；
   - 将 READY 的远端能力纳入 Core 的工具/Agent 列表（已实现：`expose_remote_ability` 后进入本地 `list_tool_info`）；
   - 处理远端离线、Card 获取失败和调用失败状态（Card 获取失败 = attach 同步报错；远端离线 = SA 调 detach、级联摘除；调用失败 = 现有 `remote_a2a_tool_executor` 错误路径，均已覆盖）。

#### 实现目录

```text
jiuwen-core/crates/openjiuwen-core/src/
├─ extension/a2a/client/             # Resolver/Client 主体已存在，补主动发现入口
├─ extension/a2a/                    # 补统一 attach/remote registration API
├─ runner/drunner/remoteclient/      # 复用并完善远端 Agent 生命周期
├─ single_agent/ability.rs           # 接入远端能力元数据
└─ duplexagent/ability/               # 接入远端 A2A 实例和调用分发
```

### 4.4 三仓调用边界

```text
jiuwen-va / jiuwenva-sa
  → openjiuwen-capi：创建/管理 Server、创建/更新/销毁 Client、attach/detach
  → openjiuwen-core：主动发现 Card、注册远端能力、执行远端调用
  → 远端 HTTP A2A Server
```

其中：

- `jiuwen-va` 不直接修改 Core 内部注册表；
- `openjiuwen-capi` 不重复实现 A2A 语义，只做句柄和回调转换；
- `openjiuwen-core` 不依赖 SoftBus，只接收 SA 解析后的 endpoint、Card URL 和设备状态；
- `jiuwen-va` 负责平台发现与生命周期，Core 负责协议和 Agent 语义。

## 5. 待实现接口清单

| 模块 | 接口 | 状态 | 用途 |
|---|---|---|---|
| SoftBus | `PublishLNN` / `RefreshLNN` | 现有 | 发布/订阅 A2A 服务 |
| SoftBus | `OnDeviceFound` / `onNodeOffline` | 现有 | 设备发现/下线 |
| SoftBus | `RegNodeDeviceStateCb` | 现有 | 注册节点状态回调 |
| `jiuwen-va` SA 宿主 | `build_endpoint` | 待新增 | 从发现结果生成 HTTP 地址 |
| C API | `openjiuwen_a2a_server_new/start/stop/free` | 已实现（最小版） | 管理本地 A2A Server（new 存配置，start spawn serve，stop/free 优雅停止） |
| C API | `openjiuwen_a2a_server_set_executor` | 已实现（并入 start） | Executor 由 `openjiuwen_a2a_server_start(handle, agent_id, ...)` 按 agent_id 构建，无独立入口 |
| C API | `openjiuwen_a2a_client_new` / `openjiuwen_a2a_client_free` | 已实现（最小版） | 配置载体 handle：new 只解析校验保存不触网；free 仅释放 handle，不隐式 detach |
| C API | `openjiuwen_a2a_client_update` | 已实现（并入 attach） | 同一 `device_id`（或同一 handle）重复 attach 即 update，失败保留旧注册 |
| C API | `openjiuwen_a2a_client_close` | 已实现（并入 detach） | 连接/会话随 detach 一并释放 |
| C API | `openjiuwen_a2a_client_attach/detach` | 已实现（最小版） | attach 吃 handle、将 Client 注册到 Core（返回 `{"agent_id": ...}`）；detach 未注册返回 NOT_FOUND |
| C API | `openjiuwen_a2a_client_discover_card` | 已实现（最小版） | 只拉取 Agent Card 不注册 |
| Core | `remote_agent_registry` / `A2aCapableRemoteAgent` | 现有 | 注册和调用远端 Agent 的基础能力 |
| Core | `attach_remote_a2a_agent` / `detach_remote_a2a_agent` | 已实现（最小版） | 供 capi attach/detach 调用：主动拉取 Card、构建并注册/注销远端 Agent |
| Core | `expose_remote_ability` / `remove_remote_ability` | 已实现（最小版） | 将远端能力元数据登记到/摘除出本地 Agent 的 LLM 工具列表（duplex 注册表） |
| Core | Card → `Ability`/Tool adapter、attach/update/remove 生命周期 | 已实现（最小版） | `card_adapter::remote_card_to_agent_card` + detach 级联摘除 + update 刷新 |
| A2A Server | `serve_with_shutdown` 包装 | 可复用/待 C ABI | 启停 HTTP Server |

以上“待新增”接口名称是设计建议，不代表当前仓库已经存在。

## 6. 验收范围与前置条件

### 6.1 功能验收

1. SA 启动后，本地 A2A Server 能监听并返回 Agent Card。
2. SoftBus 发现结果能够生成有效的 HTTP `endpoint/card_url`。
3. Client attach 后，Core 主动获取 Agent Card，并能看到远端能力。
4. 普通 `message/send` 调用成功。
5. 流式 `message/stream` 调用成功。
6. 设备下线后先 detach，Core 不再选择该远端能力，再关闭并销毁 Client。
7. 设备重新发现后能够重新创建或更新 Client。

### 6.2 环境验证

- HML/P2P 或 WLAN 链路下，设备 A 能访问设备 B 的 HTTP IP 和端口；
- HAP、SA 和 SoftBus 所需权限可用；
- Native SA 和 `openjiuwen-core` 能够完成 OHOS 交叉编译；
- Agent Card 中的 endpoint 与设备 B 实际监听地址一致。

## 7. `jiuwen-hiagent/tvservice` 参考项目

### 7.1 项目定位与代码架构

`C:\LocalCode\jiuwen-hiagent\tvservice` 不是 C 语言 Demo，而是一个基于 OHOS Native SystemAbility 框架的 C++ 系统组件。它采用 C++17、GN 和标准 SA 机制，适合作为 `jiuwen-va/sa` 的工程组织和系统集成参考。

主要目录如下：

```text
tvservice/
├─ bundle.json                 # 组件、依赖和构建分组
├─ tvservice_aafwk.gni         # GN 路径和公共变量
├─ sa_profile/                 # SA ID、库路径和启动配置
├─ services/
│  ├─ client/                  # IPC Client、Proxy、Client Manager
│  ├─ server/                  # SA 主体、Stub、服务端实现
│  └─ server/aiagent/          # Agent 管理、配置、工具和业务模块
├─ interfaces/                # IPC 类型、错误码、对外头文件和 NAPI 声明
├─ frameworks/js/napi/         # ArkTS/NAPI 薄封装
└─ test/                       # 单元测试、IPC 测试和数据灌入工具
```

其基本分层是：

```text
NAPI / 应用
  → Client Manager / Proxy
  → SA Stub
  → SystemAbility 服务实现
  → AgentManager / 业务模块
```

### 7.2 SA 启动与编译结构

#### SA 启动方式

该项目没有自定义 `main()`，使用 OHOS 通用 SA 启动流程：

```text
sa_main
  → SA profile
  → 加载 shared library
  → REGISTER_SYSTEM_ABILITY_BY_ID
  → OnStart()
  → Init() / Publish()
```

SA profile、init 配置和注册代码共同完成服务启动。`OnStart()` 负责创建事件线程、发布 SA、初始化业务管理器，并监听依赖服务的上下线。

#### GN 构建结构

主要产物和构建关系是：

```text
sa_profile
  → SA 配置

services/client
  → tvservice_client 共享库

services/server + aiagent
  → tvservice_services 共享库

frameworks/js/napi/aiagent
  → NAPI 共享库

bundle.json
  → 组件、服务、inner_kits、NAPI 和测试分组
```

服务端构建通过 `ohos_shared_library` 组织源文件，并通过 `external_deps` 引入 IPC、SA framework、Samgr 和业务依赖。Agent Core 和 C API 以预编译共享库形式接入服务端，NAPI 只依赖 Client 库，通过 IPC 访问 SA，不直接依赖服务端实现。

### 7.3 主要功能

- SA 生命周期管理和服务发布；
- IPC Client/Proxy/Stub 通信；
- 服务端 Agent 生命周期管理；
- Agent 初始化、调用、取消、用户输入和状态查询；
- 通过监听者分发 partial、complete、error 等事件；
- NAPI 向 ArkTS 暴露异步 callback/Promise 接口；
- 配置文件、模型/技能文件和其他资源的 GN 部署；
- 使用测试程序绕过 UI，直接通过 IPC 向 SA 注入测试数据。

其中，`services/server/aiagent/AgentManager` 采用按会话维护 Agent 实例的方式，并负责 Agent 配置、工具注册、调用和结果通知。这种“SA 管生命周期、AgentManager 管实例、Proxy/Stub 管 IPC”的分工与当前方案较为接近。

### 7.4 对 `jiuwen-va/sa` 的参考点

1. **SA 工程骨架**：可参考 `sa_profile`、`BUILD.gn`、init `.cfg`、`REGISTER_SYSTEM_ABILITY_BY_ID`、`OnStart()`、`Publish()` 和依赖 SA 监听方式。
2. **Client/Server 分离**：将 SA 服务端、IPC Client/Proxy/Stub 和对外 NAPI 分开，符合 `jiuwen-va/sa` 独立编译、独立部署的目标。
3. **IPC 契约设计**：统一定义命令、事件 ID、参数和 payload 布局；避免使用未定义的字符串拼接传输结构。
4. **AgentManager 模式**：在 SA 内集中管理 Agent、A2A Server/Client 句柄和设备映射，避免生命周期散落在 IPC 回调中。
5. **传输与业务解耦**：其 `RequestClient` 抽象和无网络 I/O 的数据归一化函数值得借鉴。当前方案可采用类似结构，将 HTTP A2A Client 作为具体传输实现，将 Card/Message/Task 处理留在 Core。
6. **资源部署方式**：配置、Agent Card、技能描述和证书等资源可参考其 `ohos_prebuilt_etc` 与 GN 分组方式；需要特别确认 system/vendor 分区和进程 mount namespace。
7. **端到端测试入口**：可参考其独立测试 target 和 IPC 语料灌入器，在不依赖 HAP UI 的情况下验证 SA、Agent Core、Agent Card 和远端调用。
8. **构建开关和日志**：可参考 GN 参数集中控制 trace、调试日志和可选模块，避免跨仓构建参数分散。

### 7.5 不可直接复用的部分

- `tvservice` 是 C++ Agent shim + TV 业务，不能直接替代 Rust `openjiuwen-core` 或 `openjiuwen-capi`；
- `tvservice` 使用 CoAP/UDP 和 TV 设备命令，不包含 SoftBus、A2A Agent Card、JSON-RPC 或 SSE；
- `AgentManager` 的具体业务工具、TV GUI、OCR、物模型和 CoAP 命令均与本方案无关；
- `tvservice` 的同步初始化和 C++ 回调模型不能直接套用于 Rust/Tokio，需要通过 C API 处理异步生命周期和事件；
- 其 GN 文件依赖 OHOS 全源码树，不能直接证明 `jiuwen-va/sa` 目录复制后即可独立编译，仍需在目标 OHOS 工程补齐依赖、权限、签名和安装配置。

因此，`tvservice` 最适合参考的是**SA 工程骨架、IPC 分层、GN 编译组织、资源部署和测试方式**，而不是直接复用其中的 Agent 或设备控制业务代码。

## 附录：代码依据

以下路径用于回查正文结论，详细代码说明不展开在正文中。

### A. `jiuwen-va` 与参考 SA

- `jiuwen-va/docs/JiuwenVA-总体技术方案.md`：HAP/ArkWeb、共享 Rust host 和 `openjiuwen-core` 的总体架构。
- `jiuwen-hiagent/tvservice/bundle.json`、`sa_profile/`、`services/BUILD.gn`：OHOS SA 组件和 GN 构建组织参考。
- `jiuwen-hiagent/tvservice/services/server/src/tvmw_system_ability.cpp`：`REGISTER_SYSTEM_ABILITY_BY_ID`、`OnStart`、`Publish` 和依赖 SA 生命周期参考。
- `jiuwen-hiagent/tvservice/services/server/src/tvmw_ability_stub.cpp`、`services/client/`：IPC Stub、Proxy 和 Client Manager 参考。
- `jiuwen-hiagent/tvservice/services/server/aiagent/AgentManager.cpp`：SA 内 Agent 实例和会话生命周期管理参考。
- `jiuwen-hiagent/tvservice/services/server/aiagent/iot/`：传输抽象、参数校验和无 IO 纯函数测试参考。
- `jiuwen-hiagent/tvservice/test/BUILD.gn`：独立测试 target 和 IPC 语料灌入器参考。

### B. `openjiuwen-capi`

- `crates/openjiuwen-capi/include/openjiuwen/openjiuwen.h:65-71,142-236`：Runtime、Agent、Tool、Stream 的现有 C ABI（opaque typedef 与函数声明）。
- `crates/openjiuwen-capi/src/lib.rs:63-316`：现有 C ABI 实现（错误处理惯例：`boundary` + status code + `openjiuwen_error` 输出参数）。
- `crates/openjiuwen-capi/include/openjiuwen/openjiuwen.h:485-522`：A2A Server C ABI 声明（`openjiuwen_a2a_server_new/start/stop/free`）与线程、所有权、销毁顺序约定。
- `crates/openjiuwen-capi/include/openjiuwen/openjiuwen.h:524-584`：A2A Client C ABI 声明（`openjiuwen_a2a_client_new/attach/detach/discover_card/free`）——handle 为配置载体，`free` 不隐式 detach 的约定写在注释块。
- `crates/openjiuwen-capi/src/lib.rs:1436-1553`：A2A Server C ABI 实现（extern 包装）；`:1555-1648`：A2A Client C ABI 实现（new/free + attach 吃 handle 的签名）。
- `crates/openjiuwen-capi/src/a2a_server.rs`：Server opaque handle——`new` 校验配置、`start` spawn `serve_with_shutdown`、`stop` oneshot 优雅停机并等待、`free` 隐式 stop。
- `crates/openjiuwen-capi/src/a2a_client.rs:29-50`：`OpenJiuwenA2aClient` 配置载体 handle（`new` 校验保存、`attach` 用存储配置跑 core attach）；`:53-88`：parse/attach/detach/discover_card 对 core 线 A 入口与 well-known Card 拉取的薄封装（共享 runtime `block_on`）。
- `crates/openjiuwen-capi/src/runtime.rs:12-23`：A2A 面使用的进程共享 tokio runtime（`shared_runtime`，参照 JNI `TOKIO_RUNTIME` 先例）。
- `crates/openjiuwen-capi/examples/cpp/a2a_loopback.cpp`：loopback 示例——server_new/start → discover_card → client_new → attach(handle) → 同 handle 重复 attach（update）→ detach ×2 → client_free → server_stop/free。

### C. `openjiuwen-core` A2A Client

- `crates/openjiuwen-core/src/extension/a2a/mod.rs:222-269`：`A2aClient`、配置和 Client factory。
- `crates/openjiuwen-core/src/extension/a2a/client/a2a_remote_client.rs:82-182`：Resolver 模式和 HTTP Client 构造。
- `crates/openjiuwen-core/src/extension/a2a/client/a2a_remote_client.rs:215-357`：普通/流式发送、Task 查询和取消。
- `crates/openjiuwen-core/src/extension/a2a/client/discovery/card/agent_card_resolver.rs:19-22`：Agent Card Resolver 抽象。
- `crates/openjiuwen-core/src/extension/a2a/client/discovery/card/well_known_agent_card_resolver.rs:23-71`：well-known Agent Card 获取。
- `crates/openjiuwen-core/src/runner/drunner/remoteclient/remote_agent_registry.rs:21-49`：远端 Agent 注册、查询和注销。
- `crates/openjiuwen-core/src/runner/drunner/remoteclient/a2a_capable_remote_agent.rs:21-58`：远端 Agent 调用抽象。
- `crates/openjiuwen-core/src/remote_agent_access/remoteclient/attach.rs:49-112`：`RemoteA2aAttachConfig`（endpoint/Card 路径/device_id/auth/TLS 全部来自配置）。
- `crates/openjiuwen-core/src/remote_agent_access/remoteclient/attach.rs:134-178`：线 C 支撑——`RemoteAbilityLifecycle` 生命周期 hook（依赖倒置，attach 不回指 duplexagent）、`attached_remote_card`（attach 时缓存的 Card JSON）。
- `crates/openjiuwen-core/src/remote_agent_access/remoteclient/attach.rs:189-320`：`attach_remote_a2a_agent` / `detach_remote_a2a_agent` —— 主动拉取 Card、构造 descriptor、经 `RemoteClientFactory` 构建 client、组装 `StreamingRemoteAgent` 并注册/注销；`device_id → agent_id` 映射支撑重复发现去重与 update；detach 级联摘除与 update 元数据刷新经 lifecycle hook 驱动。
- `crates/openjiuwen-core/src/remote_agent_access/remoteclient/attach.rs:323-339`：`attached_remote_agent_ids` / `attached_agent_id_by_device` 查询辅助。
- `crates/openjiuwen-core/src/remote_agent_access/remoteclient/card_adapter.rs:34-107`：线 C 转换器——`remote_card_to_agent_card`（`id` = 远端注册表 key 对齐分发键，`name` = 补 `-agent` 后缀的 LLM 工具名，skills 摘要并入 description，input_params 固定 `query` 契约）。

### D. `openjiuwen-core` A2A Server 与 Agent 能力

- `crates/openjiuwen-core/src/extension/a2a/server/lf_axum_server.rs:50-149`：HTTP Server、Agent Card、JSON-RPC 路由和 graceful shutdown。
- `crates/openjiuwen-core/src/extension/a2a/server/openjiuwen_a2a_agent_executor.rs`：A2A Server 到本地 Agent Core 的 Executor 适配。
- `crates/openjiuwen-core/src/extension/a2a/server/transport/json_rpc_transport_wrapper.rs`：网络无关的 JSON-RPC dispatcher。
- `crates/openjiuwen-core/src/single_agent/ability.rs:27-63,150-325`：`Ability` 枚举（`Ability::Agent` 的 registry key 规则：name 优先、id 兜底）与 `BaseAbilityManager`（`add_agent`/`remove_ability`/`tool_info` 投影）。
- `crates/openjiuwen-core/src/duplexagent/ability/remote_a2a_tool_executor.rs`：远端 A2A 能力调用路径。
- `crates/openjiuwen-core/src/duplexagent/ability/duplex_mcp_tool_adapter.rs:366-396`：`Ability::Agent` 分发分支——`agent_id = card.id()（非空）否则 card.name()`，是线 C 卡片转换器必须对齐的分发键。
- `crates/openjiuwen-core/src/duplexagent/duplex_ability_manager.rs:109-115,235-262,272-281,642-665`：线 C 共享 inbox——`shared_agent_cards` + `add_agent_shared`/`remove_agent_shared`，`get_ability` 桥接（base 优先、inbox 兜底）与 `list_tool_info` 投影。
- `crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:639-653`：`add_agent_shared`/`remove_agent_shared` 的 `&self` 入口（`Arc::get_mut` 不可达的既有模式）。
- `crates/openjiuwen-core/src/duplexagent/ability/remote_ability_exposure.rs:62-185`：`expose_remote_ability` / `remove_remote_ability` / `exposed_remote_agents` 与曝光映射（remote → local → 工具名）；`:191-243` 为 attach 生命周期 hook 实现（detach 级联摘除、update 刷新）。
- 线 C 后，Card → Ability/Tool 适配与 Native attach 入口已具备最小闭环；capi 如需暴露 expose/remove，还需补对应 C ABI（当前需由 Rust 侧调用）。

### E. SoftBus

- `communication_dsoftbus/interfaces/kits/bus_center/softbus_bus_center.h:407-439`：发布/订阅回调。
- `communication_dsoftbus/interfaces/kits/bus_center/softbus_bus_center.h:460-539`：`INodeStateCb`，包括 `onNodeOffline`。
- `communication_dsoftbus/interfaces/kits/bus_center/softbus_bus_center.h:654-699`：`JoinLNN`、`LeaveLNN` 和节点状态回调注册。
- `communication_dsoftbus/interfaces/kits/bus_center/softbus_bus_center.h:828-879`：`PublishLNN`、`RefreshLNN` 及停止接口。
- `communication_dsoftbus/interfaces/kits/common/softbus_common.h:330-367,606-632`：`ConnectionAddr`、`DeviceInfo` 和设备地址信息。
