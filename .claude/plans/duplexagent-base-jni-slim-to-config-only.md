# 计划：jni duplexagent/base 只保留 DuplexControllerConfig.java,其余 4 个文件删除并同步改造 JVM 主类

## 背景

用户要求:`crates/openjiuwen-jni/java/com/openjiuwen/core/duplexagent/base/` 下只保留 `DuplexControllerConfig.java`(唯一对外接口),其余 java 文件删除;若不能删,则改调用方走 rust core 而非 JNI。

当前 base/ 下有 5 个文件:`DuplexControllerConfig.java`(保留)+ `DuplexControllerApi.java` / `DuplexHostAgent.java` / `DuplexControllerApiProxy.java` / `DuplexControllerConfigSupport.java`(待删)。

## 调查结论(已核实)

### 1. 四文件各自的消费者与性质

| 文件 | JVM 消费者 | JVM 侧真实调用 | rust core 对应 |
|---|---|---|---|
| `DuplexControllerApi.java`(接口) | `DuplexController`(implements) / `DuplexReActAgent.getDuplexController()`返回类型 / `DuplexAbilityManager`(legacy) | publish 方法在 rust-live 下 JVM **无调用方**;rust 内部直接 publish | `duplex_controller_api.rs`(完整 trait) |
| `DuplexHostAgent.java`(接口) | `DuplexReActAgent`(implements) / `DuplexAbilityManager` L624 dead 分支 | 实现类**唯一** = DuplexReActAgent,`instanceof DuplexHostAgent` 分支 dead code | `duplex_host_agent.rs`(完整 trait) |
| `DuplexControllerApiProxy.java` | `DuplexReActAgent` L83/L127/L505 | publish 无 JVM 调用方,整个 proxy 在 rust-live 下无用途 | *(无 rust 对应,* 是 jni 特有薄壳) |
| `DuplexControllerConfigSupport.java` | `DuplexReActAgent` L381 一处 | `isSessionSharedBufferLockEnabled(config)` — 单行 instanceof 判断 | `duplex_controller_config_support.rs`(10 方法对齐) |

### 2. 关键证据
- `DuplexController.java`(jni)是**空心**:所有 publish 方法 `refuseJavaPublish`(L100-105),只留 MatcherRegistry 壳;BBP 金标是实心(真正 publish 进 Java EventQueue)。rust-live 下 JVM publish 不触发。
- `DuplexAbilityManager.assembleToolKwargs`(L624-631)的 `instanceof DuplexHostAgent` 分支:JVM 实现类唯一,第一个 `instanceof DuplexReActAgent`(L615)已捕获 → dead code。
- `DuplexControllerApiProxy` 构造仅用于 `DuplexReActAgent.getDuplexController()` 返回,该返回的调用方只有 compose-assembler legacy 分支;rust 执行链 `executeTools` 不读 JVM 组装的 MCP kwarg。
- BBP 金标 `DuplexReActAgent.getDuplexController()` 返回 `controller`(具体 DuplexController,实心),**没有** proxy / hollow refuse / instanceof DuplexHostAgent 分支。jni 这些是薄壳层特有的。
- rust core `duplex_controller_api.rs` / `duplex_host_agent.rs` trait 完整,rust 主路径已用。

### 3. 结论:全部可删,无需保留 JNI wrapper

在 rust-live 默认(legacy fallback 关闭)下,这四个 JVM 类型无活跃消费者:接口 publish 不进 JVM、proxy 无调用、HostAgent instanceof dead、Support 可内联。

## 方案(按依赖序 6 步)

### 第 1 步:改 `DuplexReActAgent.java`(核心改造点)

a) 类声明去掉 `implements DuplexHostAgent`(L68 → `extends BaseAgent`)
b) `getDuplexController()`(L504-506):
   - 当前:`public DuplexControllerApi getDuplexController() { return duplexControllerApi; }`
   - 改为:返回具体 `DuplexController`(对齐 BBP 金标):
     `public DuplexController getDuplexController() { return controller; }`
   - 删除字段 `duplexControllerApi`(L83)与构造处 `new DuplexControllerApiProxy(...)`(L127)
   - 保留/调整 `getController()`(L499,已是 `public DuplexController getController()`)
c) `getInFlightSyntheticTaFormatter()`(L508-514)/`publishBackgroundCompletionAsAsyncSummary()`(L516-524):这两个是 DuplexRoleHostAgent 接口的方法,删除 `implements` 后仍保留为普通方法(无 @Override)。它们的调用方:
   - `getInFlightSyntheticTaFormatter` 被 `JniDuplexReActAgent.formatInFlightSyntheticTa` 通过 `instanceof DuplexReActAgent → rc.getInFlightSyntheticTaFormatter()` 直接调用(**不依赖接口**,返回 InFlightSyntheticTaFormatter 类型本身)
   - `publishBackgroundCompletionAsAsyncSummary` 无外部调用方 → 可删或保留
   - **保留**两者作为普通方法(对齐 BBP 金标,后续 rust 下拉会用)
d) `applySharedBufferLockFlag()`(L379-381):内联 `isSessionSharedBufferLockEnabled`
   ```java
   private void applySharedBufferLockFlag() {
       boolean lock = (config instanceof DuplexControllerConfig duplex)
               && duplex.isAllowParallelSessionQueries();
       contextEngine.setSharedBufferLockEnabled(lock);
   }
   ```
   替换 `DuplexControllerConfigSupport.isSessionSharedBufferLockEnabled(this.config)`
   (支持方法定义:parallel session queries = shared buffer lock,见 rust 对齐注释)

