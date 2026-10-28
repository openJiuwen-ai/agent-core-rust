# Channel / Cron 场景验收计划

本轮起止预算：2026-10-28 18:03—22:03（Asia/Shanghai，4 小时上限）。
基线提交 `bdbbdcd` 保存本轮前的 Channel / Cron / Feishu 双模式实现；随后合入 `origin/main`。阶段修改使用本地 Git 提交追踪。

## 验收口径

- **真实平台**：真实飞书事件 / API、真实模型，保存 Core Run、工具记录、投递回执。Host 注入输入须单独标注，不能算真实飞书入站。
- **本地集成**：可控协议服务 / 模型，使用实际 Channel、Cron、Core 和磁盘存储。
- **进程故障**：实际启动独立进程、在指定阶段终止或重启，观察恢复；状态夹具不能替代这一层。
- **待参与 / 未验证**：缺少第二用户、目标设备或长时间窗口时如实保留，不推断通过。

## 场景及通过标准

| ID | 场景 | 通过标准 |
|---|---|---|
| C1 | 连续消息、多轮与顺序 | 同会话能回忆标记；连续消息按入站序处理；回复归属正确 |
| C2 | 重复事件与相同文本 | 同 event ID 只执行一次；不同 event ID 的相同文本分别执行 |
| C3 | WebSocket 首次配对 | 错码 / 群聊不授权；正确私聊码保存；不执行 Core；不覆盖原绑定 |
| C4 | 未授权用户拒绝 | 未授权 sender 不生成 Run / Job，不暴露其他用户信息 |
| C5 | 断线与恢复 | 自动重连恢复收发；重投去重；平台离线补送单独记录 |
| J1 | WebSocket 创建与到点执行 | 创建和业务执行分开，Cron 独立 session，回原目标 |
| J2 | 查询、修改、启停与删除 | owner / 版本受控；未来触发符合修改；已产生工作不被隐式取消 |
| J3 | 重启保存计划 | Job / 规则 / 绑定保持，恢复后不会重复创建 occurrence |
| J4 | misfire 与 overlap | 超宽限跳过、不突发补跑；同计划重叠记录跳过 |
| R1 | 生命周期与停机 | 停接收 / 调度 / 执行 / 发送，限时退出，释放文件锁 |
| R2 | 模型、Token、限流与发送失败 | 错误可见；发送重试不重跑业务；Token 按需刷新 |
| R3 | 崩溃窗口 | 结果缺口可修复，不确定副作用保留 NeedsReview，不盲目重做 |
| R4 | 稳定性与负载 | 队列能排空、无任务泄漏，记录内存 / CPU / 文件增长和时延 |

## 执行安排

1. 补齐可信聊天上下文下的任务管理工具、严格参数校验与管理契约测试。
2. 验证最新主线兼容性，补齐故障协议与独立进程恢复测试。
3. 在保留原状态的基础上部署验证 Host，执行真实消息 / Cron / 重连场景。
4. 在剩余预算内观察运行与负载，整理带证据、限制和复现步骤的 HTML。

正式用户状态与故障测试状态隔离。分钟测试计划观察首次结果后暂停 / 删除，结束时检查无遗留启用计划。故障注入仅针对本轮命名的测试进程和目录。

## 可复现命令（Windows PowerShell，在仓库根目录）

```powershell
cargo test -p openjiuwen-access --all-features --locked
cargo test -p openjiuwen-access --no-default-features --locked
cargo clippy -p openjiuwen-access --all-targets --all-features --no-deps -- -D warnings
```

独立进程测试会在临时目录中启动、终止测试子进程并二次恢复，不终止用户 Host。`runtime_scenarios` 覆盖历史、同文本独立事件、模型失败、阻塞模型取消、120 条消息积压，以及实际慢工具执行中的重叠和停机。慢工具测试通过注入时钟跨过下一计划时间，不声称是分钟级真实时间等待。

积压时延从每条消息进入 `accept` 前计时，到观察到 Completed / Delivered 为止，包含排队等待，使用本地 Echo 模型和本地发送端，25ms 观察间隔；不代表模型提供方或飞书网络时延。另有停机积压测试，检查 7 条 Pending 原样保留、1 条不确定 Run 待核查，同一会话阻止续跑，其他会话可以继续。

