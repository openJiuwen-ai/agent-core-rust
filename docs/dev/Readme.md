# 开发文档索引

| 文档 | 说明 |
|------|------|
| [plugin-integration-plan.md](./plugin-integration-plan.md) | OpenJiuwen 插件机制集成方案（第一阶段，内部设计稿） |
| [插件机制（中文用户文档）](../zh/2.开发指南/插件机制/Readme.md) | 面向开发者的完整插件机制指南 |

## 快速验证插件机制

```powershell
.\build-plugin.ps1 -Run
```

或手动：

```bash
cargo build --release -p other_ctx -p jiuwen_search
cargo run --release -p openjiuwen-core --example plugin_demo -- .
```
