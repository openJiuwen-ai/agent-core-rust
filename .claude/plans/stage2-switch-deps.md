# 阶段 2:demo 切依赖 cockpit → rust(Jiuwen-BBP 仓库)

## 范围与约束
- 改动仓库:**Jiuwen-BBP**(`/home/liwei/code/Jiuwen-BBP`),跨仓,需用户许可(已确认继续)。
- 阶段 1 已让 rust jar 含全部 165 个 extension 类(366→600 `.class`)。
- 不改 `openjiuwen_src`(API 契约源)。
- 不删除 `openjiuwen_extension` 模块(那是阶段 3)。
- 工作树已有未提交改动(`switch-agent-core.py` 已被升级到 11 pom + rust 排除 min 服务,`start.sh`/`stop.sh`/`contains.py` 也有改动)——**保留这些改动,在其基础上继续**,不覆盖。

## 核心矛盾(阶段 1 后浮现)
`switch-agent-core.py` 现状:rust 模式只切 `agent-core-java`→`agent-core-rust`(9 处)+ 只给**根 pom** 的 cockpit 依赖加 exclusion(挡 cockpit 传递的 src)。**不碰 8 个 service pom 里的 cockpit 依赖**。

→ rust 模式下:
1. **`core.*` 双包**:service pom 直接引 cockpit,cockpit 传递 src → `core.*` 在 classpath 两份。根 pom exclusion 只挡根 pom 那条,挡不住 service pom 直接引的。
2. **extension 双包**:rust jar 含 165 个 extension 类,cockpit jar 也含 → `OpenJiuwenA2aServer` 等在 classpath 两份,ClassLoader 行为不确定。

已验证:cockpit jar 在 `~/.m2`(7/20 11:31),含 236 类含 `OpenJiuwenA2aServer`;rust jar 也含 → 双包真实存在。

## 方案(策略 A,已选定):rust 模式删 service pom 的 cockpit 依赖

rust jar 已含全部 extension 类,service pom 不再需要 cockpit jar。改 `switch-agent-core.py` 增加一个函数 `toggle_cockpit_deps(to)`:

- **rust 模式**:删除 8 个 service pom 里的 `agent-core-java-cockpit` 依赖块(`<dependency>...cockpit...</dependency>` 整块移除)。
- **java 模式**:把删掉的块加回(可逆)。

### 8 个目标 pom 的两种形态
- **6 个 demo pom**(无 version,靠根 pom depMgmt):navi/system_agent_service/ui/carcontrol/agent_common/openjiuwen-a2a-spring-boot-starter。
- **2 个 cockpit_eval pom**(有 `<version>${openjiuwen.version}</version>`):navigation/system。

### 特殊处理:`openjiuwen-a2a-spring-boot-starter`
它**只引 cockpit 不引 src**(其他 7 个都引 src+cockpit,src 切 rust 后有 rust jar)。rust 模式删了 cockpit 后,starter 没有任何 agent-core。**解法**:rust 模式下给 starter 补一个 `agent-core-rust` 依赖块(取代被删的 cockpit 块);java 模式还原为 cockpit。

### 可逆性设计
不直接删文本,而是用标记注释包裹,便于 java 模式精确还原:
```xml
<!--rust-mode-off
<dependency>
  <groupId>com.openjiuwen</groupId>
  <artifactId>agent-core-java-cockpit</artifactId>
</dependency>
-->
<!--rust-mode-on
<dependency>
  <groupId>com.openjiuwen</groupId>
  <artifactId>agent-core-rust</artifactId>
</dependency>
-->
```
rust 模式:取消 cockpit 块注释 + 注释/替换为 rust 块;java 模式反之。**但注释包裹会被 maven 当注释忽略,所以 rust 模式实际是:删 cockpit 块 + 加 rust 块;java 模式反之**。用 Python 正则匹配整块增删,状态幂等(重复跑不重复加)。

