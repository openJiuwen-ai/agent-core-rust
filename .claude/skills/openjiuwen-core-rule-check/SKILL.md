---
name: openjiuwen-core-rule-check
description: 检查 openjiuwen-core/src 是否违反仓库架构约束，并输出按生产/测试分类的违例清单
---

# openjiuwen-core 架构约束检查

唯一权威规则见 [jiuwen-core 架构约束](../../../docs/architecture/ARCHITECTURE.zh.md)。检查模块依赖、评估命中或处理新依赖诉求前，先按该文档确认适用范围和允许边界；本 skill 不复制架构规则。

## 执行

运行检查脚本：

```bash
bash .claude/skills/openjiuwen-core-rule-check/check.sh
```

脚本默认从 `$HOME/code/jiuwen-core` 查找仓库。仓库位于其他路径时，设置 `JIUWEN_CORE_HOME` 为仓库根目录后再运行。

## 结果判读

- `PROD` 表示生产代码命中，必须对照架构约束处理，过线标准为零。
- `TEST` 表示 `#[cfg(test)]` 范围内的命中；只允许架构文档“测试代码记录项”中已登记的项目。新增或清除项目时同步更新该章节。
- 检查脚本会过滤行首 `//` 注释，但不会在 `#[cfg(test)]` 处截断；因此它用于定位和分类，不是最终门禁口径。
- 架构集成测试会过滤注释并按生产代码口径扫描。结果冲突时，以架构集成测试为准。

配套门禁位于 `crates/core/tests/arch_*.rs`，包括 store、memory、multi-agent、graph 和 controller 分层检查。运行与改动相关的目标，例如：

```bash
cargo test -p openjiuwen-core --locked --test arch_controller_layers
```

不得通过删除断言、扩大白名单、缩小扫描面或将生产依赖移入测试代码来消除命中。架构规则未覆盖的新依赖应先形成决策，更新唯一权威文档和对应门禁，再实现代码。

## 输出格式

按断言分组，列出命中行（`PROD/TEST file:line`）、每组计数和结论。新发现的生产命中应说明违反的架构边界及修复方向；测试命中需注明是否已登记在架构文档中。
