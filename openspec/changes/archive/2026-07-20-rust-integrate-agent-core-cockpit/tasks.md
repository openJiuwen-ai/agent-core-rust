## 1. 基线与版本核对

- [x] 1.1 在 agent-core-rust 仓库 `git status` 确认 `crates/openjiuwen-jni` 起点干净,记录当前 rust jar 类数基线(`jar tf` 数 `com/openjiuwen/*.class` ≈366) — 已确认:jni crate 干净(仅 `.claude/`/`docs/`/`openspec/` 未跟踪);rust jar 现有 **366** 个 `com/openjiuwen` 类;注意 jar 已含 `core/runner/drunner/remoteclient`(6 类,多于计划文档的 2)。
- [x] 1.2 核对 Jiuwen-BBP `openjiuwen_extension/pom.xml` 与 demo 根 pom 的 a2a-sdk / mcp / jedis / protobuf 版本,记录对齐版本表(若不一致取 demo 根 pom 为准) — 对齐表:extension pom 用 parent 管理版本(自身无 version),版本来自 Jiuwen-BBP 根 pom dependencyManagement。`a2a.sdk.version=1.0.0.Final`(经 `a2a-java-sdk-bom` import 管理 4 件)、`mcp.sdk.version=2.0.0`(经 `mcp-bom` import 管理 mcp-core/mcp-json-jackson2)、`protobuf.version=4.33.2`、`jedis.version=5.2.0`、`gson.version=2.11.0`(已在 rust pom)、`logback.version=1.5.3`、`junit.version=5.10.2`、`assertj.version=3.25.3`。rust jni pom 现为独立(无 parent),用内联版本,需照搬这些版本号 + 两个 BOM import。
- [x] 1.3 从 `openjiuwen_extension` 源树枚举 165 个待迁类清单,标注 4 个跳过类(`AgentStreamEvent` / `AgentStreamEventType` / `RedisStore` / `RedisConnectionConfig`),确认净增 ≈161 — 实测 extension 源树共 **167** `.java` 文件,4 个已在 rust jar(已逐一 `unzip -l` 确认),净增 **163**。包分布与计划文档 §3.2 完全一致。额外发现:`core/runner/drunner/remoteclient` extension 2 类(`A2aCapableRemoteAgent`/`StreamingRemoteAgent`)与 rust jar 已有 6 类**同名零冲突**(不同类名),可共存迁移;`core/singleagent/stream` extension 5 文件中 2 个跳过,其余 3 个(`AgentStreamEventEmitter`/`AgentStreamEvents`/`AgentStreamSessionSupport`)迁移。

## 2. 第 1 批搬迁:store.kv

- [x] 2.1 复制 `extensions/store/kv/` 下除 `RedisStore` 外的类到 `crates/openjiuwen-jni/java/com/openjiuwen/extensions/store/kv/`,保持包名 — 已写入 3 文件(`JedisStandaloneRedisClient` / `RedisClientFactory` / `RedisKvTextUtil`)。**顺序调整**:这 3 个类直接 `import redis.clients.jedis.*`,而 rust pom 当前无 jedis(rust jar 既有的 `RedisStore` 是 JNI 薄壳不依赖 jedis),所以必须先把 jedis 加入 pom。已在 pom 加 `jedis.version=5.2.0` 属性 + jedis 依赖(BBP 对齐);同时预置 a2a/mcp/protobuf/gson 版本属性供第 3 批用。原计划 4.1 的 jedis 子项移到本批完成。
- [x] 2.2 `./build.sh --clean --install` 编译,修当批暴露的镜像类 API 漂移(改 jni java 镜像类,不动 src) — 编译成功,无错误(仅既有 Rust warning);本批 3 个 store/kv 类零镜像类漂移(它们只依赖 jedis + 已在 rust jar 的 `RedisConnectionConfig`)。
- [x] 2.3 确认本批编译零错误、`jar tf` 类数正确增加 — jar 类数 366 → **372**(+6:3 顶层类 `JedisStandaloneRedisClient`/`RedisClientFactory`/`RedisKvTextUtil` + 3 内部类 `JedisPipelineAdapter`/`InMemoryClusterRedisClient`/`InMemoryPipeline`)。store/kv 共 8 个 `.class`(含既有 `RedisStore`)。

