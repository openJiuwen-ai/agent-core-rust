# AGENTS.md

openJiuwen Core 的 Rust workspace（仓库目录名 `jiuwen-core`，crate 前缀 `openjiuwen-*`）。主 README 为 `README.zh.md`，文档、注释、commit 说明以中文为主。MSRV：Rust 1.86（trait upcasting，core 有真实依赖）。

## Workspace 结构

| 路径 | 内容 |
|---|---|
| `crates/core` | 主库 `openjiuwen-core`：agent / workflow / LLM / MCP / A2A / awareness（感知触发 ECA）运行时 |
| `crates/harness` | 开发测试宿主 `openjiuwen-harness`；跑它的测试与示例必须带 `--features test-support` |
| `crates/ffi/{capi,jni,napi,py}` | C ABI / Java JNI / HarmonyOS NAPI / PyO3 四座 FFI 桥 |
| `crates/ffi/jni-memory` | `openjiuwen-memory-jni`：长期记忆专属 JNI 桥（`com.openjiuwen.memory`），产 `memory-core-rust-*.aar`；feature 面钉 `memory-longterm,store-sqlite,store-net,models-openai,models-custom` 五刀（不钉 `full`），主线 `crates/ffi/jni` 零改动（openspec change `2026-11-12-memory-jni-aar`） |
| `src/tests/rust` | `openjiuwen-tests`：自 Java 迁移的集成测试（test target 名 `migrate`） |
| `plugins/` | cdylib 插件（`other_ctx` / `jiuwen_search` / `jiuwen_memory`），选择配置在 `.openjiuwen.json` |
| `scripts/ci/l0-rss-probe` | 有意排除出 workspace 的独立探针包（量真 l0 常驻内存），**勿**加入 members |

六个 `crates/core/src/jiuwen-*` 目录（a2x / adf / awareness / context / memory / model-router）是外部 git 子模块：**不读不写**、不受分层规则约束；workspace 构建不依赖它们（CI 也不 clone 子模块）。注意 `crate::memory`（第 2 层模块，受规则约束）与 `src/jiuwen-memory`（外部仓）是两个无关的东西。

## 依赖分层规则（本仓最硬的约束）

- 权威文档：`docs/architecture/ARCHITECTURE.zh.md`（分层规则唯一权威；`.claude/rules/` 下仅留重定向入口）
- 分层 5→0 只许自上而下，同层基本互不引用；`controller ↔ single_agent` 是全局唯一成对例外
- 机器门禁六件 `crates/core/tests/arch_*.rs`（随 `cargo test -p openjiuwen-core` 自动运行，为权威口径）
- 快查脚本：`bash .claude/skills/openjiuwen-core-rule-check/check.sh`（默认找 `~/code/jiuwen-core`，本机需 `JIUWEN_CORE_HOME=D:\code\jiuwen-core`）
- 新增跨层依赖必须**先补规则文档、再动代码**（规则 §7.3「规则先行」）

## 常用命令

```bash
cargo check --workspace                                  # 编译检查
cargo test -p openjiuwen-core                            # 主库测试（含 arch_* 门禁）
cargo test -p openjiuwen-core session::checkpointer::    # 按模块路径过滤单测
bash scripts/check-coding.sh                             # CI contracts job 的完整入口
bash scripts/ci/feature-matrix.sh --quick                # feature 组合矩阵（四档+底座+默认档）
```

迁移测试（PowerShell，在仓库根运行）：

```powershell
.\src\tests\rust\run-migrate-tests.ps1 [-Module session] [-TestName context::] [-ListOnly]
```

FFI 与插件产物：

- `./build.sh --install` — PyO3 扩展装进当前 Python env（包名 `openjiuwenrust`）+ JNI debug `.so` + Java jar（`com.openjiuwen:agent-core-rust`）装进 `~/.m2`；不带 `--install` 只验证编译、不落盘
- `.\build-plugin.ps1 [-Run]` — 三个插件的 release 构建（`-Run` 顺跑 `plugin_demo` 示例）

## 格式化：只动你改的文件

**不要跑 `cargo fmt --all`**。全仓不是 fmt-clean（逾千处历史 diff），全量格式化会产生海量无关改动。CI 只强制 `scripts/check-coding-format.sh`（及 person-B 线的 `check-coding-b-format.sh`）中**显式列出的文件清单**；只格式化你触碰的文件。

## feature 切刀（易踩坑）

- `default = ["max_level_debug", "full"]`：不带参数的 build / test 即全量
- **禁用 `--all-features`**：六个 `max_level_*` 互斥，`log` crate 直接 `compile_error!`；全量口径一律用 `full`
- 刀矩阵验证一律 `cargo check --lib`；`--tests` 的 feature 面恒为全量，不作数
- 新增 feature 必须进 `full` 的传递闭包（`feature-matrix.sh` ① 有机器断言，防止 default 静默缩水）
- 设备档：`l0`（128MB RAM 预算）/ `l1` / `l2`，如 `cargo build -p openjiuwen-core --release --no-default-features --features l0`
- 日志轴与切刀正交：编译期上限 `max_level_*`、运行期 `RUST_LOG`；quiet release 用 `--no-default-features --features max_level_info`
- release profile 已 `strip = "symbols"`；capi 体积档用 `--profile size`

## 版本钉死（勿放宽）

- a2a 家族（`a2a-lf` / `a2a-client-lf` / `a2a-server-lf` / `a2a-pb`）一律 `=` 精确钉版：宽松区间会让无 lockfile 的全新解析同时拉进 a2a-lf 0.3 与 0.4，同名类型冲突、core 编译失败
- `serde_json` 的 `preserve_order` 是可观测行为（schema 键序 = 流式 End 出帧序），勿动
- `reqwest` 0.12 与 `reqwest-sdk`（0.13 别名）有意共存：0.13 只供 a2a / mcp 的 LF SDK，其余落点全在 0.12

## OpenSpec 工作流

功能变更走规范驱动：`openspec/changes/<日期>-<name>/`（proposal / design / tasks），主规范在 `openspec/specs/`。配套 skills：`openspec-propose` → `openspec-apply-change` → `openspec-update-change` → `openspec-archive-change`（slash 命令 `/opsx:*`）。

## 其他约定

- commit：conventional commits（`feat(core): …` / `docs(jni): …`）；merge commit 带 PR 号（`!59 merge …`）
- `scripts/*.sh` 一律 bash（Git Bash / WSL）；Windows 本机上迁移测试用 ps1 脚本
- `scripts/check-coding-b*.sh`（person-B 线）需要 ripgrep：设 `JIUWEN_TEST_RG` 指向可执行文件
- Android 交叉编译与设备侧断言：`scripts/ci/android-arm64.sh`；AAR 组装脚本在 `crates/ffi/jni/scripts/android/`（memory 专属 AAR 在 `crates/ffi/jni-memory/scripts/android/`）
- 跑示例需环境变量 `MODEL_PROVIDER` / `API_BASE` / `API_KEY` / `MODEL_NAME`；勿提交真实密钥
