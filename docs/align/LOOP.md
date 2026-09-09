# 逐对对齐循环协议

进度文件: [java_rust_align.md](java_rust_align.md)（`docs/align/generate_inventory.sh` 可重新生成/校准）。

## 每轮迭代（2-3 对）

1. **取对**：从进度文件取下一批 `unchecked`（优先同模块，大文件一轮 1-2 对）。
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
6. **更新进度**：把该行状态改为 `aligned`（有文档化适配则 `adaptation`），记入当日记忆文件。
7. 回到 1，直到 `unchecked` 清空。

## 注意

- 以 openjiuwen_extension 为唯一基准；涉及 openjiuwen_src 的依赖类（如 SslUtils）按需查阅。
- `no-mirror` 的 90 个（84 个 awareness 模块 + 少量 server 配置/bootstrap）不在循环内，最后统一分类。
- JNI 薄壳类（openjiuwen-jni/java 下的同名 java）行为在 rust，对比时以薄壳转发后的 rust 行为为准。
- 每轮改动前先确认工作树干净（上轮已提交）。

## /loop 启动方式

在 Claude Code 输入 `/loop`，提示词填：

```
继续 java-rust 逐对对齐循环：读 docs/align/java_rust_align.md，取下一批 2-3 对 unchecked 文件（优先同模块）；按 docs/align/LOOP.md 协议逐对对比（以 openjiuwen_extension 的 java 为基准），修复 rust 偏差；cargo check -p openjiuwen-core + 相关测试 --test-threads=1 全绿后，按 "fix(rust-core): xx 对齐 java——摘要" 风格提交一个 commit，更新进度文件状态为 aligned（有文档化适配则 adaptation），并把本轮结论追加到当日记忆；然后继续下一批直到没有 unchecked。
```
