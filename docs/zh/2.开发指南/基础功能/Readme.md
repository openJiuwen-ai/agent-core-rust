# 基础功能

本章按调用方式分为三个版本。三套文档覆盖相同的基础主题，但接口、依赖和运行方式不同，请根据项目使用的语言入口选择：

- [Java 版本](Java版本/Readme.md)：通过 `agent-core-rust` 提供的 Java/JNI API 使用 Rust 后端能力。
- [Rust 原生版本](Rust原生版本/Readme.md)：直接依赖 `openjiuwen-core` crate。
- [鸿蒙版本](鸿蒙版本/Readme.md)：在 HarmonyOS / OpenHarmony 应用里集成 `openjiuwen-napi` 原生模块（交叉编译、HAP 打包、ArkTS import 与 JSON 边界协议）。

Java 版本与 Rust 原生版本均包含接入大模型、填充提示词模板和自定义工具三部分。Rust 原生版本另有 [记忆](Rust原生版本/记忆.md)。鸿蒙版本聚焦原生模块的集成与构建，智能体层的 ArkTS 用法见 [智能体 / 鸿蒙版本](../智能体/鸿蒙版本/Readme.md)。

如果模型由本地推理引擎、厂商 SDK 或用户函数提供，请参见 [定制模型接入](定制模型接入.md)。该文档说明通用 Rust SPI、ArkTS/N-API 协议、最小示例及 C/C++ 适配边界。
