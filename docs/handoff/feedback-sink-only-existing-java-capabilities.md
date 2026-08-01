---
name: feedback-sink-only-existing-java-capabilities
description: "下沉规则:只下沉 java 现有逻辑实现,不下沉前向基础设施(无消费者+java无对应实现);下沉前先 grep 消费者 + 判断是否 java 现有能力"
metadata: 
  node_type: memory
  type: feedback
  originSessionId: cd834907-7853-4546-8d95-19f85c697ea4
---

下沉 java 能力到 rust 时,核心约束"全部 java 能力下沉 rust(含 demo 未用)"针对的是 **java 现有逻辑实现**,不是 java 自己都没接通的前向基础设施。**下沉前必须先 grep 消费者 + 判断目标是否 java 现有能力。**

**Why:** runner Step1 的 spawn 越权失误(commit 4ceab50 已回退)。spawn 的 `rust_agent`/`agent_type` 路由 java 端根本没人发,`class_agent`/`team_agent` 又按 B1 决策保留 java ChildProcess(JVM 耦合),整条链路零消费者;净新增的 `openjiuwen-spawn` 二进制更是 java 不存在的能力(凭空造了 native rust 子进程隔离,java 只有 JVM 内 ChildProcess)。当时照计划执行了,但计划把"为未来铺路的前向基础设施"和"当下必须下沉的能力"混在一起,我没分开判断。

**How to apply:**
1. 下沉前先 grep 整个仓库(demo/extension/cockpit + wrapper jar 内部)找消费者。
2. 判断目标:java 有逻辑实现 + 有调用方(哪怕只在 openjiuwen_src 内)= 现有能力,该下沉;java 自己都没接通 / 净新增 java 不存在的能力 = 前向基础设施,等有真实调用方再下沉。
3. "含 demo 未用"指 java 有实现但 demo 没用(仍该下沉);**不**指 java 都没实现的前向基础设施(不该下沉)。
4. 有真实调用方才有具体设计依据;零消费者时凭空设计容易越权造能力。
5. 计划里写的不一定都对——执行前用这条规则复核每个 chunk 的范围。

相关: [[runner-refactor-plan]] (spawn 回退记录)、[[core-rust-sink-proposal]] (R-2/R-3 等 POJO/薄壳边界)。
