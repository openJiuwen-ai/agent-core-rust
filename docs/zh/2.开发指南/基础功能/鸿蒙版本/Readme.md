# 鸿蒙版本

本节介绍在 HarmonyOS / OpenHarmony 应用中集成 `openjiuwen-napi` 原生模块的基础流程：

- [集成与构建](集成与构建.md)：交叉编译 `.so`、放置到 DevEco 模块、HAP 打包与签名、ArkTS import 与 JSON 边界协议约定（示例工程方式）。
- [SDK 分发包使用](SDK分发包使用.md)：以 `openjiuwen.har` 形式把 SDK 分发给 app 开发者——声明依赖、`ohpm install`、`import * as jiuwen from 'openjiuwen'`，以及 SDK 方如何 `dist.ps1` 产出 .har。

原生模块是 ArkTS 与 Rust 之间的薄桥：ArkTS 侧只负责构造入参 JSON 字符串、解析返回的 JSON 字符串；Rust 侧负责核心逻辑。Rust 原生接口的写法请参见 [Rust 原生版本](../Rust原生版本/Readme.md)，Java/JNI 对应写法参见 [Java 版本](../Java版本/Readme.md)。
