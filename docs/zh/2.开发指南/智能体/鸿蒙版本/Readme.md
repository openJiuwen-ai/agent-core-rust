# 鸿蒙版本

本节介绍在 HarmonyOS / OpenHarmony 应用中通过 `openjiuwen-napi` 原生模块（`libjiuwenrust_napi.so`）从 ArkTS 调用 `openjiuwen-core`：

- [构建 ReActAgent](构建ReActAgent.md)：从 import 原生模块、创建 ReActAgent、注册工具、同步 `invoke` 到流式 `stream` 与回调工具 `addCallbackTool` 的完整 ArkTS 示例。
- [构建 ControllerAgent](构建ControllerAgent.md)：事件队列、任务调度和内置 ReactTaskExecutor 的 ArkTS 用法。

原生模块以 `index.d.ts`（在 `crates/openjiuwen-napi/index.d.ts`）为类型契约；集成方式有二：直接放置 `.so`（见[集成与构建](../../基础功能/鸿蒙版本/集成与构建.md)）或依赖 SDK 分发包 `openjiuwen.har`（见[SDK 分发包使用](../../基础功能/鸿蒙版本/SDK分发包使用.md)）。`openjiuwen-napi` 是 NAPI 桥接层：ArkTS 与 Rust 之间以 JSON 字符串为边界协议（成功时返回序列化的对象，失败时返回 `{"code","message","result_type":"error"}`）。原生模块不依赖 napi-rs/napi-sys，手写 `extern "C"` FFI 链接 `libace_napi.z.so`。跨平台 Rust 调用与类型仍以 `openjiuwen-core` crate 为准；Rust 原生写法请参见 [Rust 原生版本](../Rust原生版本/Readme.md)，Java/JNI 对应写法参见 [Java 版本](../Java版本/Readme.md)。

> 限流提示：DuplexAgent 与 A2A **服务端**（`a2aServe`/`handleRequest` 等）本里程碑未提供鸿蒙绑定。A2A **客户端**（`a2aCreate`/`a2aSendMessage`/`a2aSendStreamingStart` 等）已可用，DuplexAgent 暂不在鸿蒙侧暴露。