真实模型测试显式选择执行，不属于默认测试；会消耗模型 API 用量。以下脚本仅从仓库外配置读取模型字段，恢复调用进程环境，不发送飞书消息、不修改用户计划：

```powershell
powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\crates\access\scripts\live-model-scenarios.ps1 `
  -ConfigPath "$env:USERPROFILE\.jiuwen-core\live-validation\config.json" `
  -EvidenceDirectory ..\outputs\access-validation-20261028\evidence
```

通过条件：真实模型实际成功调用六种 `schedule_*` 工具；创建、修改、暂停和恢复期间业务工具调用为零；注入时钟到点后独立 Cron Run 调用 `daily_task` 一次；最后删除测试计划。证据 `real-model-management.json` 只包含工具名称、计数和耗时，不包含凭据、模型地址或用户身份。本测试采用 Host 注入的可信输入和本地发送端，**不算真实飞书入站 / 投递通过**。

同一脚本显式加 `-SendScheduledResult` 会运行另一项约 2—3 分钟的验收：向已配对私聊发送一次真实定时结果，使用临时状态目录、真实分钟时钟和真实模型，重建服务验证 JSON 计划恢复，再等待另一个计划错过触发宽限窗口，验证 misfire 不补跑。运行前需获得目标会话测试发送授权；凭据和配对信息仍从仓库外读取。证据 `real-clock-feishu-cron.json` 记录回执是否存在、业务次数和跳过数，不写会话身份或回执内容。**此项为 Host 创建计划 + 真实出站，不是飞书入站创建，服务重建也不是 OS 进程重启**；后者由独立进程测试单独覆盖。

资源采样发现并修正空队列轮询的整份状态序列化开销：Channel claim、Outbox 和 Cron tick 先做同步内存投影，无可执行工作时直接返回；有候选时仍在写事务内重新检查并持久化。不是在内存中替代持久化。真实 Host 修改前后的单核 CPU、工作集、采样时长分开记录，避免将短时空闲样本解释为生产容量测试。

真实模型管理测试曾复跑失败一次：Cron 业务工具调用数为 0。该次旧装配没有保存完整 Run 细节，不能确定是模型未调工具还是执行失败。对比发现测试向 Cron 使用了通用管理提示词，与真实 Host 的专用执行提示词不同；对齐后两次复跑通过，但不据此宣称已证明唯一根因或长期成功率。现已保存每次 opt-in 管理测试的人工输入、结果、状态和业务调用数（无凭据和用户绑定），后续失败也会保存，本次旧失败保留控制台日志。生产业务若要求“必须执行某工具”，应以业务后置条件 / 工具记录验收，不能只看模型的最终文本。

`disconnect-test-host.ps1` 是精确限定本轮 Host 进程的 Windows TCP 中断诊断工具，默认 dry-run。当前机器执行 `SetTcpEntry` 返回 Win32 317，尚不能据此证明真实断线恢复；不能以全机断网或更改防火墙自动替代。真实第二用户授权隔离同样保留为待验证，本轮只有一个用户账号。

## 生成可离线复制的汇报

```powershell
python .\crates\access\scripts\render-validation-report.py `
  --manifest ..\outputs\access-validation-20261028\manifest.json `
  --output '..\outputs\Jiuwen Core 验证汇报：Channel、Cron 与故障恢复.html'

python .\crates\access\scripts\bundle-validation-report.py `
  --manifest ..\outputs\access-validation-20261028\manifest.json `
  --destination '..\outputs\Jiuwen Core 验证证据包：20261028'
```

`python` 为本机 Python 3.10+ 可执行程序；无第三方包依赖。证据包目录必须尚不存在。目录及同名 ZIP 内含相对链接的 HTML、manifest、明确引用的证据、复现步骤和 SHA-256 清单，不复制凭据、配对授权、原运行状态或数据库备份。包内复现命令仍须在相应 Git 版本的仓库运行。未验证项和失败历史会原样保留，打包不等于验收通过。
