## Context

`agent-core-rust` 的 `crates/openjiuwen-jni` 既是 cargo crate(Rust 桥 + `.so`)又是 maven 项目(`sourceDirectory=java`),`./build.sh --install` 产出 `com.openjiuwen:agent-core-rust:0.1.12`。当前 rust jar 含 366 个类:332 个从 `openjiuwen_src` 镜像的 core API + 2 个已迁 extension 类(`RedisStore` / `RedisConnectionConfig`)+ JNI 桥类。

`agent-core-java-cockpit`(Jiuwen-BBP 的 `openjiuwen_extension` 模块)还有 **165 个待迁类**:126 个用 `com.openjiuwen.core.*` 包名(和 src 同包,属 split-package)、39 个用 `com.openjiuwen.extensions.*`,其中 36 个 a2a 类全基于 `a2a-java-sdk`。

已验证:extension 对 `com.openjiuwen.*` 的 186 个 import 无一落在 rust jar 未覆盖的 src 类上 —— 搬源码不需从 src 补类。约束:绝不改 `openjiuwen_src`(API 契约源);本次全程在 agent-core-rust 仓库内,不碰 Jiuwen-BBP(阶段 2-3 才改 BBP,需许可)。

## Goals / Non-Goals

**Goals:**
- rust jar 净增约 161 个 extension 类源码,保持原包名,与已镜像 core API 共存无冲突。
- rust jar 的 maven 依赖图扩展为含 a2a-java-sdk / mcp / jedis / protobuf,版本与 Jiuwen-BBP 对齐。
- 迁入类引用的镜像类若签名漂移,在 rust 仓库内修复镜像类,使 `./build.sh --clean --install` 编译零错误。
- 产物单一 jar 可被未来阶段 2 的 demo 直接依赖。

**Non-Goals:**
- 不改 demo 依赖(Jiuwen-BBP,阶段 2)。
- 不移除 `openjiuwen_extension` 模块(阶段 3)。
- 不实现 `JniA2aServer` / remoteclient 镜像(阶段 4)。
- 不改 `openjiuwen_src` 任何文件。
- 不动 Rust core `.so` 的实现逻辑(仅在镜像类签名漂移时改 Java 镜像类,不改 Rust 行为)。

## Decisions

### D1: 源码落点 = `crates/openjiuwen-jni/java/com/openjiuwen/{core,extensions}/`

**选择**:extension 类按原包名直落 jni crate 的 `java/` 源目录,与既有 332 个镜像 core 类同目录树共存。
**理由**:jni crate 已是 maven `sourceDirectory=java`,`./build.sh --install` 自动把它打进 jar;包名不变避免下游 import 改动;split-package 在单一 jar 内合法(同包不同类名,无撞车)。
**备选**:另起 maven 模块 `openjiuwen-jni-extension` 单独打 jar。否决:会产生两个含 `core.*` 的 jar,加剧 ClassLoader 双包风险,违背"单一 jar 取代"目标。

### D2: 搬迁批次顺序 = store.kv → core.* → extensions.a2a.*

**选择**:按依赖难度递增三批,每批 `./build.sh --clean --install` 编译一次。
- 第 1 批 `extensions.store.kv`(3 类,其中 `RedisStore` 已在,实际新增 2):jedis 依赖已就绪,热身。
- 第 2 批 `core.*` 126 类:只依赖已镜像的 core API,无新外部依赖,集中暴露镜像类 API 漂移。
- 第 3 批 `extensions.a2a.*` 36 类:需先在 pom 加 a2a-sdk 4 件 + protobuf,核对版本对齐。
**理由**:每批编译只暴露当批的漂移点,缩小排错半径;先做无新依赖的批次,把 pom 依赖扩张风险延后到第 3 批集中处理。
**备选**:一次性全搬再编译。否决:165 类 + 186 import 的漂移点会同时爆发,排错面过大。

### D3: 镜像类 API 漂移 = 改 rust 仓库镜像类,不改 src

**选择**:extension 类引用某镜像类签名与 src 不一致时,在 `crates/openjiuwen-jni/java/` 下改该镜像类使其与 src 契约对齐(已知风险点:`JniModelContext.getContextWindow` 的 `tool_calls` 丢失,见 [[rust-jnimodelcontext-tool-calls-dropped]],近期 commit `ca4b16a` 已修过一例)。
**理由**:约束禁止改 `openjiuwen_src`;镜像类本就是 src 的运行时镜像,对齐方向是镜像→src,不是 src→镜像。
**备选**:在迁入的 extension 类里写 adapter 绕过漂移。否决:污染迁入源码、留下隐性不一致,且 extension 原样搬是阶段 1 的前提。

