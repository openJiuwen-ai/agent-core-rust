# 智能体

本章按运行入口分为三个版本。三套文档分别介绍如何构建 ReActAgent、ControllerAgent 和 DuplexAgent：

- [Java 版本](Java版本/Readme.md)：使用 `agent-core-rust` 提供的 Java/JNI API。
- [Rust 原生版本](Rust原生版本/Readme.md)：直接使用 `openjiuwen-core` crate。
- [鸿蒙版本](鸿蒙版本/Readme.md)：在 HarmonyOS / OpenHarmony 应用里通过 `openjiuwen-napi` 原生模块从 ArkTS 调用 `openjiuwen-core`（DuplexAgent 与 A2A 服务端暂未提供鸿蒙绑定）。

请根据应用的语言入口选择对应目录；不要把一个版本的构造函数、异步模型或生命周期 API 直接复制到另一个版本。
