# docs/api 维护工具

`docs/api/` 是一套手写的接口文档（`index.html` 渲染器 + `data/*.js` 数据文件，238 条目）。
每条条目都带一个 `path: '源码文件:行号'` 坐标，指向它的实现位置。

**问题**：核心 crate 每次大重构（目录改名、文件搬迁、符号拆解）之后，这些坐标就会失效。
已经发生过三波（`foundation/` 拆解、`extension/a2a` 上提、`session` 术语面下沉……），
累计导致 422 处坐标里 239 处需要修正、115 处行号漂移。

**本目录的工具**：把"重构后重新对齐文档"从一次性手工分析，变成可重复执行的流程。

## 用法

```bash
# 1. 看看这次重构冲坏了什么（不改文件）
node docs/api/tools/relocate.mjs

# 2. 确认报告无误后落盘
node docs/api/tools/relocate.mjs --write

# 3. 校验
node docs/api/tools/check.mjs
```

典型场景是**拉取上游后**：

```bash
git fetch origin && git merge --ff-only origin/main
node docs/api/tools/relocate.mjs          # 看漂了多少
node docs/api/tools/relocate.mjs --write
node docs/api/tools/check.mjs
```

## 工具

| 文件 | 作用 |
|---|---|
| `lib.mjs` | 共享逻辑：重构映射规则、符号抽取与定位、条目加载、坐标解析 |
| `relocate.mjs` | 重定位。默认 dry-run，`--write` 落盘 |
| `check.mjs` | 自查：结构不变量 + 坐标有效性 + 旧前缀残留 + 语法 |
| `check-java-map.mjs` | `demo.js` 的逐行 Java 映射与 Jiuwen-BBP 报告的对照 |
| `gen-public-api.mjs` | 由对外全量 API 表生成 `../public-api.html`（按模块可折叠的类型清单） |

### gen-public-api.mjs

```bash
node docs/api/tools/gen-public-api.mjs [表路径] [输出路径]
```

读《jiuwen-core-对外全量API表.md》，抽出其中的**类型类**（结构体 / trait / 枚举 /
类型别名 / 外部再导出 / 别名再导出），按顶层模块分组渲染成可折叠的单页 HTML
（带路径过滤、全部展开/折叠）。函数与常量不入页，计数在页头注明。

输出默认写到 `docs/api/public-api.html`。表的默认路径是作者机器上的
`/home/caoxiya/code/Jiuwen-BBP/reports/…`，换机器时用第一个参数传新路径。
Java 树与锚点 CSV 从**表所在目录的同级**推导（`Jiuwen-BBP/openjiuwen_src`、
`openjiuwen_extension`、`reports/41-data-types-java-jni-core-paths.csv`），
缺了就跳过 Java 列。

> 与 `check.mjs --table` 同源：两者都依赖这张表，但用途不同——`check` 是
> **校验**（文档里的 use 路径是否可达），本生成器是**展示**（对外面到底有什么）。

#### Java 对应类列的可信度分档

配对靠"简单类名"——Rust 与 Java 的类名高度一致，但**同名不等于同物**，所以分了四档：

| 档 | 含义 | 页面标记 |
|---|---|---|
| M | 人工读代码确认，见 `java-map-overrides.tsv` | `✓`（悬停看依据） |
| A | 出自《41-data-types-java-jni-core-paths.csv》三方对照表，人工核过 | 无 |
| B | Java 两棵树里该类名唯一，且没有别的 Rust 类型来争 | 无 |
| C | 多候选或同名争用，按包路径亲和度选定 | `≈`（悬停看候选） |
| D | 多候选且无法确定 | `?`（悬停看候选） |
| — | 两棵 Java 树里没有同名类 | — |

#### 两列 Java 对应：类型级 vs 模块级

页面有两列 Java 对应，别混：

- **Java 对应类**（类型级）——同一个类型在两个语言里的名字。判据是"简单类名"，
  所以同名不等于同物，才有上面那套分档。
- **所属模块的 Java 类**（模块级）——Rust 常把 Java 某个类的静态方法拆成
  "模块自由函数 + 辅助类型"，于是 Rust 的**模块**对应 Java 的**类**。
  如 `duplexagent::remote_a2a_stream_bridge` 整模块 ↔ `RemoteA2aStreamBridge` 类。

模块级的判据比类型级严：模块末段转 Pascal 后要是某个 Java 类名，**且 Java 包的其余段
还要能与 Rust 模块路径相互印证**——不然 `memory::graph` 会靠类名自证成 `core.graph.Graph`。
两列指向同一个类时，模块列不重复显示。

#### 关于配不上 Java 的那些条目

