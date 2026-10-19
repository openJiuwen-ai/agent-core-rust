---
name: java-rust-file-review
description: >-
  Review one Java class from Jiuwen-BBP openjiuwen_extension for Rust migration:
  decide necessary vs droppable, map to openjiuwen-core Rust and openjiuwen-jni
  (Java thin-shell / JNI bridge), judge whether JNI belongs or should sink to
  core, then write findings into 代码梳理/review-extension-*.html with anchor
  jump links. Use when the user asks to 逐文件理解/梳理 Review A/B/C, map a Java
  duplexagent class to Rust, audit JNI placement, or update review-extension HTML.
---

# Java → Rust 逐文件梳理（Review A/B/C）

面向 **先理解、后翻译**：每次只处理 **一个** Java 文件，结论写回对应 `代码梳理/review-extension-*.html`。

**卡片第一要务是讲清「这个类干什么」**，映射/徽章是第二层；禁止只堆路径和 badge。

## 仓库与路径

| 角色 | 路径 |
|------|------|
| Java 真相源（BBP） | `Jiuwen-BBP/openjiuwen_extension/src/main/java/com/openjiuwen/` |
| Review HTML | `jiuwen-core/代码梳理/review-extension-{a\|b\|c}.html` |
| Rust 核心 | `jiuwen-core/crates/core/src/` |
| Java 薄壳 | `jiuwen-core/crates/bindings/jni/java/com/openjiuwen/` |
| JNI 桥（Rust） | `jiuwen-core/crates/bindings/jni/src/` |
| JNI 门脸（Java） | `jiuwen-core/crates/bindings/jni/java/com/openjiuwen/jni/` |

该工作流依赖 BBP 源仓、`learn/` 对照资料和 `代码梳理/` HTML 输出区；这些属于外部工作区输入，不在本仓库内。使用前需确认它们的实际路径，不能假定都位于 `jiuwen-core/` 下。

背景对照：`learn/目录结构对照-agent-core-rust与九问BBP.md`、`learn/迁移现状与上手指南.md`。

### Review 分工

| HTML | 范围 |
|------|------|
| `review-extension-a.html` | duplexagent 根 + react/ + scheduler/ + stream/ + ua/ + base/ |
| `review-extension-b.html` | async/ + delegation/ + matcher/ + schema/ |
| `review-extension-c.html` | 其余 extension 包（按该 HTML 清单） |

## 状态徽章词典（必读）

完整说明见 [status-glossary.md](status-glossary.md)。写表/卡片时只能用下列取值。

### 必要（表列「必要」）

| 徽章 | 含义 |
|------|------|
| `keep` | 框架仍需要：有活调用，或契约被编译依赖，或语义仍在（打断/后台/async…） |
| `drop` | 可删/可合并：无调用方，或已被其它结构覆盖且无独立 API 价值 |
| `unclear` | 证据不足，缺调用链或职责边界；**禁止猜成 drop** |
| `—` | 尚未梳理 |

### Rust 映射（表列「Rust」）

| 徽章 | 含义 |
|------|------|
| `aligned` | 有对应 Rust，**行为/契约已基本对齐**（常量一致、主路径逻辑在） |
| `partial` | 有对应 Rust，**部分**行为已迁，仍有明确缺口（列出缺什么） |
| `stub` | 有对应类型/文件名，但是 **空壳/占位**：`todo!()`、noop、仅结构无逻辑，**不能当已迁移** |
| `missing` | core 中找不到对应实现 |
| `renamed` | 有对应但改名/合并进其它文件（卡片写清新位置；表列可写 `aligned`/`partial`/`stub` + 文案注明合并） |
| `—` | 尚未梳理 |

**stub vs partial**：stub = 「架子在、事没干」；partial = 「干了一部分」。

### JNI（表列「JNI」短写）

| 表上短写 | 完整裁决 | 含义 |
|----------|----------|------|
| `ok` | `jni-ok` | 跨 JVM 边界合理（入口/回调/Demo 控制面） |
| `sink` | `jni-sink-to-core` | 现有 JNI 多余，应下沉/只留 core |
| `missing` | `jni-missing` | 对外仍需要桥，但桥不存在或未接通 |
| `n/a` | `jni-na` | 不适用：纯常量/POJO/接口，或只在 Rust 内部互调；不必挂 JNI |
| `legacy` | `jni-legacy` | 历史遗留：JNI/薄壳还在，但 rust 主链路已不经过；勿扩展，择机删 |
| `—` | — | 尚未梳理 |

### 梳理进度（表列「状态」）

