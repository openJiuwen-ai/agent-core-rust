## 分阶段说明

本变更纯新增 `crates/openjiuwen-napi` crate,不改 core/jni/py。分 5 个里程碑,每里程碑可独立验证闭环。M1(工具链)最易卡,单独验证;M3(流式 + 回调工具)是核心创新点,单独写测试;M4 补面逐模块 port;M5 文档 + 兼容性收尾。详见 `design.md`「Decisions / Migration Plan」。

## 1. crate 骨架与 workspace

- [ ] 1.1 新建 `crates/openjiuwen-napi/Cargo.toml`(`crate-type=["cdylib"]`,lib name `jiuwenrust_napi`,dep `openjiuwen-core={path="..",default-features=false}` + `max_level_*` features 透传,对齐 `crates/openjiuwen-jni/Cargo.toml:9-44`;不依赖 napi-rs/napi-sys)
- [ ] 1.2 `Cargo.toml`(workspace root `:2-11`)members 增列 `crates/openjiuwen-napi`;`cargo check -p openjiuwen-napi`(host)通过(空 lib 即可)
- [ ] 1.3 `src/lib.rs` 骨架:全局 `TOKIO_RUNTIME` lazy_static(对齐 `crates/openjiuwen-jni/src/lib.rs:55-58`)+ NAPI 符号 `extern "C"` FFI 声明(`napi_env`/`napi_value`/`napi_callback_info`/`napi_threadsafe_function` 等)+ `#[no_mangle]` 模块注册函数(`napi_module` + `napi_module_register`,对应 jni `JNI_OnLoad` `lib.rs:60-108`)

## 2. registry + JSON helper(M2 同步路径基础)

- [ ] 2.1 `src/registry.rs`:`REACT_AGENT_REGISTRY`(`Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>>`)+ `register_/get_/remove_`,对齐 `crates/openjiuwen-jni/src/registry.rs:8-30`
- [ ] 2.2 `src/helpers.rs`:`extract_string`/`new_string`/`result_or_error`/`error_json`,对齐 `crates/openjiuwen-jni/src/helpers.rs:7-50`(错误协议 `BaseError::to_dict()` → JSON,`result_type:"error"`)
- [ ] 2.3 单元测试:registry roundtrip + JSON helper 纯逻辑测试(对齐 `helpers.rs:68-90` 无 JVM 的纯 Rust 测试打法)

## 3. 同步 ReAct 路径(M2)

- [ ] 3.1 `src/react_agent.rs`:`createReActAgent`/`configure`/`invoke`/`getCard`/`destroy`/`addTool`,对齐 `crates/openjiuwen-jni/src/react_agent.rs:20-76,82-159`;`invoke` 内 `TOKIO_RUNTIME.block_on` 调 `react_loop_invoke`(对齐 `react_agent.rs:150-156`)
- [ ] 3.2 NAPI `Init` 里 `napi_set_named_property` 暴露上述方法;arkts 侧 `createReActAgent`/`invoke` 等 JSON string 入参/出参
- [ ] 3.3 M2 验证:host 单元测试(create→configure→invoke JSON 协议);ohos 交叉编译空跑(NAPI 符号链接 `libace_napi.z.so`)

## 4. 流式 + 回调工具(M3,核心)

- [ ] 4.1 `src/napi_stream.rs`:`stream(id, query, convId, onChunk)` 用 `napi_create_threadsafe_function` 包 `onChunk`;tokio worker drain `ReceiverStream<OutputSchema>`(对齐 `react_agent.rs:277-283`)经 `napi_call_threadsafe_function` 推回主线程 `CallJsCB`;chunk JSON `{"type","payload"}`(对齐 `react_agent.rs:200-205`);完成 `napi_release_threadsafe_function`
- [ ] 4.2 `src/napi_callback_tool.rs`:`NapiCallbackTool` impl `Tool`,持 `napi_ref`;`invoke` 经 tsfn 抛回主线程调 ArkTS 函数 + `oneshot` 回送结果;**约束:不在持 agent lock 临界区内 await**(对齐 jni `JniCallbackTool` `spawn_blocking` 思路,`crates/openjiuwen-jni/src/jni_callback_tool.rs:67-103`,但 OHOS 走 tsfn 非 attach)
- [ ] 4.3 `addCallbackTool(id, toolCardJson, arkTsFn)` 暴露到 NAPI surface
- [ ] 4.4 M3 验证:`napi_stream` / `napi_callback_tool` 单测(主线程 tsfn 往返 + oneshot 回送 + 死锁约束)