页面上不再出现裸 `—`——配不上的都给了**原因**（紫色虚下划线，悬停看完整说明）。
原因全部由可观测信号推导，不做主观判断：

| 页面标签 | 判据 | 数量 |
|---|---|---:|
| `数据类·N字段` | 结构体且字段 ≥3 | 79 |
| `薄包装·N字段` | 结构体且字段 ≤2（只持句柄的适配器） | 51 |
| `枚举` / `trait` | API 表的类型列 | 46 / 41 |
| `结构体` | 无字段或元组结构体，无数据可比 | 17 |
| `别名` | 类型别名 / 函数指针——Java 无此构造 | 16 |
| `外部` | 外部再导出，定义在外部 crate（多为 A2A SDK），对应在 `org.a2aproject.sdk.*` | 18 |

字段数先在该类型自己的文件里找定义，找不到再全仓找（`type` 常在本文件只是 re-export）。
模块在 Java 侧**整体**无对应时，说明里会追加这一条。

> 抽样深查（10 个）+ 三轮批量筛（字段集比对 / 包路径亲和 / 修饰前缀规律）后的结论是：
> **这些绝大多数确实没有 jiuwen 侧的 Java 对应**。三轮筛法加起来只新确认了 1 条
> （`RustA2aExecutor` ↔ `OpenJiuwenA2aAgentExecutor`）。薄包装类型是主因之一——
> `Logger` 只有 1 个字段 `target`、`PersistenceAgentStorage` 只有 `kv`，
> 字段比对这类方法对它们天然无效。

> **一条踩过的坑**：`外部再导出` 类型不能按名字配 jiuwen 类。`a2a::server::Task` 是
> A2A 协议类型，与 `core.common.task_manager.Task` 毫无关系；同理 `Part`、`Message`、
> `AgentCard`。代码里已加规则——**外部再导出类型只有当 Java 包路径也印证时才保留配对**。

#### `java-map-overrides.tsv` —— 人工确认表

同名启发式配不出来的（Rust 侧改过名、Java 侧是嵌套类型等），在这个 TSV 里显式钉死：

```
Rust路径 <TAB> Java全限定名 <TAB> 依据
```

优先级最高——同名启发式再合理也盖不过人工判断。**只在"读过 Java 类的声明与注释、
确认是同一个东西"时才加**，依据要写清楚。当前 20 条，覆盖三类情形：

1. **仅大小写/缩写差别**：`KvStorePipeline` ↔ `KVStorePipeline`、`A2aRemoteClient` ↔ `A2ARemoteClient`
2. **Rust 侧改过名**：`InFlightPlaceholderFormatter` ↔ `InFlightSyntheticTaFormatter`
   （判据：Rust 文件名 `in_flight_synthetic_ta_formatter.rs` 保留了 Java 原名）
3. **Java 当前版是嵌套类型**：`CancelTaFormatter` ↔ `GatedToolBargeCancelSupport.CancelTaFormatter`
   （判据：Java 旧的独立类已标 `@Deprecated` 并指向该嵌套接口）

两个必须当心的点，代码里都处理了：

1. **同名多 Rust 类型争用**：Java 常只有一个 `X`，而 Rust 侧 `X` 可能是好几个不同类型
   （`AgentCard` 在 `session`/`agents`/`a2a` 各有一份）。这类只给亲和度最高的一条，
   其余标 `≈`。
2. **CSV 锚点的 RustCore 列是重构前的路径**（`single_agent/agent_card.rs`），
   不能见名就给全部同名行——要按路径亲和度落到最匹配的那一条；并列则**放弃锚点**
   退回普通匹配（宁可标不确定，也不给错锚点）。

### relocate.mjs

对每条 `path` 做三件事：

1. **换文件路径** —— 按 `lib.mjs` 里的 `RULES` 把那几波重构的旧前缀映射到新位置
2. **重锚行号** —— 从条目自身的 `name` 字段抽出标识符，在新文件里找它的声明行
   （`fn <名>` → `struct|enum|trait|type <名>` → `const|static <名>`，带 `impl` 归属校验）
3. **跨文件兜底** —— 目标文件里找不到时，全仓找该符号唯一的 `pub` 声明。这条覆盖两种情形：
   - 目标文件里只是 `pub use` 再导出，真定义在别处（如 `WorkflowChunk`）
   - 代码整体搬到了另一个文件（如 `RedisBackend` → `store/kv/real_redis_backend.rs`）

选项：

```
--write          落盘（默认只出报告）
--only=mcp.js    只处理一个数据文件
--report=<path>  报告路径（默认 /tmp/jiuwen-docs-relocate.tsv）
```