### 第 2 步:改 `DuplexController.java`

a) 类声明去掉 `implements DuplexControllerApi`(L31 → `extends Controller`)
b) 删除 3 个 publish 方法(L72-98)+ `refuseJavaPublish`(L100-105)——它们都是接口的方法且 rust-live 无调用
c) `init()` / MatcherRegistry 壳保留(Controller 基类逻辑仍需)

### 第 3 步:改 `DuplexAbilityManager.java`

a) 删除 `assembleToolKwargs` 里的 `instanceof DuplexHostAgent` 分支(L624-631)
b) 第一个分支(L615-623)`instanceof DuplexReActAgent` 里 `duplexAgent.getDuplexController()` 改调用 `duplexAgent.getController()`(返回 DuplexController,类型更具体)
   - 注意:Branch 现在把 `getDuplexController()`(proxy)放进 kwarg;改为 `getController()`(DuplexController)对齐 BBP(金标 DuplexAbilityManager 怎么放待确认,但 kwarg 消费方 rust 不读,改具体类型无行为影响)
c) import 清理:`DuplexControllerApi` / `DuplexHostAgent` / `base.*` 移除未用

### 第 4 步:删除 4 个文件 + 清理注释引用

删除:
- `base/DuplexControllerApi.java`
- `base/DuplexHostAgent.java`
- `base/DuplexControllerApiProxy.java`
- `base/DuplexControllerConfigSupport.java`

清理 javadoc 引用(无编译依赖但保持整洁):
- `async/api/McpAsyncTaskContracts.java` L15 — 提到 `DuplexControllerApi` 的注释改指 rust
- `JniDuplexReActAgent.java` L28/L309/L354 — 提到 `DuplexHostAgent` 的 javadoc(L28/L309 是 `{@code}`/`{@link}`,需确认是编译引用还是纯注释;均为注释,清理或保留均可)

### 第 5 步:编译验证

- `mvn clean compile`(验证 Java 无残留 import)
- `mvn test-compile`(验证测试目录无残留)
- `cargo build`(rust 侧未动,应仍过)

### 第 6 步:回归(demo 验证,用户跑)

- openjiuwen_demo 启动,验证 duplex invoke/stream 正常(陆家嘴打断链 + 多轮 navi)
- 确认 `registerCallback` 把 Java agent 传回 `ctx.agent` 后,rails 仍能通过 `ctx.getAgent()` 工作:
  - 之前 rails 能 `ctx.getAgent().getDuplexController()`(proxy),现改为 `getController()`(DuplexController,更具体)——**行为等价**(DuplexController 也有 getConfig/MatcherRegistry)
  - `getInFlightSyntheticTaFormatter` 仍直接可用

## 不做 / 延后

- **BBP 金标(`openjiuwen_extension/.../base/`)不动**:gold 是完整实心引擎,`DuplexControllerApi`/`DuplexHostAgent`/`DuplexControllerConfigSupport` 都是活面,是 jni 的镜像基准。只动 jni。
- **rust core 的 `duplex_controller_api.rs` / `duplex_host_agent.rs` trait 不动**:它们是 rust 主路径的活跃接口,不是 jni 残留。
- **`DuplexControllerConfigSupport` 的 rust 版(`duplex_controller_config_support.rs`)不动**:rust 主路径消费。
- **`JniDuplexReActAgent.java` / `JniControllerAgent.java` 等 JNI 类不动**(它们不 implements 待删接口,只调 `DuplexReActAgent` 的普通方法)。

## 验证清单

| # | 检查 | 通过标准 |
|---|---|---|
| 1 | `grep -rn "DuplexControllerApi\b\|DuplexHostAgent\b\|DuplexControllerApiProxy\|DuplexControllerConfigSupport" crates/openjiuwen-jni/java` | 仅剩 javadoc 注释可清理项,无 import/类型引用 |
| 2 | `mvn clean compile` | BUILD SUCCESS |
| 3 | `mvn test-compile` | BUILD SUCCESS |
| 4 | `cargo build` | 通过 |
| 5 | demo 回归 | duplex invoke/stream 正常;rails 经 ctx.agent.getController() 工作 |

## 风险与缓解

- **风险**:`getDuplexController()` 返回类型从接口改具体类,若 BBP gold 某处 bridge 依赖接口类型 → 需改。已确认 jni + BBP 里调用方就 DuplexAbilityManager 一处(legacy),改用 getController() 类型不变。
- **风险**:删除 proxy 后,若某条 rust-live 路径确实还经 JVM publish → 会断。已确认 rust core 直接 publish(background_delegation_event_publisher.rs / mcp_async_task_progress_event_publisher.rs),JVM proxy 无调用。若 demo 回归发现问题,回退方案:保留 proxy 类但让它直接调 JniDuplexReActAgent(仍是 JNI,但不需 DuplexControllerApi 接口)。
- **风险**:`registerRail` 写回 `ctx.agent = this`,rails 若 `instanceof DuplexHostAgent` → 编译依赖接口。已确认 JVM 侧 rails 无此类 instanceof(只剩 DuplexAbilityManager legacy 分支,已删)。

## 已确认决策

- 用户选定:**路径 A 直接删**(4 个文件 + 同步改 jni 主类),不保留 JNI wrapper。
- 采用证据:接口无 JVM 活跃消费者、rust core trait 完整、BBP 金标无此形态、legacy fallback 默认关。