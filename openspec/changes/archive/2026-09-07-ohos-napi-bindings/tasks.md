## 分阶段说明

本变更纯新增 `crates/openjiuwen-napi` crate,不改 core/jni/py。分 5 个里程碑,每里程碑可独立验证闭环。M1(工具链)最易卡,单独验证;M3(流式 + 回调工具)是核心创新点,单独写测试;M4 补面逐模块 port;M5 文档 + 兼容性收尾。详见 `design.md`「Decisions / Migration Plan」。

## 1. crate 骨架与 workspace

- [x] 1.1 新建 `crates/openjiuwen-napi/Cargo.toml`(`crate-type=["cdylib"]`,lib name `jiuwenrust_napi`,dep `openjiuwen-core={path="..",default-features=false}` + `max_level_*` features 透传,对齐 `crates/openjiuwen-jni/Cargo.toml:9-44`;不依赖 napi-rs/napi-sys)
- [x] 1.2 `Cargo.toml`(workspace root `:2-11`)members 增列 `crates/openjiuwen-napi`;`cargo check -p openjiuwen-napi`(host)通过(空 lib 即可)
- [x] 1.3 `src/lib.rs` 骨架:全局 `TOKIO_RUNTIME` lazy_static(对齐 `crates/openjiuwen-jni/src/lib.rs:55-58`)+ NAPI 符号 `extern "C"` FFI 声明(`napi_env`/`napi_value`/`napi_callback_info`/`napi_threadsafe_function` 等)+ `#[no_mangle]` 模块注册函数(`napi_module` + `napi_module_register`,对应 jni `JNI_OnLoad` `lib.rs:60-108`)

## 2. registry + JSON helper(M2 同步路径基础)

- [x] 2.1 `src/registry.rs`:`REACT_AGENT_REGISTRY`(`Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>>`)+ `register_/get_/remove_`,对齐 `crates/openjiuwen-jni/src/registry.rs:8-30`
- [x] 2.2 `src/helpers.rs`:`extract_string`/`new_string`/`result_or_error`/`error_json`,对齐 `crates/openjiuwen-jni/src/helpers.rs:7-50`(错误协议 `BaseError::to_dict()` → JSON,`result_type:"error"`)
- [x] 2.3 单元测试:registry roundtrip + JSON helper 纯逻辑测试(对齐 `helpers.rs:68-90` 无 JVM 的纯 Rust 测试打法)

## 3. 同步 ReAct 路径(M2)

- [x] 3.1 `src/react_agent.rs`:`createReActAgent`/`configure`/`invoke`/`getCard`/`destroy`/`addTool`,对齐 `crates/openjiuwen-jni/src/react_agent.rs:20-76,82-159`;`invoke` 内 `TOKIO_RUNTIME.block_on` 调 `react_loop_invoke`(对齐 `react_agent.rs:150-156`)
- [x] 3.2 NAPI `Init` 里 `napi_set_named_property` 暴露上述方法;arkts 侧 `createReActAgent`/`invoke` 等 JSON string 入参/出参(实际走 `napi_define_properties` + `m2_property_descriptors()`,与 M1 `module_init` 同路径,比逐属性 `napi_set_named_property` 在 OHOS 上更 battle-tested)
- [x] 3.3 M2 验证:host 单元测试(create→configure→invoke JSON 协议);ohos 交叉编译空跑(NAPI 符号链接 `libace_napi.z.so`;`aws-lc-sys` 经 DevEco cmake+ninja+NDK clang,需 `CC`/`CXX`/`CMAKE`/`NINJA` env)

## 4. 流式 + 回调工具(M3,核心)

- [x] 4.1 `src/napi_stream.rs`:`stream(id, query, convId, onChunk)` 用 `napi_create_threadsafe_function` 包 `onChunk`;tokio worker drain `ReceiverStream<OutputSchema>`(对齐 `react_agent.rs:277-283`)经 `napi_call_threadsafe_function` 推回主线程 `CallJsCB`;chunk JSON `{"type","payload"}`(对齐 `react_agent.rs:200-205`);完成 `napi_release_threadsafe_function`
- [x] 4.2 `src/napi_callback_tool.rs`:`NapiCallbackTool` impl `Tool`,持 tsfn;`invoke` 经 tsfn 抛回主线程调 ArkTS 函数 + `oneshot` 回送结果;**约束:不在持 agent lock 临界区内 await**(对齐 jni `JniCallbackTool` `spawn_blocking` 思路,`crates/openjiuwen-jni/src/jni_callback_tool.rs:67-103`,但 OHOS 走 tsfn 非 attach)
- [x] 4.3 `addCallbackTool(id, toolCardJson, arkTsFn)` 暴露到 NAPI surface
- [x] 4.4 M3 验证:`napi_stream` / `napi_callback_tool` 单测(主线程 tsfn 往返 + oneshot 回送 + 死锁约束)

