# Java 版本

本节介绍通过 `agent-core-rust` 的 Java/JNI API 使用 Rust 后端基础能力。

- [接入大模型](接入大模型.md)：配置 Java 模型对象并进行非流式、流式和工具调用。
- [填充提示词模板](填充提示词模板.md)：在当前 Java API 下组织和填充提示词。
- [自定义工具](自定义工具.md)：定义 Java 本地函数工具，以及接入 MCP 工具。

Java 门面位于 `com.openjiuwen.core.*` 包中。模型请求、流式合并和已接入的 MCP 传输等核心行为通过 JNI 交由 Rust 执行，因此运行时必须能够加载与当前操作系统和架构匹配的原生库。

仓库当前 Maven 坐标为：

```xml
<dependency>
    <groupId>com.openjiuwen</groupId>
    <artifactId>agent-core-rust</artifactId>
    <version>0.1.12</version>
</dependency>
```

开发仓库内的版本可能继续演进，请以 `crates/openjiuwen-jni/pom.xml` 中的当前版本为准。自行构建时，应先构建 Rust JNI 动态库，再通过 Maven 打包或安装 Java artifact；打包完整的 jar 会在运行时自动提取并加载其中的原生库。
