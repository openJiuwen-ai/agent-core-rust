## Context

agent-core-rust 对外已有两套语言绑定:

- **JVM**:`crates/openjiuwen-jni`,`jni` crate,`crate-type=["cdylib"]`(`crates/openjiuwen-jni/Cargo.toml:28-30`),`JNI_OnLoad`(`src/lib.rs:60-108`)里一串 `register_xxx_methods` 把 NativeMethod 注册到 `com/openjiuwen/jni/*` Java 类。架构三件套:全局 `TOKIO_RUNTIME` lazy_static(`src/lib.rs:55-58`,因 Java 调用方期望同步返回,`block_on`)、agent registry(`src/registry.rs:8-15`,`Arc<Mutex<HashMap<id, Arc<tokio::sync::Mutex<ReActAgent>>>>>`)、JSON-over-boundary helper(`src/helpers.rs:7-50`,`extract_jstring`/`new_jstring`/`jni_result_or_error`/`jni_error_json`,错误用 `BaseError.to_dict()` → JSON)。
- **CPython**:`crates/openjiuwen-py`,PyO3,`crate-type=["cdylib"]`(`crates/openjiuwen-py/Cargo.toml:22-24`),`#[pyclass]`/`#[pymethods]` 风格。

HarmonyOS Next 开发者用 ArkTS,两套都消费不了:JVM 要 JVM 运行时(鸿蒙无),PyO3 要 CPython(鸿蒙无)。鸿蒙原生扩展唯一官方通道是 **NAPI**(Node-API 兼容子集,符号经 `libace_napi.z.so` 导出),ArkTS 以 `import xxx from 'libxxx.so'` 引用 native 模块。两个鸿蒙特有约束决定方案:

1. **ArkTS 回调只能在 ArkTS 主线程执行**——native 子线程不能直接 `napi_call_function` 调 ArkTS 函数,唯一跨线程合法通道是 `napi_threadsafe_function`(tsfn)。
2. **ArkTS 无 Python 的 async generator,也不支持 Node worker_threads**——流式输出用回调式(对应 jni `native_stream_cb`)最地道,第一版不做 Promise/iterator 变体。

仓库已有手写 C ABI 先例(`crates/openjiuwen-core/src/plugin/plugin_sdk/mod.rs:45-72` + `include/plugin_sdk.h`,`#[repr(C)]` + `plugin_entry` 固定符号),证明「手写 FFI、不用上层框架」是本仓哲学,且 jni crate 即此打法(`jni` crate 底层绑定 + 手写 register,非 napi-rs 式框架)。