## 5. OHOS 交叉编译(M1,可前置/可后置,建议前置)

- [ ] 5.1 `.cargo/config.toml`:`[target.aarch64-unknown-linux-ohos`] 段,linker=NDK clang,ar=llvm-ar,`rustflags` `--target`+`--sysroot`(DevEco `sdk/default/openharmony/...`)
- [ ] 5.2 `rustup target add aarch64-unknown-linux-ohos`(若 stable 无,临时 nightly)
- [ ] 5.3 M1 验证:最小 `.so`(空 lib + 一个 `add(a,b)`)交叉编译通过 + DevEco 里 `import` 加载 + 调用成功
- [ ] 5.4 `oh-package.json5` + `Index.ets` 导出约定(`import jiuwen from 'libjiuwenrust_napi.so'`)

## 6. 补面 port(M4,逐模块)

- [ ] 6.1 `src/controller_agent.rs`:对齐 `crates/openjiuwen-jni/src/controller_agent.rs`(ControllerAgent registry + register chain)
- [ ] 6.2 `src/duplex_react_agent.rs`:对齐 `crates/openjiuwen-jni/src/duplex_react_agent.rs`(DuplexReActAgent registry,`Arc` 直存无内 Mutex,对齐 `registry.rs:55-77`)
- [ ] 6.3 `src/napi_model.rs`:对齐 `crates/openjiuwen-jni/src/jni_model.rs`(Model/ModelCallId)
- [ ] 6.4 `src/napi_mcp.rs`:对齐 `crates/openjiuwen-jni/src/jni_mcp.rs`(MCP client)
- [ ] 6.5 `src/napi_a2a.rs`(client):对齐 `crates/openjiuwen-jni/src/jni_a2a.rs` 的 client 部分(`nativeSendMessage`/`nativeGetTask`/`nativeCancelTask` 等);streaming 走 M3 的 tsfn 模式
- [ ] 6.6 `src/napi_sysop.rs`:对齐 `crates/openjiuwen-jni/src/jni_sysop.rs`
- [ ] 6.7 `src/napi_context_engine.rs`:对齐 `crates/openjiuwen-jni/src/jni_context_engine.rs`
- [ ] 6.8 `src/napi_runner.rs`:对齐 `crates/openjiuwen-jni/src/jni_runner.rs`

## 7. 兼容性收尾 + 文档(M5)

- [ ] 7.1 `rusqlite`(bundled C 源)ohos 交叉编译验证(需 NDK clang 编 C)
- [ ] 7.2 `libloading`/`redis`/`axum`/`a2a-*` ohos 交叉编译逐项验证;第一版 `default-features=false`+`max_level_info` 最小包,逐步放 a2a/redis
- [ ] 7.3 `docs/zh/2.开发指南/` 下新增鸿蒙构建/集成页(呼应已有 Java/Rust 双版本 `构建XXXAgent.md` 文档树);arkts 示例(`createReActAgent`/`configure`/`invoke`/`stream`/`addCallbackTool`)
- [ ] 7.4 `napi_add_env_cleanup_hook` 清理钩子(对齐鸿蒙 native 模块生命周期严格要求)
- [ ] 7.5 A2A server(`nativeServe` 等价)评估:倾向后置(M5+),第一版聚焦单机 agent // TODO 后置

## 8. 端到端验证

- [ ] 8.1 M2:host 单元测试(create→configure→invoke JSON 协议全过)
- [ ] 8.2 M3:`napi_stream` / `napi_callback_tool` 单测全过(tsfn 往返 + oneshot + 死锁约束)
- [ ] 8.3 M5:DevEco hap 内 `import jiuwen from 'libjiuwenrust_napi.so'`,arkts 跑通 ReAct invoke + stream + callback tool 全链路
- [ ] 8.4 回滚验证:移除 `crates/openjiuwen-napi` + workspace members 项,core/jni/py 编译不受影响
