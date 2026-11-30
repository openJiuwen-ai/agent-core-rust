---
name: rust-public-api-excel
description: >-
  Refreshes the openjiuwen-core Rust public API workbook and its Markdown table,
  preserving each unchanged API's version and stamping only added or changed APIs
  with the current crate version. Includes module/type statistics and charts. Use when the user
  asks to export, refresh, or统计 openjiuwen_core 对外接口、Rust API Excel、
  接口统计表, or docs/zh/2.开发指南/API文档/rust-api-版本号.xlsx.
---

# openjiuwen-core 对外接口 Excel

统计 `crates/core` 里 crate 外能写出来的名字，同步生成 Excel 和 `OpenJiuwen Rust API 文档.md` 末尾的原生 Markdown 表格。不要手写两份数据，运行脚本。

## 运行

在仓库根目录执行：

```bash
python .agents/skills/rust-public-api-excel/scripts/build_public_api_xlsx.py
```

需要 Python 3 和 Cargo；脚本只使用 Python 标准库，不需要安装 openpyxl。脚本通过 `cargo metadata --locked` 获取 `openjiuwen-core` 的实际包版本（不是 `rustc` 工具链版本），在接口发生变化时同步刷新：

- `docs/zh/2.开发指南/API文档/rust-api-<crate版本>.xlsx`：同版本覆盖，其他版本的工作簿保留。
- `docs/zh/2.开发指南/API文档/OpenJiuwen Rust API 文档.md`：只替换接口表，保留正文、导航和表后的内容；使用原生 Markdown，不加入 HTML 样式。
- `docs/zh/2.开发指南/API文档/rust-api-state.json`：逐接口版本和源码摘要基线，与输出一起提交，不能随意删除或重建。

## 逐接口版本

- 「版本」表示该接口最近一次发生变化时的 crate 版本。以完整的「外部接口」路径匹配基线。
- 新增接口，或接口自身定义、公开方法、trait 实现、feature 条件、类型、中文说明变化时，标为当前 crate 版本；未变化的接口保留原版本。
- 函数签名、函数体、结构体字段、枚举变体和 trait 定义包含在源码摘要中。注释和空白不参与源码摘要比较；中文简要说明单独比较。序号调整、源码文件移动和同文件其他接口变化不会导致该接口升版。
- 只升 crate 版本但接口无变化时，不批量改版本、不重写产物。同版本内发生接口变化时仍使用该 crate 版本，具体变更由 Git 历史追踪；脚本不会自行递增版本号。
- 删除的接口从当前表和基线移除；历史版本工作簿与 Git 历史保留其记录。
- 首次迁移没有摘要的旧表时，保留 Markdown 表中匹配条目的版本，并以当前源码建立基线；旧表没有版本或条目为新增时使用当前 crate 版本。首次建基线无法追溯旧表未记录的签名变化。

脚本基于源码文本近似统计与比较，不能完整解析 Rust 的条件编译、宏和重导出；类型的方法比较限于定义文件内可识别的 `impl`。未解析到定义的条目仍比较类型、说明和 feature。结果不能代替公开 API 兼容性检查。

跑完后核对新增、变更、删除、未变的数量，确认 Excel 与 Markdown 的接口、顺序和逐行版本一致，以及三张统计表的合计等于接口数。无变化时应提示保留原版本；输出缺失或旧 Excel 没有版本列时补齐产物。

## 什么算一行

只收录 `crates/core/src/lib.rs` 里 `pub mod` 的模块。`pub(crate) mod` 和没有 `pub` 的模块不进入表格。

一行是模块根上对外可见的名字，不是类型内部的方法：

- `pub use` 出来的类型、函数、常量、枚举、trait
- 公开子模块里同样层级的名字，向下最多两层
- `pub fn` / `pub struct` 等写在模块根上的项

`impl` 里的方法不算。例如 `ReActAgent::new` 不单独成行，`openjiuwen_core::agents::ReActAgent` 算一行。

定义文件是该名字真正 `pub` 定义所在的源文件，不是 `pub use` 所在的门面文件。

## 工作表

1. **对外接口**：序号、模块名称、外部接口、类型、中文简要说明、定义文件、版本。Excel 和 Markdown 均保持这七列及相同顺序。外部接口形如 `openjiuwen_core::agents::ReActAgent`。类型只用：结构体、枚举、trait、函数、常量、类型别名、静态值、模块。
2. **模块统计**：每个模块的接口数，按数量从高到低，表格右侧为柱形图。合计行不纳入图的数据区域。
3. **类型统计**：每种类型的接口数，表格右侧为柱形图。合计行不纳入图的数据区域。
4. **模块类型统计**：每个模块拆成结构体、枚举、trait、函数、常量、类型别名、静态值、模块各一列，并有合计列。柱形图按类型分组，类别是模块；合计行和合计列不纳入图的数据区域。

中文说明优先取该名字上方的中文 `///` 第一句。没有中文注释时，按标识符译成一句中文，不要把英文注释原文贴进第五列。带 `feature` 门控的项，在说明末尾写「需启用 feature：名字」。

## 改统计规则时

接口统计和工作簿生成在 `scripts/build_public_api_xlsx.py`；逐接口摘要、版本比较与文档同步在 `scripts/api_snapshot.py`。改动后运行行为测试，再重跑生成器；不要在对话里另写一份解析器。

```bash
python -m unittest discover -s .agents/skills/rust-public-api-excel/tests
```