**M3 平台约束(NAPI vs JNI 的本质差异)**:tsfn 的 `call_js_cb` 只能在 ArkTS **主线程**执行。jni 的回调工具经 `attach_current_thread_permanently` 在 worker 线程直接调 Java(不依赖主线程空闲);NAPI 无 attach,回调必须主线程。因此:
- **`stream`(异步)**:主线程空闲→回调工具可用,tsfn 往返正常。
- **同步 `invoke`(M2 的 `block_on`)**:主线程整个被 `block_on` 占住→若 agent 配了回调工具,`tool.invoke()` await oneshot 时 `call_js_cb` 无法执行→死锁。这是平台固有约束(core 的 `react_loop_invoke`/`react_loop_stream` 都在 `agent.lock()` 内调用 `ability_manager.execute`,而 NAPI 无法让非主线程调 ArkTS)。**回调工具仅应在异步(stream)路径下使用**;同步 `invoke` 路径配回调工具会死锁,ArkTS 侧应避免。
- 跨线程句柄:`napi_threadsafe_function` 是裸指针,不 `Send`/`Sync`。用 `NapiThreadsafeFunction`(unsafe impl Send+Sync,tsfn 本就是引用计数跨线程设计)+ `SendPtr`(包装 `Box::into_raw` 的 chunk/oneshot 指针,跨 await 持有)解决。

## 5. OHOS 交叉编译(M1,可前置/可后置,建议前置)

- [x] 5.1 `.cargo/config.toml`:`[target.aarch64-unknown-linux-ohos`] 段,linker=NDK clang,ar=llvm-ar,`rustflags` `--target`+`--sysroot`(DevEco `sdk/default/openharmony/...`)
- [x] 5.2 `rustup target add aarch64-unknown-linux-ohos`(若 stable 无,临时 nightly)(stable 1.97.1 自带)
- [x] 5.3 M1 验证:最小 `.so`(空 lib + 一个 `add(a,b)`)交叉编译通过 + DevEco 里 `import` 加载 + 调用成功(真实设备 `add(2,3)=5`,commit `fe292c5`)
- [x] 5.4 `oh-package.json5` + `Index.ets` 导出约定(`import jiuwen from 'libjiuwenrust_napi.so'`)

## 6. 补面 port(M4,逐模块)

- [x] 6.1 `src/controller_agent.rs`:对齐 `crates/openjiuwen-jni/src/controller_agent.rs`(ControllerAgent registry + register chain)
- [x] ~~6.2 `src/duplex_react_agent.rs`~~ **决策：不移植** — duplex / `openjiuwen-core` 下 `duplexagent` 目录本里程碑不移植(用户 2026-08-25 决定；任务关闭)。
- [x] 6.3 `src/napi_model.rs`:对齐 `crates/openjiuwen-jni/src/jni_model.rs`(Model/ModelCallId;modelCreate/modelInvoke/modelStream/modelDestroy/modelGenerateImage/Speech/Video + modelCallIdSet/Get/Clear)
- [x] 6.4 `src/napi_mcp.rs`:对齐 `crates/openjiuwen-jni/src/jni_mcp.rs`(MCP client)
- [x] 6.5 `src/napi_a2a.rs`(client):对齐 `crates/openjiuwen-jni/src/jni_a2a.rs` 的 client 部分 — 8 client 方法(a2aCreate/Destroy/SendMessage/GetTask/CancelTask/SendStreamingStart/PollEvent/SendStreamingStop)+ 10 transformer/URL helper(FetchAgentCard/MergeEvents/FromA2aResponse/ResolveServiceBaseUrl/NormalizeJsonRpcUrl/FromAgentCard/BuildSendMessageRequest/FromA2aMessage/ExtractTextFromParts/AppendJsonRpcPath)。streaming 走 **pull-mode**(mpsc+timeout 轮询,非 M3 tsfn)——ArkTS 调用方是主动 poller;idle 用空串/结束用 null 区分(防 SA→DA 首 token 30s 空档误判结束)。**A2A server(serve/shutdown/handleRequest/setTaskStore)后置 M5**(依赖 RustA2aExecutor + axum + redis 交叉编译验证 7.2)。host 纯逻辑测试(registry + pull-mode 通道桥)2 项 + ohos .so 通过
- [x] 6.6 `src/napi_sysop.rs`:对齐 `crates/openjiuwen-jni/src/jni_sysop.rs`(sysCreate/sysDestroy/sysReadFile/sysWriteFile/sysListFiles/sysSearchFiles/sysExecuteCode/sysExecuteCmd)
- [x] 6.7 `src/napi_context_engine.rs`:对齐 `crates/openjiuwen-jni/src/jni_context_engine.rs` — 16 方法(ceCreate/ceDispose/ceCreateContext/ceGetContext/ceSaveContexts[no-op]/ceContextSize/ceGetMessages/ceAddMessages/ceSetMessages/ceContextPopMessages/ceClearMessages/ceContextSessionId/ceContextContextId/ceContextStatistic/ceGetContextWindow/ceContextCompress);`tokio::sync::Mutex` 持 context 锁跨 await;错误码 120300-120303;host 纯逻辑测试(context_key 折叠/parse_json/build_stats 角色计数)4 项 + ohos 交叉编译 .so 通过
- [x] 6.8 `src/napi_runner.rs`:对齐 `crates/openjiuwen-jni/src/jni_runner.rs`