| 徽章 | 含义 |
|------|------|
| `done` | 本文件卡片已写完（含「作用」），无未关闭 TODO |
| `rustTODO` | 卡片写完；Java 侧无待改，仅剩 Rust 对齐/接线待办 |
| `wip` / `TODO` | 半成品，或仍有 Java/混合待跟进 |
| `—` | 未开始 |

## 单文件工作流（必须按序）

```
- [ ] 1. 读 Java 源 + 调用方 → 写出「作用」草稿
- [ ] 2. 判定身份与必要性
- [ ] 3. 定位 Rust core（含 stub/partial 区分）
- [ ] 4. 定位 jni Java 薄壳 + JNI 桥
- [ ] 5. JNI 合理性裁决
- [ ] 6. 写回 HTML（表行 + 详情卡；卡片必须含「作用」）
```

### Step 1 — 读懂 Java（先写作用）

1. 打开 BBP 下该 `.java`（不要只看 jni 仓薄壳）。
2. **先用自己的话写「作用」**（见下方质量条），再记公开 API、依赖、状态/并发。
3. grep 调用方（BBP extension + demo + `openjiuwen-jni/java`）：谁用、Demo 是否直接依赖。

#### 「作用」质量条（不过线不准标 done）

卡片 `作用` 字段必须让没读过源码的人看懂，至少包含：

1. **一句话职责**（它在全双工里解决什么问题）
2. **在链路中的位置**（谁调用它 / 它调用谁；或「被谁读这些常量」）
3. **关键机制**（若有）：状态存在哪、触发条件、成功/失败时干什么

允许短（契约类 2–4 句）；禁止只写「常量类」「工具类」「与 Xxx 对应」。

坏例子：`消息 metadata 契约常量`  
好例子：`给会话消息的 metadata 规定统一字段名（如 task_ref、event_id）。MessageStamper 打标、占位服务按 task_ref 归属、React 过滤 ephemeral 消息都靠这些 key；本身不含逻辑。`

### Step 2 — 身份与必要性

| 身份 | 含义 |
|------|------|
| `entry` | Demo / 外部可直接调用的门脸 |
| `orchestrator` | 编排主链（rail、runner、scheduler 钩子） |
| `contract` | 接口 / POJO / keys / payload |
| `internal` | 仅同包或 core 内部 |
| `adapter` | 仅为 Java↔Rust / 回调适配 |
| `legacy-dead` | 无调用方，或实现已删 |

必要性判定见上表 `keep` / `drop` / `unclear`。

### Step 3 — 定位 Rust

搜索：类名 → snake_case 文件 → 目录映射（`async/`→`async_tasks/`）→ `Mirrors Java` → `mod.rs`。

判定 `aligned` / `partial` / `stub` / `missing` 时对照词典；**stub 必须在卡片写清「空在哪里」**。

### Step 4–5 — JNI

查薄壳 Java、`Jni*`、`jni/src`。对外接口三者写全；对内重点看是否多余。裁决用词典表。

### Step 6 — 写回 HTML

1. 更新表行徽章。
2. 在对应文件行**正下方**写入/替换详情卡（`tr.card-row` + `colspan`；模板见 [html-format.md](html-format.md)）。
3. 锚点：`file-` + 路径（`/`→`-`，去 `.java`）。
4. 卡片字段顺序固定：**作用 → 必要 → 身份 → 对外 → Rust → JNI 薄壳 → JNI 桥 → 行为要点 → 迁移建议**。
5. 无「作用」或作用不合格 → 表列状态只能 `wip`，不能 `done`。
6. 更新「已梳理」计数；只改当前文件相关 DOM。

## 输出给用户的回复格式

```
### {ClassName}
- 作用：{一句话}
- 必要：keep|drop|unclear — {一句原因}
- 身份：{tags}
- Rust：{path}（{aligned|partial|stub|missing}）
- JNI：{jni-*} — {一句}
- HTML：已写入 #{anchor}
```

## Review B 建议顺序

`schema/` → `async/api/` → `async` 其余 → `delegation/` → `matcher/`  
同目录：接口/POJO → impl → rail/handler。

## 禁止

- 卡片只有徽章/路径、没有「作用」
- 把 stub 写成 aligned，或把 missing 写成 drop
- 本流程里实现迁移代码（除非用户改口）
- 改 BBP Demo；为内部类新造 JNI

## 附加资源

- 状态词典扩写：[status-glossary.md](status-glossary.md)
- HTML 模板：[html-format.md](html-format.md)
- 搜索启发式：[search-cheatsheet.md](search-cheatsheet.md)