### D4: pom 依赖版本以 Jiuwen-BBP 为准

**选择**:a2a-sdk / mcp / jedis / protobuf 版本从 `openjiuwen_extension/pom.xml` 与 Jiuwen-BBP demo 根 pom 取,取较高/对齐值,rust jni pom 照抄。
**理由**:阶段 2 demo 切到 rust jar 时 transitive 必须与 demo 根 pom 一致,否则冲突;现在对齐省一次返工。
**备选**:rust pom 用最新版。否决:与 demo 根 pom 不一致 → 阶段 2 切换时 transitive 冲突。

### D5: 跳过已在 rust jar 的 4 个类

**选择**:`AgentStreamEvent` / `AgentStreamEventType` / `RedisStore` / `RedisConnectionConfig` 不搬(已在),其余 165 - 4 = 161 净增。
**理由**:`AgentStreamEvent` 系列上次加 `displayStyle` 时已同步到 rust jar(commit `e38c681`),搬会重复定义同包同类名导致编译错;`RedisStore`/`RedisConnectionConfig` 同理。
**备选**:搬过来覆盖。否决:同包同类重复定义编译失败。

## Risks / Trade-offs

- **[迁移期 `core.*` 双包]** → 本次不触发(demo 仍依赖 cockpit,但阶段 1 不切 demo 依赖);阶段 1→2 必须原子切换(rebuild rust jar + 切 demo 依赖同一次完成)。本次在 design 标注,留作阶段 2 的硬约束。
- **[镜像类 API 漂移量未知]** → 126 个 `core.*` 类引用面广,可能暴露多处签名漂移。缓解:分批编译(见 D2),每批暴露的漂移当批修完再进下一批;参考近期 commit `ca4b16a`/`e38c681` 的修法范式。
- **[a2a-sdk / mcp transitive 版本冲突]** → 缓解:搬迁前先 `grep` extension pom 与 demo 根 pom 的版本号核对(见 D4);不一致先在 rust pom 对齐。
- **[rust jar 体积膨胀]** → 366 → ≈531 类 + transitive,debug `.so` 已 230MB,jar 61MB。可接受(阶段 1 不优化体积);后续若需瘦身再考虑 provided scope。
- **[a2a server 无 rust 实现]** → 36 个 a2a 类搬过去仍依赖 `a2a-java-sdk`(server 侧 rust 未做)。阶段 1 接受这个依赖,阶段 4 再用 `JniA2aServer` 替代。非本次风险。
- **[A2ARemoteClient 未提交改动]** → extension 源里 `extensions/a2a/client/A2ARemoteClient.java` 在 Jiuwen-BBP 有未提交改动,搬迁带最新内容,避免迁入旧版本。缓解:搬迁时 `cp` 当前工作树版本而非某个 commit。

## Migration Plan

本次(agent-core-rust 仓库内):
1. 备份现状:`git status` 确认 jni crate 干净起点。
2. 三批搬迁 + 编译(D2 顺序),每批 `./build.sh --clean --install`,修当批镜像类漂移(D3)。
3. 验收:`jar tf` 数类 ≈531;`mvn install` 成功;demo 仍按现状跑(未受影响)。
4. 提交:agent-core-rust 仓库 commit,不动 Jiuwen-BBP。

**回滚**:本次纯增量(加文件 + 改 pom),回滚 = `git checkout` 撤销 jni java 目录与 pom 改动,不涉及数据/外部状态。

**阶段 1→2 切换(后续,需许可)**:rust jar rebuild 与 demo 依赖切换必须同一次完成,避免 `core.*` 双包。

## Open Questions

- a2a-sdk / mcp 在 Jiuwen-BBP demo 根 pom 与 extension pom 的版本是否已经一致?搬迁第 3 批前需先核对(不核对则第 3 批可能编译/打包失败)。阶段 1 开始时第 0 步处理。
- `core.runner.drunner.remoteclient` 的 2 个类(`MqRemoteClient` 等 java 专属 API)搬入 rust jar 后,是否会被 a2a 类间接引用?若被引用则需确认其依赖是否在 rust jar 已镜像;否则第 2 批可能编译失败。计划文档标注这 2 类是"java 专属 min 服务依赖",阶段 1-3 不解决 min,但源码仍要搬(保持类集完整)。需在 tasks 里验证编译通过。