napi-rs 至今未官方支持 `*-linux-ohos` target([napi-rs issue #1779](https://github.com/napi-rs/napi-rs/issues/1779) 未合并);要用须长期维护 fork 且改 `napi-sys` 链接目标(`libace_napi.z.so` 而非 `libnode.so`)。本方案不用 napi-rs。

## Goals / Non-Goals

**Goals:**
- 新增 `crates/openjiuwen-napi` cdylib,把 Rust core 经 NAPI 暴露给鸿蒙 ArkTS
- 架构镜像 jni crate(全局 tokio runtime + registry + JSON boundary + 回调桥),三套绑定风格统一
- 同步 invoke / 流式 stream(tsfn 回调)/ 回调式工具(NapiCallbackTool via tsfn)三类核心路径可用
- OHOS 交叉编译工具链打通(`aarch64-unknown-linux-ohos`),`.so` 能在 hap 里被 `import` 加载
- 不引入 napi-rs/napi-sys 上游依赖

**Non-Goals:**
- 不改 `openjiuwen-core` / `openjiuwen-jni` / `openjiuwen-py` 源码与契约(NAPI 侧纯消费 core 公共 API)
- 不实现 NAPI 的 Promise / async-iterator 变体(第一版回调式;后续可加)
- 不下沉 jni/py 已有的 a2a helper 逻辑(transformer.rs 等不变)
- 不处理 navi / cockpit_eval
- 不改 a2a wire 协议
- 不等 napi-rs 官方支持 ohos(不作为前置)

## Decisions

### D1: 不用 napi-rs,手写 NAPI 绑定 —— 镜像 jni crate 打法

新增 `crates/openjiuwen-napi`,`crate-type=["cdylib"]`,lib name `jiuwenrust_napi`,NAPI 符号用 `extern "C"` FFI 手写声明(`napi_env`/`napi_value`/`napi_callback_info`/`napi_threadsafe_function` 等),链接 `libace_napi.z.so`(`build.rs` 或 `#[link]`);模块注册用 OHOS `napi_module` + `__attribute__((constructor)) RegisterModule`(`napi_module_register`),`Init` 里 `napi_set_named_property` 暴露方法。对应 jni 的 `JNI_OnLoad`(`crates/openjiuwen-jni/src/lib.rs:60-108`)register 链。

理由:(1) napi-rs 未支持 ohos([#1779](https://github.com/napi-rs/napi-rs/issues/1779)),用框架需长期 fork;(2) 与本仓哲学一致(jni crate 即「底层绑定 + 手写 register」无框架打法,`crates/openjiuwen-jni/src/lib.rs:60`);(3) 三套绑定风格统一,鸿蒙侧无框架升级被动风险;(4) 仓库已有手写 C ABI 先例(plugin_sdk)。

不选 napi-rs fork:维护成本高、升级被动、`napi-sys` 改链接目标是 fork 持续工作。

### D2: 全局 tokio runtime + agent registry —— 直接复刻 jni crate

`lazy_static! TOKIO_RUNTIME`(`tokio::runtime::Runtime::new()`,对齐 `crates/openjiuwen-jni/src/lib.rs:55-58`);ArkTS 调用期望同步返回,`invoke` 等用 `TOKIO_RUNTIME.block_on`(对齐 `react_agent.rs:150`)。agent registry 用 `Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>>`(对齐 `registry.rs:8-15`),`register_/get_/remove_` 三件套原样。后续 Controller/Duplex registry 同样复刻(`registry.rs:9-15` 的多 registry 模式)。

理由:arkts 调用模型与 jvm 同步返回语义一致,运行时与 registry 结构可直接 fork,零设计风险。

### D3: JSON-over-boundary —— 复用 jni helper 协议

NAPI 侧 helper:`extract_string`(`napi_get_value_string_utf8`)、`new_string`(`napi_create_string_utf8`)、`result_or_error`(对齐 `helpers.rs:24-36`,`Result<Value, BaseError>` → JSON,`Ok` 序列化 Value、`Err` 序列化 `BaseError::to_dict()`)、`error_json`(对齐 `helpers.rs:43-50`,`{code,message,result_type:"error"}`)。所有 NAPI 方法签名以 JSON string 入参、JSON string 出参,与 jni 完全一致(`react_agent.rs:130-159` 的 `native_invoke` 即 `JString` 入 `jstring` 出)。错误协议(`BaseError.to_dict()` → JSON)原样保留,arkts 侧统一 `JSON.parse` 判 `result_type`。

理由:JSON 过界是 jni/py 已验证的边界协议,arkts 侧 `JSON` 全局对象原生支持,零序列化适配成本。

### D4: 流式 stream —— `napi_threadsafe_function` 推 chunk 回主线程(最关键)

`stream(id, query, convId, onChunk)` 签名:`onChunk(type: string, payload: string)` ArkTS 函数。流程(对齐 jni `native_stream_cb`,`crates/openjiuwen-jni/src/react_agent.rs:222-294`):

1. `napi_create_threadsafe_function(env, onChunk, ..., CallJsCB, &tsfn)` 包成线程安全函数(对应 jni 的 `env.new_global_ref(callback)` + `JniStreamCallback::new`,但 tsfn 是跨线程安全句柄,无需 attach)。
2. tokio worker(`TOKIO_RUNTIME.spawn`)跑 `react_loop_stream`(`react_agent.rs:268-271`),它把 `OutputSchema` chunk 写进 session 的 mpsc channel。
3. drain `ReceiverStream<OutputSchema>`(`react_agent.rs:277-283`),每 chunk 经 `napi_call_threadsafe_function(tsfn, data, nonblocking)` 推回主线程。
4. 主线程 `CallJsCB` 构造 `{type, payload}` 两个 `napi_value`,`napi_call_function` 调 ArkTS `onChunk`。
5. worker 完成 + channel drain 完,`napi_release_threadsafe_function(tsfn, release)`(否则泄漏,鸿蒙对 native 模块生命周期管理严格)。

chunk 同样以 JSON string 过界(`json!({"type":..,"payload":..})`,对齐 `react_agent.rs:200-205`),arkts 侧 `JSON.parse(payload)`。

| jni 概念 | NAPI 对应 |
|---|---|
| `env.new_global_ref(callback)` | `napi_create_threadsafe_function`(tsfn 即跨线程句柄) |
| `JniStreamCallback.onChunk(t,p)` | `napi_call_threadsafe_function` → `CallJsCB` → `napi_call_function` 调 ArkTS 回调 |
| `JVM_RAW`+`attach_current_thread_permanently` | 不需要(tsfn 已跨线程安全) |

不选「pull 模式」(对齐 a2a spike 2 的 poll loop):ArkTS 无 async generator,pull 模式要 arkts 侧写 poll 循环,不地道;回调式一次 `stream(...)` 调用即用,符合 arkts 习惯。

### D5: 回调式工具 NapiCallbackTool —— tsfn 往返 + oneshot(反向等待)

`NapiCallbackTool` impl `openjiuwen_core::foundation::tool::Tool`,持 `napi_ref`(ArkTS 函数持久引用,对应 jni 的 `GlobalRef`,`jni_callback_tool.rs:18`)。`async fn invoke(&self, inputs) -> Result<Value, BaseError>`:

1. 构造 tsfn(或复用一个长期 tsfn),把 `inputs_json` 塞进 tsfn 的 data 槽。
2. 主线程 `CallJsCB` 调 ArkTS 函数拿返回 JSON,经 `tokio::sync::oneshot` channel 把结果送回 tokio future。
3. tokio future `await` oneshot。

对应 jni `JniCallbackTool::invoke`(`jni_callback_tool.rs:67-103`)用 `spawn_blocking` + `attach_current_thread_permanently`——OHOS 无 attach,必须走 tsfn 把「调 ArkTS 函数」抛回主线程执行。

**死锁风险(必修约束)**:tsfn 往返是「tokio future 等主线程执行」的反向等待。**禁止在持有 agent 的 tokio lock 时同步等回调**——否则若主线程此刻在等 agent 的某次同步返回(它正持 arkts 调用栈),形成跨线程环锁。对策:回调工具的 `invoke` 不得在 `agent.lock().await` 的临界区内 await;React 循环调用工具时工具执行应在锁外(对齐 jni `spawn_blocking` 规避思路,`jni_callback_tool.rs:74-80` 注释说明 block_in_place 会 pin 住 worker)。NAPI 侧需在 `napi_callback_tool.rs` 单独写好、测好,因它同时是 a2a/mcp 远程工具回调的基础。

### D6: OHOS 交叉编译 —— NDK clang + sysroot + rustflags

`aarch64-unknown-linux-ohos`(ARM64,32 位可选 `armv7-unknown-linux-ohos`)。`.cargo/config.toml`:
- `linker` = OHOS NDK clang(DevEco `sdk/default/openharmony/toolchains`)
- `ar` = NDK llvm-ar
- `rustflags = ["-C", "link-arg=--target=...", "-C", "link-arg=--sysroot=..."]`,sysroot 取 NDK `sysroot`
- `[target.aarch64-unknown-linux-ohos]` 段

rustc ohos target:需较新 toolchain(`rustup target add aarch64-unknown-linux-ohos`;若 stable 无,临时 nightly)。

crate 兼容性预检:`reqwest`(rustls)/`rusqlite`(bundled,需 NDK clang 编 C 源)/`libloading`(dlopen 在 OHOS 行为需确认)/`redis`/`axum`/`a2a-*` 大多能交叉,但逐项在 M1/M5 验证。第一版 `default-features=false` + `max_level_info` 做最小可用包,先 ReAct agent 跑通,再逐步放 a2a/redis。

产物:`.so` 重命名 `libjiuwenrust_napi.so`,按 OHOS native 模块约定入 hap `libs/arm64-v8a/`,配 `oh-package.json5` + `Index.ets` 导出。

### D7: 模块暴露面 —— 分期对齐 jni register 链

`JNI_OnLoad`(`lib.rs:79-103`)注册链逐个 port:NAPI `Init` 里 `napi_set_named_property` 暴露同名方法集。M1/M2 先 ReAct(对齐 `react_agent.rs:20-76` 的 10 个 NativeMethod),M4 再 Controller/Duplex(`controller_agent.rs`/`duplex_react_agent.rs`)、Model(`jni_model.rs`)、MCP(`jni_mcp.rs`)、A2A client(`jni_a2a.rs`)、SysOp(`jni_sysop.rs`)、ContextEngine(`jni_context_engine.rs`)、Runner(`jni_runner.rs`)。streaming remote agent / a2a server 可后置(M5+)。

## Risks / Trade-offs

- [ohos rust target 成熟度仍在演进,个别 std/path 行为可能差异] → M1 先用最小 crate 验证;遇到再补 `.cargo/config.toml` flags 或 nightly
- [`NapiCallbackTool` tsfn 往返死锁风险] → D5 明确约束:不在持 agent lock 临界区内 await 回调;`napi_callback_tool.rs` 单独单测
- [napi-rs 诱惑(未来若正式支持 ohos 可迁移省样板)] → 当前不等待;后续评估,不作为前置
- [交叉编译 crate 兼容性未知项(rusqlite bundled C 源 / libloading dlopen / redis)] → M1 最小包,M5 逐项验证;先 ReAct 跑通再放 a2a/redis
- [OHOS native 模块生命周期严格] → stream 必 `napi_release_threadsafe_function`;建议 `napi_add_env_cleanup_hook` 做清理
- [windows 主机交叉编译到 arm64-ohos 的工具链配置] → DevEco NDK 在 PATH(`C:/ProgramFiles/Huawei/DevEcoStudio/.../toolchains`),`.cargo/config.toml` 指向其 clang/sysroot;CI 可用 ohos ndk

## Migration Plan

1. **M1 工具链打通**:空 `.so` 交叉编译到 `aarch64-unknown-linux-ohos`,DevEco 里 `import` 能加载、能调一个 `add(a,b)`。最易卡,单独验证。
2. **M2 同步路径**:`openjiuwen-napi` 骨架 + registry + tokio runtime + `createReActAgent`/`configure`/`invoke`/`getCard`/`destroy` + JSON helper + 错误协议。对齐 `native_create`/`native_invoke`。
3. **M3 流式 + 回调工具**:`napi_threadsafe_function` 版 `stream(onChunk)` + `NapiCallbackTool`。核心创新点,单独写测试。
4. **M4 补面**:Controller/Duplex agent、Model、MCP、A2A client、SysOp、ContextEngine、Runner 逐个 port。
5. **M5 文档 + 兼容性收尾**:`docs/zh/2.开发指南/` 下加鸿蒙构建/集成页(呼应已有 Java/Rust 双版本文档树);rusqlite/libloading/redis 逐项交叉编译验证;最小包→逐步放 a2a/redis。
6. **回滚**:纯新增 crate,core/jni/py 不变;若 NAPI 侧出问题,移除 `crates/openjiuwen-napi` + workspace members 项即可,零影响其它绑定。

## Open Questions

- D5: `NapiCallbackTool` 是每工具一个 tsfn 还是共享一个长期 tsfn + dispatch?→ 倾向每工具一个 tsfn(生命周期清晰),M3 实施时定。
- D6: 32 位 `armv7-unknown-linux-ohos` 是否本期支持?→ 默认只做 arm64,M5 评估 32 位需求。
- M4: A2A server(`nativeServe` 等价)是否本期 port?→ 倾向后置(M5+),第一版聚焦单机 agent。
