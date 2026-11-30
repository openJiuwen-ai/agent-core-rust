# Java 版本

本节介绍通过 `agent-core-rust` Java/JNI 门面构建智能体。Java 对象负责 API 兼容和生命周期管理，模型循环、工具调用、任务路由以及 Duplex 原生流由 Rust 后端执行。

- [构建 ReActAgent](构建ReActAgent.md)：创建 Java ReActAgent，配置模型并注册 Java 工具。
- [构建 ControllerAgent](构建ControllerAgent.md)：组装 Controller、事件处理器和任务执行器。
- [构建 DuplexAgent](构建duplexAgent.md)：配置 `ReactRuntimeConfig`、双工 Controller 和会话流。

当前 Maven 坐标和 JNI 原生库要求请先阅读 [基础功能/Java 版本](../../基础功能/Java版本/Readme.md)。
