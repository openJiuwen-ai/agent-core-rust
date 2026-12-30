# OpenJiuwen API documentation

| Topic | Entry |
| --- | --- |
| Native Rust module APIs | [Module index](core.README.md) |
| Rust API module navigation | [Module entries](<OpenJiuwen Rust API 文档.md>) |
| Rust API statistics | [Rust API Excel, 0.1.0 (Chinese)](../../../zh/2.开发指南/API文档/rust-api-0.1.0.xlsx) |
| Native Rust long-term memory | [LongTermMemory reference](core/memory/long_term_memory.md) |
| Java/JNI memory | [Memory module](jni/memory.README.md) |
| Android profile API summaries | [L0](jni/L0/L0_api.md) · [cockipt_device](jni/cokpit_device/cokpit_device_api.md) · [L1](jni/L1/L1_api.md) · [L2](jni/L2/L2_api.md) |
| Memory-only AAR | [jni-memory module index](jni-memory/memory.README.md) |
| Python binding | [Python binding API index](py.README.md) |

The native Rust API is organized by the public top-level modules of `openjiuwen-core` under `core/<module>.README.md` (module overviews) and `core/<module>/` (API references). The [module index](core.README.md) lists feature gates and links to each page. The previous Rust guide provides module navigation. The Excel workbook approximates API names, definition files, and module counts from source text; it does not replace API compatibility checks. Full Java/JNI method catalogs remain in the [Chinese API index](../../../zh/2.开发指南/API文档/Readme.md); English profile summaries above cover per-`core_profile` public surfaces.

## Documentation layout

API documentation is organized by language or binding, then module, then reference page. Split topics shared by multiple languages into their respective directories and cross-link them. The API root holds indexes, package or language aggregate entries, and versioned statistics. Standalone reference pages use lowercase snake_case filenames inside their module directory.

| Document kind | Location |
| --- | --- |
| Native Rust module overview / reference | `core/<module>.README.md` / `core/<module>/<api>.md` |
| Python binding overview / reference | `py.README.md` / `py/<module>.README.md` / `py/<module>/<api>.md` |
| Java/JNI module overview / reference | `jni/<module>.README.md` / `jni/<module>/<api>.md` |
| Other language bindings | A dedicated binding directory with module overviews beside their namesake directories |
| Rust API statistics | `rust-api-<crate-version>.xlsx` |

When adding or moving a reference page, update its module overview, both language versions, the API index, and documentation navigation. Use links to connect references across languages.

## Modules

| Module | Overview |
| --- | --- |
| `a2a` | [a2a](core/a2a.README.md) |
| `agents` | [agents](core/agents.README.md) · [ReActConfig](core/agents/agent.md#reactconfig) |
| `common` | [common](core/common.README.md) |
| `context` | [context](core/context.README.md) |
| `controller` | [controller](core/controller.README.md) |
| `duplexagent` | [duplexagent](core/duplexagent.README.md) · [Session and voice APIs](core/duplexagent/duplexagent.md) · [AgentCommonSDK sessions](jni/duplexagent/session_engine.md) |
| `graph` | [graph](core/graph.README.md) |
| `memory` | [memory](core/memory.README.md) |
| `models` | [models](core/models.README.md) · [ModelClientConfig](core/models/model.md#modelclientconfig) |
| `multi_agent` | [multi_agent](core/multi_agent.README.md) |
| `plugin` | [plugin](core/plugin.README.md) |
| `remote_agent_access` | [remote_agent_access](core/remote_agent_access.README.md) |
| `runner` | [runner](core/runner.README.md) |
| `session` | [session](core/session.README.md) · [Session](core/session/session.md) |
| `store` | [store](core/store.README.md) |
| `sys_operation` | [sys_operation](core/sys_operation.README.md) |
| `tools` | [tools](core/tools.README.md) · [ToolCard](core/tools/tool.md#struct-toolcard) |
| `workflow` | [workflow](core/workflow.README.md) |