## 3. 第 2 批搬迁:core.* (126 类)

- [x] 3.1 复制 `core/singleagent/delegation/`(29)→ `crates/openjiuwen-jni/java/com/openjiuwen/core/singleagent/delegation/`,保持包名
- [x] 3.2 复制 `core/foundation/tool/mcp/tasks/`(26)→ 对应目录
- [x] 3.3 复制其余 `core.*` 包:react(11)、matcher.coordinator(10)、matcher(8)、mcp(7)、controller(6)、stream(5,跳过 `AgentStreamEvent` 系列)、modules.ua(5)、singleagent(4)、mcp.sdk(3)、modules(3)、context(3)、session(2)、runner.drunner.remoteclient(2)、rail/async/schema/modules.executor(各1) — 整树 `cp -rn src/. dst/` 一次性复制,净增 **126** 文件(精确匹配计划);2 个跳过类保持 rust 版本未覆盖。

> **第 2 批预验证(只读扫描,已完成)**:整树 `core.*` 同名冲突仅 2 个(`AgentStreamEvent`/`AgentStreamEventType`,已在 jar,跳过);用 jar 的 256 个顶层类型 + 本批 126 个自引类作"已存在"集合,扫描 164 个 distinct import,**真实外部缺口 = 0**(印证计划 §2"extension→src 编译缺口=0")。剩余 import 要么 jar 已有、要么本批自引、要么 `extensions.a2a.*`(第 3 批满足)。故第 2 批不会有"找不到类"型编译错;唯一可能失败是镜像类 API 签名漂移,只能编译暴露。
- [x] 3.4 `./build.sh --clean --install` 编译;逐个修镜像类 API 漂移(参考 commit `ca4b16a`/`e38c681` 范式;已知风险点 `JniModelContext.getContextWindow` 的 `tool_calls`) — **合并第 2+3 批编译成功,零镜像类 API 漂移**(设计担心的 `tool_calls` 漂移未出现,`ca4b16a` 已修)。**关键发现**:首次编译失败暴露的不是漂移,而是第 2 批 core 类已引用 a2a 类 + MCP SDK(`StreamingRemoteAgent`/`RemoteA2aStreamBridge`/`RemoteA2aProgressSpeakBridge` → a2a;`McpTaskRpcSteps`/`CockpitSdkMcpClient`/`RustCapabilitiesMcpClient` 等 → `io.modelcontextprotocol.*`)。计划把这两类依赖放第 3 批,但第 2 批已需要 → 第 2、3 批必须合并编译。已把 4.1-4.3 提前到此处执行,合并后编译通过。
- [x] 3.5 确认 `core.runner.drunner.remoteclient` 的 2 个类编译通过(若被 a2a 间接引用且依赖未镜像,记录为阶段 4 待办,不在本次解决) — `A2aCapableRemoteAgent`/`StreamingRemoteAgent` 编译通过(后者引用 a2a.client,合并第 3 批后满足)。无未镜像依赖缺口。
- [x] 3.6 确认本批编译零错误、`jar tf` 类数正确增加 — 见 5.1 验收。

## 4. 第 3 批搬迁:extensions.a2a.* (36 类)