### check.mjs

```
node docs/api/tools/check.mjs                          # 完整自查
node docs/api/tools/check.mjs --snapshot=/tmp/a.json   # 存基线
node docs/api/tools/check.mjs --against=/tmp/a.json    # 与基线比对
node docs/api/tools/check.mjs --table=<对外全量API表.md>  # 加校验 use 路径可达性
```

`--against` 会校验核心不变量：**除 `path` 外内容逐字节未变**（sha256 比对）。
一次重定位只应改 `path` 值，不该碰 `summary`/`detail`/`methods` 等任何字段——
这条能一次性证明没改坏散文。

`--table` 用的是 `Jiuwen-BBP/reports/jiuwen-core-对外全量API表.md`（外部文件，故可选）。
它校验 `code` 示例里的 `use openjiuwen_core::<路径>` 是否真的**对外可达**。

> **为什么需要它**：文件存在 ≠ 对外可达。门面收窄（C01–C16）把大量子模块降成
> `pub(crate)`——目录还在、`check` 的坐标校验会过，但外部 crate 已经 `use` 不到了。
> 判据：引用要么在表内，要么**是表内某条目的前缀**（说明它是个包含公开条目的模块）。
>
> 实例：`lib.rs` 里 `mod single_agent;` 已私有，`pub mod agents;` 才是门面。
> 该实例的 25 处 `openjiuwen_core::single_agent::*` 已在《agent 基础能力抽取》C08
> 改指 `agents::*`；同批还订正了源码锚点（`agent_base/` / `react_agent/`）。

### check-java-map.mjs

`demo.js` 的「Java BBP 对应接口」列按 `Jiuwen-BBP/reports/demo-java-kernel-imports_*.html`
建立。报告重新生成后需要重新对照：

```
node docs/api/tools/check-java-map.mjs [报告html路径]
```

它核对三件事：带映射的行的 FQCN 是否仍在报告类清单里、`javaLinks` 指向的小节是否就是该类所在小节、
标 `—` 的行是否其实已有 Java 对应。

> **坑**：报告 HTML 里有个别行漏了 `<tr>` 标签。必须用 `<td class="path">` 作行标记抽类清单，
> 用 `<tr>` 会少数几个类（曾因此把 76 个类数成 74 个）。

## 数据模型约定

- `path` 字段**纯文本渲染**（`index.html` 里的 `esc(api.path)`），不是链接。改写它不会造成链接失效。
- `path` 有三类取值，校验口径不同：
  | 类型 | 形态 | 处理 |
  |---|---|---|
  | 真坐标 | 以 `crates/core/src/` 开头 | 必须文件存在、行号在范围内 |
  | 白名单 | 三方 crate / Java 侧 / `jiuwen-va/` | 原样保留 |
  | 描述性文本 | `AsyncMcpTool → … → DuplexController` 这类说明 | 原样保留 |
- 坐标还可能是多行引用 `file.rs:71/90/91` 或目录 `some/dir/`，`parseCoord()` 统一处理。
- `link:` / `typeLinks:` 等字段的**值**必须是另一条目的 `id`；`*Links` 映射的**键**是显示文字。

## 已知局限

- **`jiuwen-a2x` 子模块不参与映射**。里面有一份 a2a/mcp 的旧快照副本，已与 core 分叉且引用
  已删除的路径。`lib.mjs` 的索引构建会跳过它，文档坐标一律指向 core 内部。
- **`relocate` 修不了"概念型条目"**。有些 `defs` 的 `name` 是中文机制描述（"默认配置"、
  "窗口处理顺序"），没有可锚的符号。这类会被列进报告的「需人工处理」桶：
  文件路径已修正，但行号保留原值、未经核实。
- **`RULES` 需要随重构更新**。它记录的是历史映射。新的重构发生后，先确认代码确实又搬家了，
  再把新规则加进 `lib.mjs`（文件级例外要排在目录级规则之前）。
- 这些工具**不是生成器**：不新增/删除条目，也不改任何非 `path` 字段。

## 修改 `RULES` 时注意

- 顺序敏感：例外必须排在通用规则前面，否则会被前缀规则吃掉。
- 不要把 `context_engine` 当成纯旧目录名——它同时是**插件 slot 类别名**
  （`.openjiuwen.json` 里的 `"context_engine": "jiuwen"`、代码里的 `load_slots`）。
  只有形如 `crates/.../context_engine/...` 的才是旧路径。
- `foundation/prompt/template.rs` 映射到 `models/prompt_template.rs`，
  **不是** `models/prompt.rs`（那是后来 Python `foundation/prompt/` 的全量移植，是另一份东西）。
