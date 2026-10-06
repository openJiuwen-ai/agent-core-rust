# 逐对对齐循环协议

> **已停用（2026-10-05）：本协议仅存档，不要再按此启动循环。**
> 循环消费文件 `java_rust_pairs.tsv` 已于 2026-10-05 删除（大面积失效：69 行
> `aligned` 的 Rust 路径已不存在、11 行状态 `adaptation` 不在 `validate_pairs.sh`
> 词表内、基准根在 `openjiuwen_extension` 与 `openjiuwen_src` 间混用）。
> 其 store 相关 3 行已并入 [store_pairs.tsv](store_pairs.tsv)，其余范畴的对齐
> 现由各自的分表承接（`memory_pairs.tsv` / `graph_workflow_pairs.tsv` /
> `multi_agent_pairs.tsv`）。`generate_inventory.sh` 同步停用（见其文件头）。

- **循环消费文件**: [java_rust_pairs.tsv](java_rust_pairs.tsv) — 仅 226 个镜像对（java<TAB>rust<TAB>status），含 async→async_tasks 包改名、缩写类（ReAct/A2a/OpenJiuwen 等）在内的全部镜像，都由 `docs/align/generate_inventory.sh` 归一化文件名匹配生成。
- 全量表格（含 89 个 no-mirror 行）: [java_rust_align.md](java_rust_align.md)。

## 每轮迭代（2-3 对）

1. **取对**：从 [java_rust_pairs.tsv](java_rust_pairs.tsv) 取下一批 `unchecked`（优先同模块，大文件一轮 1-2 对）。
2. **对比**：读 java 原文 + rust 文件，逐项核对：
   - 常量/枚举/字段/方法是否齐全（java 已删的方法 rust 是否残留死代码）
   - null 检查 vs 空串检查、trim 语义方向（`String.valueOf` 不 trim / `parseBoolean` 不 trim / `isBlank` 近似 `trim().is_empty()`）
   - 回退条件（`or_else` 遇 JSON null 不回退，Java 遇 null 回退）
   - 分支顺序 / 路由顺序 / guard 位置
   - 正则大小写敏感、标量 stringify（数字/布尔）
3. **改 rust**：只在 rust 侧修改；结构性适配（类型收窄、JNI 边界、async）保留并注释说明。
4. **验证**：`cargo check -p openjiuwen-core` + 相关模块测试 `--test-threads=1`（记忆：core 测试并行会 flaky）。
5. **提交**：每轮结束一个 commit，风格：
   `fix(rust-core): <rust 文件名> 对齐 java——<一句话修正摘要>` + Co-Authored-By。
6. **更新进度**：只改 `java_rust_pairs.tsv` 中该行状态（`aligned`/`adaptation`），然后跑 `./docs/align/generate_inventory.sh` 让 md 从 tsv 重生成（状态持久化在 tsv），记入当日记忆文件。
7. 回到 1，直到 `unchecked` 清空。

## 注意

- 以 openjiuwen_extension 为唯一基准；涉及 openjiuwen_src 的依赖类（如 SslUtils）按需查阅。
- `no-mirror` 的 89 个（84 个 awareness 模块 + CoordinatorExecutors + bootstrap + 3 个 a2a server 配置）不在循环内，最后统一分类。
- JNI 薄壳类（openjiuwen-jni/java 下的同名 java）行为在 rust，对比时以薄壳转发后的 rust 行为为准。
- 每轮改动前先确认工作树干净（上轮已提交）。

## /loop 启动方式

在 Claude Code 输入 `/loop`，提示词填：

```
继续 java-rust 逐对对齐循环：读 docs/align/java_rust_pairs.tsv，取下一批 2-3 对 status=unchecked 的镜像对（优先同模块，大文件一轮 1-2 对）；按 docs/align/LOOP.md 协议逐对对比（以 openjiuwen_extension 的 java 为基准，rust 路径以 tsv 为准），修复 rust 偏差；cargo check -p openjiuwen-core + 相关测试 --test-threads=1 全绿后，按 "fix(rust-core): xx 对齐 java——摘要" 风格提交一个 commit，把 tsv 与 java_rust_align.md 中对应行状态改为 aligned（有文档化适配则 adaptation），并把本轮结论追加到当日记忆；然后继续下一批直到 tsv 里没有 unchecked。
```