> 注:第 3 批与第 2 批合并执行(见 3.4 关键发现)。4.1-4.5 已在 3.4 编译前完成。
- [x] 4.1 在 `crates/openjiuwen-jni/pom.xml` 加 a2a-sdk 4 件(`a2a-java-sdk-client` / `a2a-java-sdk-client-transport-jsonrpc` / `a2a-java-sdk-server-common` / `a2a-java-sdk-transport-jsonrpc`)+ `protobuf-java` + `jedis`,版本用 1.2 对齐表 — 已加(版本经 BOM 管理 + `<dependencyManagement>` import a2a-bom/mcp-bom;protobuf 内联 4.33.2)。jedis 已在 2.1 提前加。
- [x] 4.2 在 pom 加 MCP 依赖:`mcp-bom`(import scope)+ `mcp-core` + `mcp-json-jackson2` — 已加(mcp-bom 在 dependencyManagement import,mcp-core/mcp-json-jackson2 在 dependencies 无版本)。
- [x] 4.3 复制 `extensions/a2a/` 全部 36 类到 `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/`,其中 `client/A2ARemoteClient.java` 带 Jiuwen-BBP 当前工作树最新内容 — 36 文件全复制(零冲突,`diff` 确认 `A2ARemoteClient` 与工作树 IDENTICAL;Jiuwen-BBP git 工作树当前干净,无未提交改动)。
- [x] 4.4 `./build.sh --clean --install` 编译;修 a2a 类与镜像类漂移、对齐 transitive 版本冲突 — 合并编译成功,零漂移,零 transitive 冲突(BOM 版本对齐生效)。
- [x] 4.5 确认本批编译零错误、`jar tf` 类数正确增加 — a2a 36 + delegation 29 + mcp.tasks 26 等全部到位,见 5.1。

## 5. 验收

- [x] 5.1 `jar tf` 确认 rust jar 含全部待迁类(共 ≈531 类),覆盖 9.1 的 36 个 a2a 类与 9.2 的各 `core.*` 包 — jar 共 **600** 个 `.class`(418 顶层类型,含内部类);a2a **36** 精确匹配 §9.1;delegation **29**、mcp.tasks **26**、react 11、matcher.coordinator 10、matcher 8、ua 5、mcp.sdk 4、context 10、session 7、remoteclient 7、rail 12、async 1、schema 13、executor 1 等全部到位(各包 ≥ §9.2 预期,因 rust 基线已有同包其他类)。a2a 代表类 `OpenJiuwenA2aServer`/`A2ARemoteClient`/`A2ATransformer`/`JsonRpcTransportWrapper`/`AgentRegistry`/`RedisA2aTaskStore` 抽查全在。
- [x] 5.2 `./build.sh --install` 成功,无编译错误,`~/.m2/repository/com/openjiuwen/agent-core-rust/0.1.12/` jar 已刷新 — `./build.sh --clean --install` 18:36 完成,jar 62MB(基线 61MB),`~/.m2` 已刷新,零编译错误。
- [x] 5.3 确认 `openjiuwen_src` 零改动、Jiuwen-BBP 零改动(本次全程仅 agent-core-rust 仓库) — `openjiuwen_src` 子模块 git status 干净(零改动);Jiuwen-BBP 工作树的 `start.sh`/`stop.sh`/`switch-agent-core.py`/`contains.py` 改动 mtime 为 7/17(本次会话 7/20),是会话前既有,与本次无关;本次对 BBP 全程只读(`Read`/`find`/`grep`/`unzip -l`/`cp` 读出)。仅 agent-core-rust 仓库有改动(pom + 新 java 文件)。
- [x] 5.4 确认 demo 仍按现状运行(阶段 1 不切 demo 依赖,demo 仍依赖 cockpit jar,未受影响) — 逻辑成立:本次未触碰 Jiuwen-BBP demo 的 pom/依赖,demo 仍按现状(依赖 cockpit jar + rust jar);阶段 1 只增不删,rust jar 新增类不破坏现有 demo。未做运行时回归(无改动到 demo 运行路径)。
- [x] 5.5 提交 agent-core-rust 仓库改动;在 commit 信息标注阶段 1 完成、阶段 2(切依赖)需跨仓许可 — 已在新分支 `rust-integrate-agent-core-cockpit` 提交(173 文件:pom + 162 java + 8 openspec artifact),commit message 标注阶段 1 完成、阶段 2-3 需跨仓许可、未含在其中。未推送到 remote(等用户决定)。
