## Why

agent-core-rust 已对外暴露两套语言绑定:JVM(`crates/openjiuwen-jni`,`jni` crate + `JNI_OnLoad` 手写 `register_native_methods`,`crates/openjiuwen-jni/src/lib.rs:60`)与 CPython(`crates/openjiuwen-py`,PyO3,`crate-type=["cdylib"]`,`crates/openjiuwen-py/Cargo.toml:22-24`)。HarmonyOS Next 开发者使用 ArkTS 语言,无法直接消费上述任一套:JVM 绑定依赖 JVM 运行时(鸿蒙无),PyO3 依赖 CPython(鸿蒙无)。鸿蒙原生扩展的唯一官方通道是 NAPI(Node-API 兼容子集,符号经 `libace_napi.z.so` 导出),且 ArkTS 回调只能在 ArkTS 主线程执行,子线程→主线程回调唯一合法通道是 `napi_threadsafe_function`。

这造成 agent-core-rust 对鸿蒙生态零覆盖:鸿蒙开发者无法用 ArkTS 构建 agent 应用。新增 `crates/openjiuwen-napi`(cdylib,链接 `libace_napi.z.so`,手写 `napi_module_register`),镜像 `openjiuwen-jni` 的架构(全局 tokio runtime + registry + JSON-over-boundary + 回调桥),让 Rust core 经 NAPI 暴露给 ArkTS,鸿蒙开发者以 `import jiuwen from 'libjiuwenrust_napi.so'` 消费。不用 napi-rs 框架:其至今未官方支持 `*-linux-ohos` target([napi-rs issue #1779](https://github.com/napi-rs/napi-rs/issues/1779) 未合并),且 OHOS 链接目标是 `libace_napi.z.so` 而非 `libnode.so`,用框架需长期维护 fork。手写绑定与现有 jni crate 哲学一致(`crates/openjiuwen-jni/src/lib.rs:60-108` 即「底层 `jni` crate + 手写 register」无框架打法),三套绑定风格统一,无框架升级被动风险;仓库已有手写 C ABI 先例(`crates/openjiuwen-core/src/plugin/plugin_sdk/mod.rs:45-72` + `include/plugin_sdk.h`)。

## What Changes

- **新增 crate `crates/openjiuwen-napi`**(cdylib,`crate-type=["cdylib"]`,lib name `jiuwenrust_napi`),`Cargo.toml` 依赖 `openjiuwen-core = { path="..", default-features=false }` + 同构 `max_level_*` features 透传(对齐 `openjiuwen-jni/Cargo.toml:9-44`);workspace `Cargo.toml:2-11` members 增列。不依赖 `napi-rs`/`napi-sys` 上游 crate(NAPI 符号手写 `extern "C"` FFI + 链接 `libace_napi.z.so`)。
- **架构镜像 jni crate**:全局 `TOKIO_RUNTIME` lazy_static(对齐 `lib.rs:55-58`)+ agent registry(对齐 `registry.rs:8-15`)+ JSON helper(`extract_string`/`new_string`/`result_or_error`/`error_json`,对齐 `helpers.rs:7-50`)。模块注册用 OHOS `napi_module` + `Init` 里 `napi_set_named_property`,对应 jni 的 `JNI_OnLoad` register 链(`lib.rs:60-108`)。
- **同步路径**:`createReActAgent`/`configure`/`invoke`/`getCard`/`destroy`/`addTool`/`addCallbackTool`,对齐 `react_agent.rs:20-76` 的 NativeMethod 集;`invoke` 内 `TOKIO_RUNTIME.block_on` 调 `react_loop_invoke`(对齐 `react_agent.rs:130-159`)。
- **流式路径**:`stream(id, query, convId, onChunk)` 用 `napi_threadsafe_function` 把 ArkTS `onChunk(type,payload)` 包成线程安全函数;tokio worker drain `ReceiverStream<OutputSchema>`(对齐 `react_agent.rs:277-283`),每 chunk 经 tsfn 推回主线程 `CallJsCB` 调 ArkTS 回调。chunk 同样以 JSON string 过界(`{"type","payload"}`),与 jni `native_stream_cb`(`react_agent.rs:222-294`)协议一致。worker 完成后 `napi_release_threadsafe_function`(否则泄漏)。
- **回调式工具**:`NapiCallbackTool` impl `Tool`,持 `napi_ref`;`invoke` 经 tsfn 把 `inputs_json` 抛回主线程调 ArkTS 函数,结果经 oneshot 回送 tokio future(对应 jni `JniCallbackTool` 的 `spawn_blocking` + `attach_current_thread_permanently`,`jni_callback_tool.rs:67-103`,但 OHOS 无 attach,必须走 tsfn)。
- **OHOS 交叉编译配置**:`.cargo/config.toml` 指定 NDK clang linker + sysroot + `rustflags`,target `aarch64-unknown-linux-ohos`;`.so` 产物按 OHOS native 模块约定入 hap `libs/arm64-v8a/`,配 `oh-package.json5` + `Index.ets`。
- **文档**:`docs/zh/2.开发指南/` 下新增鸿蒙构建/集成文档,呼应已有 Java/Rust 双版本智能体文档树。

## Capabilities

### New Capabilities

- `ohos-napi-bridge`: Rust core 经 NAPI 暴露给鸿蒙 ArkTS;新增 `crates/openjiuwen-napi` cdylib,镜像 jni crate 架构(tokio runtime + registry + JSON boundary + threadsafe_function 回调),支持同步 invoke / 流式 stream / 回调式工具。

### Modified Capabilities

- (无:本变更新增独立 crate,不改动 jni/py 绑定与 core 公共 API;workspace `Cargo.toml` 仅增 members 项。)

## Impact

- **agent-core-rust**:
  - 新增 `crates/openjiuwen-napi/`(Cargo.toml + src/lib.rs + src/registry.rs + src/helpers.rs + src/react_agent.rs + src/napi_callback_tool.rs + src/napi_stream.rs + NAPI 符号 FFI 声明 + ohos 交叉编译 config)
  - `Cargo.toml:2-11` workspace members 增 `crates/openjiuwen-napi`
  - 文档 `docs/zh/2.开发指南/` 增鸿蒙构建/集成页
- **不改动**:`openjiuwen-core`、`openjiuwen-jni`、`openjiuwen-py` 源码与契约;core 公共 API 不变(NAPI 侧纯消费)。
- **依赖**:新增对 OHOS NDK 的构建期依赖(链接 `libace_napi.z.so`);不引入 napi-rs/napi-sys 上游 crate。`reqwest`(rustls)/`rusqlite`(bundled)/`libloading`/`redis`/`axum`/`a2a-*` 需在 ohos target 上交叉编译验证(M1/M5 逐项确认)。
- **风险**:ohos rust target 仍在演进(个别 std/path 行为可能差异);`NapiCallbackTool` 的 tsfn 往返是反向等待,持 agent lock 时同步等回调有死锁风险;napi-rs 若未来正式支持 ohos 可评估迁移(当前不等待)。
- **不在范围**:不改 a2a wire 协议;不实现 NAPI 的 Promise/async-iterator 变体(第一版回调式);不下沉 jni/py 已有逻辑;不处理 navi/cockpit_eval。
