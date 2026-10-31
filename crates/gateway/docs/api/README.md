# Gateway API 文档

直接打开 [index.html](index.html)。这是独立的 Gateway 文档，包含 36 个条目、7 个用途分组；不向仓库根目录的 `docs/api/index.html` 或其数据文件写入 Gateway 条目。

建议从“Gateway：先理解四个角色”和“最小 Host”开始。普通 Host 优先阅读装配、任务管理和生命周期；平台作者再读高级扩展。

## 维护方式

- `data/gateway.js`：手工维护的说明、参数、返回值、方法和示例介绍。
- `examples/gateway-host/`：真实可编译 Host 样例，包括嵌入函数和完整飞书入口。
- `index.html`：生成的单文件离线页面，内嵌条目和样例；复制这个文件即可阅读。
- `tools/build-gateway.mjs`：只读取 Core 的 `docs/api/index.html` 作为展示模板，生成文件全部留在 Gateway 目录。

在 **jiuwen-core 仓库根目录**运行：

```powershell
node crates/gateway/docs/api/tools/build-gateway.mjs
cargo check --manifest-path crates/gateway/docs/api/examples/gateway-host/Cargo.toml --locked --offline --all-targets --target-dir target
```

生成器检查条目必填字段、ID 唯一性、内部链接及源码路径。网页采用原 Core 文档的分类索引、详情页、类型互链与代码复制形式，独立支持接口/方法搜索。

验证边界：本地文档检查、样例编译和帮助入口不代表真实平台/模型验收。详细运行步骤见页面“完整入口”与样例 README。
