# 状态徽章词典（详解）

表头四列：**必要** | **Rust** | **JNI** | **状态**。下列为唯一合法语义。

## 必要

### keep
框架迁移后仍应保留其**角色**（不必保留 Java 实现体）：

- 有非测试活调用；或
- Demo/其它模块编译期依赖契约；或
- 语义仍在（打断、后台委派、MCP async、matcher…）

Java 实现已删、只剩接口/常量 → 仍可 `keep`（keep 的是契约/角色）。

### drop
不必再单独存在：

- 全仓无引用；或
- 纯 Java 时代细节，Rust 已用其它结构覆盖且无独立 API；或
- 应合并进邻类，不必单独文件

`drop` 不等于「Rust missing」；missing 且仍有人依赖 → `keep` + Rust `missing`。

### unclear
调用链或职责边界查不清。卡片写「缺什么证据」。禁止默认 drop。

---

## Rust 映射

比较对象：BBP Java 类的**职责/行为** vs `openjiuwen-core` 中对应物。

### aligned
对应物存在，且：

- 契约类：关键常量/字段/枚举值一致；或
- 逻辑类：主路径行为已在 Rust，无「故意留空」

允许：多 Java 文件合并进一个 `.rs`（卡片注明）。允许：细枝末节差异写在行为要点，不因此降为 partial。

### partial
对应物存在且**有真实逻辑**，但相对 Java 仍有列得出的缺口（缺方法、缺分支、未接线）。  
卡片必须列缺口；这是后续翻译优先队列。

### stub（空壳）

> **有名字/文件/类型，但几乎没实现 Java 那件事。**

典型信号：

- `todo!()` / `unimplemented!()` / 空 `impl`
- 方法直接 `Ok(())` / `None` / 默认值，注释写 placeholder
- 仅 struct 字段，无 Java 中的算法/状态机/注册表行为
- 模块为了编译通过而存在，活路径并不依赖其真实行为

**不是 stub：**

- 常量/keys 只有几行却完整 → `aligned`
- 实现了主路径但缺边缘分支 → `partial`
- 完全找不到类型 → `missing`

### missing
在 `openjiuwen-core` 中搜类名、snake_case、`Mirrors Java`、目录映射后仍无对应。  
写清搜过的关键词。

### renamed（文案用，表列可归入 aligned/partial/stub）
逻辑在，但文件名/类型名变了，或并进 `keys.rs` 这类聚合文件。卡片写「原 X → 现 Y」。

---

## JNI

### jni-ok（表：ok）
需要跨 JVM↔Rust：Agent 入口、Rust→Java 回调、Demo 可见控制面（cancel/refresh…）。桥存在且活路径使用。

### jni-sink-to-core（表：sink）
已有 JNI/薄壳只是对 core 的透明转发，无回调、无 Demo API → 应下沉，删或别再扩 JNI。

### jni-missing（表：missing）
对外仍应经 JNI，但桥不存在或未接通。

### jni-na（表：n/a）
**n/a = not applicable（不适用）**：这类 Java 类型 **不必** 再挂 JNI / `native` 方法去调 Rust。

常见原因：

- 纯常量 / POJO / 接口：只有字段名或类型契约，没有「跑起来要进 Rust」的动作
- 真逻辑已在 `openjiuwen-core` 内部互调；Java 侧若还留着同名类，只是编译期门脸或重复常量

对照：Java 与 Rust **各用各的** 同名字面量/结构即可（如 `MessageMetadataKeys` ↔ `keys.rs`），运行时不经过 `.so` 插座。  
**MessageMetadataKeys 是典型 n/a。**

### jni-legacy（表：legacy）
**legacy = 历史遗留，不是当前主路径。**

含义：仓库里还能看到相关 JNI 桥或 Java 薄壳，但 **切换到 rust 模式后，真实请求已经不走这套代码**（例如被 `JniDuplexReActAgent` / core 新路径替代，日志里也看不到旧入口）。

怎么处理：

- **不要**在 legacy 桥上继续加功能
- 确认无调用后，优先删除或冻结，避免后人误以为还在用

和 `sink` 的区别：`sink` 是「现在还可能被调到，但设计上不该经 JNI」；`legacy` 是「连主路径都已经不调了，只是文件还没清干净」。

---

## 梳理进度

| 值 | 何时用 |
|----|--------|
| `done` | 「作用」合格 + 映射 + JNI 裁决都已写入，**且无未关闭 TODO**（含 Java/Rust） |
| `rustTODO` | 卡片写完；**Java 侧无待改**，仅剩 Rust 对齐/接线待办（表列短写 `rustTODO`） |
| `wip` / `TODO` | 卡片已写但仍有待跟进（含 Java 债或混合）；或只定位了文件、作用未写清 |
| `—` | 未开始 |

`rustTODO` **不计** `done-count`（仍有开放项，只是开放项全在 Rust）。

---

## 速记

```
必要:  keep=要留  drop=可弃  unclear=别猜
Rust:  aligned=对齐  partial=做了一半  stub=空壳  missing=没有
JNI:   ok=桥该有  sink=桥多余  missing=桥该有却无  n/a=不适用(不必挂JNI)  legacy=遗留(主路径已不走)
进度:  done=卡片可读且无开放 TODO  rustTODO=仅剩 Rust 待办  wip/TODO=半成品或混合债
```