## 7. 兼容性收尾 + 文档(M5)

- [x] 7.1 `rusqlite`(bundled C 源)ohos 交叉编译验证 — `rusqlite` 是 core 的 workspace dep(features=["bundled"] → libsqlite3-sys 编 C 源);M4 `.so` 里 `llvm-nm` 含 **1721 个 sqlite3_* 符号**(`sqlite3_open`/`close`/`prepare`/`step`),证明 NDK clang 已编 SQLite C 源并静态链入。无需额外配置(走 M2 的 CC/CFLAGS_aarch64_unknown_linux_ohos env)
- [x] 7.2 `libloading`/`redis`/`axum`/`a2a-*` ohos 交叉编译逐项验证 — 四者都是 core 的非可选 workspace dep(napi crate 经 core 传递引入);M2+ OHOS 交叉编译全程成功即证明它们全部 cross-compile 通过。`.so` 里 `dlopen`/`dlsym` 为 UND(libloading→libdl),axum/redis 的 Rust 符号均在。`default-features=false` + `max_level_info` 作为 release 构建形态已在 features passthrough 里就绪(`cargo build --release --no-default-features --features max_level_info`)
- [x] 7.3 `docs/zh/2.开发指南/` 下新增鸿蒙构建/集成页 — `基础功能/鸿蒙版本/`(Readme + 集成与构建.md:交叉编译/.so 放置/HAP 打包签名/ArkTS import/JSON 边界协议/同步异步模型/已知坑/生命周期) + `智能体/鸿蒙版本/`(Readme + 构建ReActAgent.md + 构建ControllerAgent.md,含 `createReActAgent`/`configure`/`invoke`/`stream`/`addCallbackTool` 完整 ArkTS 示例);更新 智能体/基础功能 Readme 指向鸿蒙版
- [x] 7.4 `napi_add_env_cleanup_hook` 清理钩子 — `napi_cleanup.rs` 在 `module_init` 注册 env-teardown 回调,env 销毁时 drain 全部 registry(react/controller/model/mcp/context-engine/a2a client+stream/sysop);**不在回调内 `block_on`**(env 已在拆解,运行时仍进程级存活但嵌套 drive 不安全)——只 `HashMap::clear` 释放 Arc,agent transport drop 在运行时 drop 时跑;a2a stream registry 用 `blocking_lock` + `join.abort()`。.so 验证 `env_cleanup_cb` 在 .text、`napi_add_env_cleanup_hook` 为 U 符号
- [x] 7.5 A2A server(`nativeServe` 等价)评估:倾向后置(M5+),第一版聚焦单机 agent — **确认后置**。理由:A2A server(serve/shutdown/handleRequest/handleRequestPollEvent/handleRequestStop/setTaskStore)依赖 `RustA2aExecutor`(controller/react 调度)+ axum HTTP transport + 可选 redis(`RedisA2aTaskStore` 跨 pod 任务续传);axum/redis 的 ohos cross-compile 虽已验证(7.2),但 server 的设计(端口绑定/生命周期/ArkTS 回调执行器 `addTaskExecutor` 的 tsfn 死锁)需独立设计评审 + 真机验证。本里程碑 A2A **客户端**(18 方法,见 6.5)已可用并独立交付,无 axum 依赖。server 待后续里程碑开工

## 7.6 ArkTS 设备信息回调工具(真机验证)

