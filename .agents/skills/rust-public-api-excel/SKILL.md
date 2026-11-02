---
name: rust-public-api-excel
description: >-
  Regenerates the openjiuwen-core Rust public API workbook: one row per
  externally reachable type, function, trait, const, enum, or module, plus
  module-count, type-count, and module-by-type sheets with column charts. Use when the user
  asks to export, refresh, or统计 openjiuwen_core 对外接口、Rust API Excel、
  接口统计表, or docs/zh/2.开发指南/API文档/rust-api-版本号.xlsx.
---

# openjiuwen-core 对外接口 Excel

统计 `crates/core` 里 crate 外能写出来的名字，写成四张工作表。不要手写表格，运行脚本。

## 运行

在仓库根目录执行：

```bash
python .agents/skills/rust-public-api-excel/scripts/build_public_api_xlsx.py
```

需要 Python 3 和 Cargo；脚本只使用 Python 标准库，不需要安装 openpyxl。脚本通过 `cargo metadata --locked` 获取 `openjiuwen-core` 的实际包版本，并覆盖同版本的文件：

`docs/zh/2.开发指南/API文档/rust-api-<版本号>.xlsx`

脚本基于源码文本近似统计，不能完整解析 Rust 的条件编译、重导出和语法；结果不能代替公开 API 兼容性检查。

跑完后核对脚本打印的总行数，以及「模块统计」「类型统计」「模块类型统计」的合计是否等于第一张表的数据行数。

## 什么算一行

只收录 `crates/core/src/lib.rs` 里 `pub mod` 的模块。`pub(crate) mod` 和没有 `pub` 的模块不进入表格。

一行是模块根上对外可见的名字，不是类型内部的方法：

- `pub use` 出来的类型、函数、常量、枚举、trait
- 公开子模块里同样层级的名字，向下最多两层
- `pub fn` / `pub struct` 等写在模块根上的项

`impl` 里的方法不算。例如 `ReActAgent::new` 不单独成行，`openjiuwen_core::agents::ReActAgent` 算一行。

定义文件是该名字真正 `pub` 定义所在的源文件，不是 `pub use` 所在的门面文件。

## 工作表

1. **对外接口**：序号、模块名称、外部接口、类型、中文简要说明、定义文件。外部接口形如 `openjiuwen_core::agents::ReActAgent`。类型只用：结构体、枚举、trait、函数、常量、类型别名、静态值、模块。
2. **模块统计**：每个模块的接口数，按数量从高到低，表格右侧为柱形图。合计行不纳入图的数据区域。
3. **类型统计**：每种类型的接口数，表格右侧为柱形图。合计行不纳入图的数据区域。
4. **模块类型统计**：每个模块拆成结构体、枚举、trait、函数、常量、类型别名、静态值、模块各一列，并有合计列。柱形图按类型分组，类别是模块；合计行和合计列不纳入图的数据区域。

中文说明优先取该名字上方的中文 `///` 第一句。没有中文注释时，按标识符译成一句中文，不要把英文注释原文贴进第五列。带 `feature` 门控的项，在说明末尾写「需启用 feature：名字」。

## 改统计规则时

改 `scripts/build_public_api_xlsx.py`，然后重跑。不要在对话里另写一份解析器。
