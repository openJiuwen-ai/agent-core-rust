## Why

`agent-core-rust` 的目标是成为单一取代 `agent-core-java` + `agent-core-java-cockpit`(extension) 的 jar。目前 rust jar 已镜像 332 个 core API 类并含 2 个 extension 类(`RedisStore` / `RedisConnectionConfig`),但 `agent-core-java-cockpit` 模块里还有 **165 个待迁类**(126 个 `core.*` + 39 个 `extensions.*`)留在 Jiuwen-BBP 仓库,demo 仍需同时依赖 cockpit jar + rust jar,导致 `core.*` split-package 双包风险、改 extension 后忘 rebuild 跑旧 jar(见 [[cockpit-jar-stale-a2a-failure]])。

可行性已验证:extension 对 `com.openjiuwen.*` 的 186 个 import **没有一个落在 rust jar 未覆盖的 src 类上**,把 extension 源码 + 外部依赖搬进 rust jar 编译依赖零阻塞。现在做是因为 rust 模式 demo 全链路已通(阶段 0 基线),是搬迁(阶段 1)的时机,且阶段 1 全程在 agent-core-rust 仓库内,不需跨仓许可。

## What Changes

- **迁入 165 个 extension 类源码** 到 `crates/openjiuwen-jni/java/com/openjiuwen/{core,extensions}/`,保持包名。跳过已在 rust jar 的 4 个(`AgentStreamEvent` / `AgentStreamEventType` / `RedisStore` / `RedisConnectionConfig`)。实际净增约 161 个类。
- **jni pom 扩充外部依赖**:新增 `a2a-java-sdk`(4 个 artifact)+ `protobuf-java` + `jedis` + `mcp-bom`(import)/`mcp-core`/`mcp-json-jackson2`,版本与 Jiuwen-BBP 的 extension pom 及 demo 根 pom 对齐。
- **镜像类 API 漂移修复**:extension 类引用的 rust jar 镜像类签名若与 src 不一致(已知风险点如 `tool_calls` 丢失,见 [[rust-jnimodelcontext-tool-calls-dropped]]),逐个在 rust 仓库改镜像类使其编译通过。
- rust jar 由"轻 jar"(366 类 + .so)变为"重 jar"(≈531 类 + .so + a2a/mcp/jedis transitive)。
- `./build.sh --clean --install` 验证编译通过、`jar tf` 确认类数。

**非目标(本次不做,需跨仓许可,列为后续阶段)**:
- 阶段 2 切依赖:demo pom 从 cockpit → rust、`switch-agent-core.py` 简化(改 Jiuwen-BBP)。
- 阶段 3 清理:移除 `openjiuwen_extension` 模块、更新文档与 memory(改 Jiuwen-BBP)。
- 阶段 4 rust 化:`JniA2aServer` 替代 a2a-java-sdk、补 remoteclient 镜像让 min 服务切 rust(改两个仓库)。
- 不修改 `openjiuwen_src`(API 契约源,绝不改);src 保留,rust jar 继续按镜像机制同步其 API。

## Capabilities

### New Capabilities

- `extension-class-migration`: 把 `agent-core-java-cockpit` 的 165 个待迁类源码并入 `crates/openjiuwen-jni/java`,与已镜像的 core API 共存,产出单一 rust jar。
- `jni-pom-dependency-expansion`: rust jar 的 maven pom 从极简依赖扩展为含 a2a-java-sdk / mcp / jedis / protobuf 的完整依赖,版本与 Jiuwen-BBP 对齐。
- `mirror-class-api-alignment`: 镜像类签名与 `openjiuwen_src` 契约源对齐,使迁入的 extension 类能编译通过(修复 API 漂移如 `tool_calls`)。

### Modified Capabilities

(无 —— `openspec/specs/` 当前为空,本次为全新能力。)

## Impact

- **代码**:`crates/openjiuwen-jni/java/com/openjiuwen/{core,extensions}/` 新增约 161 个 `.java` 文件;`crates/openjiuwen-jni/pom.xml` 依赖块扩充;可能改动 `crates/openjiuwen-jni/java/` 下既有镜像类的签名(修 API 漂移)。
- **构建产物**:`agent-core-rust:0.1.12` jar 由 366 类增至 ≈531 类,体积变大,新增 a2a/mcp/jedis transitive 依赖。`./build.sh --clean --install` 仍是产出途径。
- **API/契约**:对外 Java API 扩展(原只在 cockpit jar 的类现在 rust jar 也有),包名不变(`com.openjiuwen.core.*` / `com.openjiuwen.extensions.*`),无破坏性签名变更。
- **依赖**:rust jar 的 maven 依赖图扩张,需核对 a2a-sdk / mcp 版本与 Jiuwen-BBP demo 根 pom 一致,避免 transitive 冲突。
- **运行时**:demo 在阶段 1 完成后仍按现状运行(demo 还依赖 cockpit jar,未受影响),阶段 1→2 切换前 `core.*` 双包风险仅存在于"同时依赖 cockpit + rust 且类名撞车"场景,本次不触发(类名不重叠,唯一历史重叠 `AgentStreamEvent` 已同步)。
- **不改**:`openjiuwen_src`、Jiuwen-BBP 任何文件、rust core `.so` 的 Rust 实现逻辑。