- [x] 7.6.1 `examples/demo_napi_hap/entry/src/main/ets/tools/DeviceInfoTool.ets` — 纯 ArkTS 实现的回调工具 `getDeviceInfo`(经 `addCallbackTool` 注册,无 Rust 侧工作):读蓝牙(`access.getState()`)、WiFi(`wifiManager.isWifiActive/getLinkedInfoSync`)、存储(`statfs.getFreeSizeSync/getTotalSizeSync`,命名空间是 `statfs` 非 `statvfs`)、位置开关(`geoLocationManager.isLocationEnabled`)+ 缓存坐标、设备(`deviceInfo.*`)、电池(`batteryInfo.*`)。约束:回调必须**同步返回 JSON**(`tool_call_js_cb` 立即读返回值,无 await)→ 全用同步 OHOS API;异步值(经纬度)经后台 `setInterval` 刷新 `cachedLocation` 缓存,回调返回缓存 + `fixAgeSec`。ArkTS 严格模式(`arkts-no-untyped-obj-literals`)下嵌套对象字面量须显式声明类型——`result['x'] = {error:...}` 被拒,改 `const x: Record<string,Object> = {}; x['k']=v;`;`Record<string,Object>` 值不能为 `null`,用 `available:false` 标志。位置权限 `APPROXIMATELY_LOCATION`/`LOCATION` + `GET_WIFI_INFO` 在 `module.json5` requestPermissions 声明,`EntryAbility` 里 `requestPermissionsFromUser` 弹窗
- [x] 7.6.2 真机验证:用户问"手机连接哪个 wifi" → LLM 调 getDeviceInfo → 返回真实值(wifi ssid "Huawei-Employee" rssi -45 5G、蓝牙开、存储 474GB/320GB free、坐标 lat 34.1990/lon 108.8352 acc 6.9m、设备 HUAWEI ADY-AL10、电量 100%),无 ANR。SYSTEM_PROMPT(LocalConfig.ets)加入 getDeviceInfo 指引

## 8. SDK HAR 分发(milestone:SDK 目录结构调整)

- [x] 8.1 权威 `index.d.ts` 移出 examples → **crate root**(`crates/openjiuwen-napi/index.d.ts`,82 方法声明 = 注册零差异),作为 ArkTS 类型面唯一真源
- [x] 8.2 `sdk/` 独立 DevEco project(A2):`build-profile.json5`(无 signingConfigs,HAR 是库非可运行 app)、`hvigorfile.ts`(appTasks)、`hvigor/hvigor-config.json5`、`openjiuwen/` 模块(`module.json5` type:`har`、`hvigorfile.ts` harTasks、`build-profile.json5` 无 externalNativeOptions、`oh-package.json5` main:`Index.ets` + `libjiuwenrust_napi.so` file: dep、`src/main/ets/Index.ets` `export * from 'libjiuwenrust_napi.so'`、`src/main/cpp/types/libjiuwenrust_napi/oh-package.json5` + `index.d.ts`、`src/main/libs/arm64-v8a/libjiuwenrust_napi.so`)
- [x] 8.3 `dist.ps1` — 单命令打包:cargo cross-compile(workspace root `target/`,非 member target;`--manifest-path` 定 member)→ stage `.so` 到 `sdk/openjiuwen/libs/arm64-v8a/` → stage `index.d.ts` 到 `sdk/.../cpp/types/.../` → (可选)`-Har` 跑 `assembleHar` 产 `openjiuwen.har`。`-SkipBuild` 复用已编 `.so`
- [x] 8.4 gitignore:`sdk/.gitignore` 忽略 staged `src/main/cpp/types/.../index.d.ts` + `openjiuwen/libs/` + `*.har`;crate `.gitignore` 忽略 `*.har`/`*.so`
- [x] 8.5 example 转纯 HAR 消费方(已真机验证):`entry/oh-package.json5` 加 `"openjiuwen": "file:../../../sdk/openjiuwen/build/default/outputs/default/openjiuwen.har"`;删除 example 自身 `cpp/types/` + `entry/libs/`,import 改为 `import * as jiuwen from 'openjiuwen'`;`build-profile.json5` products 加 `strictMode.useNormalizedOHMUrl:true`(Bytecode HAR 必需,否则 00306046);`ohpm install` → `assembleHap` 通过,HAP 内 `libs/arm64-v8a/libjiuwenrust_napi.so`(15.7MB stripped,md5 与 HAR 内一致 `8d40…`)由 HAR 透传收集,非本地陈旧副本
- [x] 8.5b **HAR `Index.ets` 必须显式 re-export,不能用 `export *`** — `export * from 'libjiuwenrust_napi.so'` 能编译但运行期每个函数都是 `undefined`(`TypeError: undefined is not callable`);ArkTS AOT 静态解析 `.so` 命名绑定只在**显式** `export { add, createReActAgent, ... } from 'libjiuwenrust_napi.so';` 时成立(真机验证 2026-08-25)。消费者编译期不管哪种都通过(类型经包的 re-export 解析),仅运行时区分。显式列表由 crate-root `index.d.ts` 生成
- [x] 8.5c 修正 crate-root `index.d.ts` 为真实签名(与 Rust `*_cb` 的 argv 数/返回对齐):`createReActAgent(agentId,name,description)`、`configure(agentId,configJson):void`、`invoke(agentId,inputsJson,conversationId?)`、`stream(...):string`、`addCallbackTool(...):string`、`modelInvoke/modelStream(handle,messagesJson,toolsJson?,modelName?,override?):string`、`sysReadFile(handle,path,encoding?)`、`sysExecuteCode(handle,code,language)`、`runnerRunAgent(agentId,inputsJson,sessionId?)`、`runnerAddCallbackTool(arkTsFn,toolCardJson,tag)`、`mcpDisconnect(handle,timeout?)`、`controllerInvoke/Stream(...conversationId?)` 等 —— 此前 staged `.d.ts` 基于旧签名,导致 ArkTS 编译期错误(10505001)后经对齐修复
- [x] 8.6 真机回归(已通过):重编译 + 重签 + 重装后 `createReActAgent -> chat-agent-1`、`addCallbackTool -> added_callback_getDeviceInfo`、`agent ready`、`probeModelCreate -> {"handle":"model_1"}`、5 个 MCP server 共 31 tools 全部 attach、LLM probe 返回 200、location 缓存刷新——无 `agent init failed` / `undefined is not callable`。example 作为纯 HAR 消费方工作正常