> 更简洁的实现:rust 模式把 cockpit 依赖块的 `<artifactId>agent-core-java-cockpit</artifactId>` + 版本行替换成 rust,并加注释标记来源;但这会让 java 模式还原时认不准。**最终采用**:整块替换(cockpit 块 ⇄ rust 块),块边界用 `<dependency>`...`</dependency>` 正则匹配,状态检测看块内 artifactId。

## 具体改动

### 1. `switch-agent-core.py`
- 新增 `toggle_cockpit_deps(to)`:对 8 个 service pom,rust 模式把 cockpit 依赖块替换为 rust 依赖块(或对 starter 是替换;对其他 7 个是删除,因为它们已有 src→rust 的依赖块)。
  - **7 个 service**(navi/system/ui/carcontrol/agent_common + 2 cockpit_eval):rust 模式**删** cockpit 块(它们已有 `agent-core-rust` 块,够用)。
  - **starter**:rust 模式把 cockpit 块**替换**为 rust 块(它没有 src 依赖,需要补)。
- `do_switch(target)` 在 `switch_artifact` + `set_cockpit_exclusions` 之后调用 `toggle_cockpit_deps(to)`。
- 根 pom 的 `set_cockpit_exclusions` 逻辑**保留**(rust 模式根 pom 仍需 exclusion 挡 cockpit→src 传递,因为根 pom depMgmt 里 cockpit 还在)。
- 更新脚本顶部注释(9→11 pom 已改;再加"rust 模式删 service cockpit 依赖")。

### 2. 不改的文件
- 根 pom:`agent-core-java-cockpit` 的 depMgmt 条目保留(rust 模式靠 exclusion 挡;阶段 3 才删模块)。
- `openjiuwen_extension/pom.xml`:不动(阶段 3 处理)。
- `start.sh`/`stop.sh`:已有未提交改动,保留;`start.sh` 默认 java 模式不变。
- `test/tools/assertions/contains.py`:保留。

### 3. 验证
- 跑 `python3 switch-agent-core.py rust`:
  - 11 pom 切 `agent-core-rust`(src 那条)。
  - 根 pom 加 exclusion。
  - 8 service pom 删/换 cockpit 依赖(新增的 `toggle_cockpit_deps`)。
  - 自动 `mvn clean install -Dmaven.test.skip=true -pl !...min...`(rust 排 2 min)。
- 验收:`mvn install` 成功;`jar tf` 反查某个 service fat jar 不再含 cockpit 的 extension 类(无双包);`switch-agent-core.py java` 能切回(java 模式 cockpit 块还原)。
- demo 启动测试(可选,需 `start.sh`):至少一个 service 跑起来不报 ClassLoader 双包错。

## 风险
- **正则匹配 pom 块易碎**:8 个 pom 两种形态(有/无 version)。用 `<dependency>\s*...cockpit....*?</dependency>` DOTALL 匹配,先在 1 个 pom 试再批量。
- **starter 替换 vs 其他删除的区分**:starter 无 src 依赖,删了 cockpit 会缺 agent-core → 必须替换为 rust。用"该 pom 是否已有 agent-core-java/rust 依赖块"判断:有则删 cockpit,无则换为 rust。
- **可逆性**:java 模式必须能还原 cockpit 块。用"当前块内 artifactId 是 rust 还是 cockpit"幂等切换,不依赖文本标记注释。
- **未提交改动叠加**:BBP 工作树已有 `switch-agent-core.py` 等改动。本阶段在其上继续改,提交时一并提交(或单独 commit 标注阶段 2)。

## 不做(留给后续)
- 阶段 3:删 `openjiuwen_extension` 模块 + 根 pom 删 cockpit depMgmt + 更新文档/memory。
- 阶段 4:`JniA2aServer` 替代 a2a-sdk + remoteclient 镜像让 min 切 rust。
- min 服务(navi/system-min)切 rust:rust 模式仍排除它们(脚本已实现),阶段 4 解决。