- [x] 8.1 M2:host 单元测试(create→configure→invoke JSON 协议全过)
- [x] 8.2 M3:`napi_stream` / `napi_callback_tool` 单测全过(tsfn 往返 + oneshot + 死锁约束)
- [x] 8.3 M5:DevEco hap 内 `import jiuwen from 'libjiuwenrust_napi.so'`,arkts 跑通 NAPI 全链路 — **已真机验证通过**。签名走 DevEco UI 自动签名(本机 `~/.ohos/config/` 材料含加密 keystore/profile 密码,命令行 `hap-sign-tool` 取不到明文,只能 DevEco 解密),签名配置快照存 `build-profile.json5.signed`(`.gitignore` 忽略,含加密密码块,本地复用);`products[0].signingConfig="default"` 已补;`SignHap` 真正执行(1s,非跳过)。重建流程:`rm -rf entry/build/default/intermediates/{libs,stripped_native_libs}` → `hvigorw assembleHap --mode module -p product=default -p buildMode debug`(PowerShell 设 DEVECO_SDK_HOME/JAVA_HOME)→ 产出 `entry-default-signed.hap`(29.5MB,hap 内 `libs/arm64-v8a/libjiuwenrust_napi.so` stripped 29.15MB)→ `hdc shell bm uninstall -n com.openjiuwen.napi.example` → `hdc install <signed.hap>` → `hdc shell aa start -a EntryAbility -b com.openjiuwen.napi.example` → `hdc shell hilog -x | grep JiuwenNapiAdd`。真机日志(PID 48044,tag `JiuwenNapiAdd`):`add(2, 3) = 5`,无 FaultLogger/SigSegv 崩溃。`.d.ts` 对齐全部 **82 个方法**(声明 = 注册,零差异)。M1 基础链路(ArkTS→libace_napi.z.so→libjiuwenrust_napi.so→Rust)在重签重装后完整跑通
- [x] 8.4 回滚验证:移除 `crates/openjiuwen-napi` + workspace members 项,core/jni/py 编译不受影响 — `grep -rn openjiuwen-napi crates/*/Cargo.toml crates/*/src/`(排除自身)为空,**无任何 crate 反向依赖 napi**(napi 只单向依赖 core,是 workspace 叶子)。`cargo build -p openjiuwen-core -p openjiuwen-jni` 通过(仅各自既有 warning,与 napi 无关);`openjiuwen-py` 失败仅因缺 Python 解释器(pyo3 build.rs,与 napi 无关)。回滚=删 `crates/openjiuwen-napi/` + 从 `Cargo.toml` members 去掉那行,core/jni/py 不受影响
