# AGENTS.md

本文件是 AI / Agent 进入 jiuwen-core 仓库后的根级开发规则。保持短、准、可执行；更细的模块规则应放到对应子目录 `AGENTS.md` 或架构文档。
本文件适用于仓库根目录及其所有子目录。若某个子目录新增更近的 `AGENTS.md`，以更近文件为准；更近文件不能放宽本文件或仓库现有架构门禁的约束。

## 项目概览

jiuwen agent core rust 是agent core的rust版本，提供AI Agent开发、运行相关的全套SDK能力，并通过 PyO3、JNI、NAPI 和 C ABI 对外提供多语言绑定。

## 开始工作前

1. 先阅读根目录 `README.zh.md`、相关 crate 的 `README.md` 和目标模块附近的测试。
2. 先运行 `git status --short`，了解工作区已有修改。保留用户的未提交修改，不使用 `git reset --hard`、`git checkout --` 或其他会丢失工作区内容的命令。
3. 优先定位最小改动面；不要为了完成局部任务顺手重排无关代码、升级依赖或格式化整个仓库。

## 目录约定

主要目录：
| 路径 | 用途 |
| --- | --- |
| `crates/core` | `openjiuwen-core` 核心 Rust 库和大部分领域逻辑 |
| `crates/harness` | 开发、测试和 coding runtime 宿主 |
| `crates/ffi/py` | PyO3 Python 扩展，包名 `openjiuwenrust` |
| `crates/ffi/jni` | JNI 原生库和 Java 包装 API |
| `crates/ffi/jni-memory` | `openjiuwen-memory-jni`：长期记忆专属 JNI 桥（`com.openjiuwen.memory`），产 `memory-core-rust-*.aar`；feature 面钉 `memory-longterm,store-sqlite,store-net,models-openai,models-custom` 五刀（不钉 `full`），主线 `crates/ffi/jni` 零改动 |
| `crates/ffi/napi` | HarmonyOS/NAPI 原生模块 |
| `crates/ffi/capi` | C ABI 和 C++ 绑定 |
| `tests/e2e` | 独立的迁移测试 crate `openjiuwen-tests` |
| `plugins/` | 外部插件 crate（context、tool search、memory） |
| `scripts/ci` | feature、体积、L0、NAPI 和交叉编译门禁 |
| `docs/architecture` | 架构约束与按 feature 编译权威说明 |
| `docs/api/tools` | API 文档坐标重定位和校验工具 |
| `.claude/rules` | Claude Code 规则入口 |

## 架构约束入口

涉及 `crates/core/src` 架构的修改，必须阅读并遵守唯一权威文档 [core 架构约束](docs/architecture/ARCHITECTURE.zh.md)。

## Feature / 按档编译约束

涉及 Cargo feature、预设档位（`l0` / `l1` / `l2` / `full`）、JNI/Android 档位或按 feature 裁剪构建时，必须阅读并遵守权威说明 [Rust 编译特性与功能裁剪](docs/architecture/rust编译特性与功能裁剪/Rust编译特性与功能裁剪.md)（[English](docs/architecture/rust编译特性与功能裁剪/en/Rust编译特性与功能裁剪.md)；JNI 专篇见 [JNI 编译特性与功能裁剪](docs/architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)）。

可执行约束：

- feature 拓扑须与模块分层同向；新增、重命名、拆分或删除 feature / 档位前，先核对架构文档与 feature 门禁，再改 `Cargo.toml` 与 `#[cfg]`。
- 不得在未更新权威矩阵的情况下，凭调用方便擅自扩大某档能力，或让「裁剪档」实际带入被排除依赖（含传递依赖）。
- Core 预设以 `crates/core/Cargo.toml` 为准；JNI `l0/l1/l2/full` 只转发同名 Core 预设。设备组合 `cockipt_device` 仅存在于 JNI，不新增或改写 Core 预设。
- 改动公开 feature 名称、默认 feature 或档位语义时，视为兼容性变更：同步 Python/JNI/NAPI/C ABI、Android Java API 裁剪清单（含 `ANDROID_PROFILE_*` / allowlist）、中英文本文档，以及 `scripts/ci` 相关检查。
- 绑定侧裁剪须与 Rust `cfg` 边界一致；只改一边（只改 Java region、只改 JNI 模块注册、或只改 core feature）不算完成。
- 验证至少覆盖受影响档位的 `cargo check` / `cargo tree`（必要时 `--no-default-features --features <profile>`）；Android 档位变更同步跑 profile / Java API 校验脚本。

## API 约定
### 公开范围
- 新增公开 Rust API 前，必须明确使用场景、预期调用方和公开的必要性；
- 优先复用现有 API，避免为单个内部调用暴露新接口。
- 默认使用私有可见性；需要模块间复用时，优先使用 pub(super) 或 pub(crate)，仅在外部调用方确有需要时使用 pub。
- 通过既有公开门面导出 API，避免为暴露少量类型而公开整个内部模块。
- 改动公开 Rust API、`pub use` 门面、序列化结构、feature 名称或默认 feature 时，视为兼容性变更：同步检查 Python/JNI/NAPI/C ABI、API 文档和 `legacy_public_api` 等测试。
- FFI 改动要同时核对生命周期、线程/异步边界、错误转换、符号名称和目标平台产物；

### 契约与兼容性

- 改动公开 Rust API、pub use 门面、序列化结构、feature 名称或默认 feature 时，必须评估源码、行为和数据兼容性，并验证受影响的 Python/JNI/NAPI/C ABI、API 文档及 legacy_public_api 等测试。
- 兼容性评估不限于函数签名，还包括公开结构体字段、枚举变体、trait 要求、泛型约束、Send/Sync 属性、默认值和错误语义。
- 公开 API 应明确输入约束、默认行为、返回值、错误条件及必要的线程/异步要求；
- 同类 API 保持命名和行为一致。
- 公开接口及文档示例应通过外部 crate 视角验证，避免只在 crate 内测试通过，却无法经公开路径调用。

## 三方依赖预定
- 未经用户明确同意，不得新增、升级、降级、删除或替换生产三方依赖。
- 需要变更时，先说明具体用途、现有能力为何不足、候选依赖及版本、替代方案和影响，再征求用户同意；获得同意后再修改依赖声明和锁文件。

## 代码约定

### 可读性与复用

- 代码默认写给人读，不为了简短或展示技巧而牺牲可读性。
- 优先使用现有模块、trait、错误类型、日志和配置模式，不重复引入同义抽象。
- 优先使用具体类型和直接控制流；仅在存在明确复用或扩展需求时引入泛型、trait 和额外抽象层。
- 不自行编写宏生成业务逻辑；允许使用标准库、成熟依赖和仓库已有的宏。
- 避免复杂泛型约束和深层闭包嵌套；超过两层嵌套时优先拆分函数或改用显式循环。
- 允许常规类型推断；复杂表达式、类型转换和关键边界应显式标注类型。
- 不使用运算符重载表达业务语义。
- 命名应表达业务含义，避免含义不清的缩写、布尔参数和魔法数。
- 函数尽量承担单一职责；优先通过卫语句和提前返回减少嵌套。
- 遵循 Rust 2021、仓库现有 rustfmt 风格和模块命名；提交前至少检查受影响文件的格式。

### 代码注释与文档
- 所有公开函数和方法必须添加 `///` 文档注释；公开类型、trait 和语义不直观的公开字段也应提供文档。
- 文档应说明用途、参数约束、返回值和调用方需要了解的行为；存在错误、panic 或 unsafe 前提时，分别补充 `# Errors`、`# Panics`、`# Safety`。
- 代码中的解释性注释使用简体中文；
- 注释用于解释设计原因、业务约束和复杂逻辑，不重复翻译代码，不加入任务过程或无关内容。
- 修改代码时同步更新相关注释和文档，避免保留失效说明。



## docs文档约定
### 存放与组织

- 项目文档集中维护在 docs/；中文用户指南、功能说明和接入教程放在 docs/zh/ 的对应主题目录；英文文档放在 docs/en/。
- 架构与按 feature 编译类权威说明放在 `docs/architecture/`（如 [ARCHITECTURE.zh.md](docs/architecture/ARCHITECTURE.zh.md)、[Rust 编译特性与功能裁剪](docs/architecture/rust编译特性与功能裁剪/Rust编译特性与功能裁剪.md)），不要再在 `docs/zh` / `docs/en` 开发指南下维护副本。
- docs/zh/2.开发指南/API文档 和 docs/en/2.开发指南/API文档 目录存放API接口文档，不得在其他的地方重新的存放接口文档；
- API 文档按“语言/绑定 → 模块 → 接口页”归档，跨语言主题分别维护并互相链接；目录、命名和导航要求遵循 [API 文档维护规则](docs/zh/2.开发指南/API文档/Readme.md#5-文档维护)。
- 优先更新已有文档，避免为同一主题新增重复说明，不为每次代码修改创建过程记录或总结文档。
- 文档同时变更同时对中文和英文进行变更；
- 新增、移动或删除中文指南时，同步更新所属目录的 Readme.md 和 docs/zh/SUMMARY.md；保持既有文件名大小写和目录组织。
- 新增说明性文档默认使用 UTF-8 Markdown；
- API、配置、默认行为、feature、构建方式或平台能力发生变化时，同步更新受影响文档和示例。
- 历史方案和评审记录保留原有背景，必要时补充后续结论，不改写成当前指南。

### 内容与写法
- API的接口文档的写法不同语言的保持同一种风格；
- 公开的API接口存在变更时，API文档一定要同时的进行变更，一定要保持代码与文档一致性；
- 默认使用简体中文，保留代码标识符、协议名和必要的英文术语；同一概念保持术语一致。
- 内容以当前源码、公开导出、配置和测试为依据，不根据名称或其他语言实现推测能力。
- 用户指南侧重使用方法；
- 设计和评审文档说明背景、决策与取舍，避免混杂。
- 同一规则或概念优先维护一份权威说明，其他文档通过链接引用，避免复制后产生分歧。
- 仓库内链接和图片使用相对路径；源码引用优先包含文件路径和符号名，必要时补充行号。
- 图片优先复用所属目录的图片资源；架构图和流程图变化时，同步更新相关说明。

### 示例与链接
- 完整示例应包含必要的导入、依赖、feature、初始化和资源释放；省略部分必须标明为片段或伪代码。
- Rust 使用示例必须通过公开 API 路径调用，不能依赖 crate 内部可见项；各语言示例以对应绑定实际能力为准。
- 命令应注明执行目录、Shell、所需环境和关键版本条件；需要模型、数据库、设备或网络时明确说明。
- 不写入真实密钥、内部凭据或个人机器路径；使用环境变量和含义明确的占位值。


## 环境与工具链

- Rust 1.86 或更高版本，Cargo.lock 保持受版本控制；默认使用 `--locked` 验证。
- Python 3.10+ 和 `maturin >= 1.0` 仅在构建 Python 绑定时需要。
- JDK 21 和 Maven 仅在构建/测试 Java/JNI 包时需要；Android profile 使用 Java 17 字节码。
- `bash` 用于仓库脚本；Windows 可用 Git Bash/WSL，纯 Rust 工作可直接使用 PowerShell 的 Cargo 命令。
-  Node.js 用于 `docs/api/tools/*.mjs`。
- 不要把真实 API key、模型地址中的凭据、Redis/数据库密码或本地配置提交到仓库。使用环境变量或未跟踪的本地配置。


## 调试
- 在调试过程中的临时文件统一的放在temp目录下，如果后面提交完成后不需要，就删除掉；


## Git 和评审要求

- 提交代码的时候，临时创建的文件可删除掉，不相关的内容不要提交。
- 保持提交/补丁主题单一，避免把格式化、依赖升级和功能修改混在一起。
- 不修改与任务无关的文件；如果必须更新生成文件或 `Cargo.lock`，在变更说明中说明原因。
- 评审说明应包含行为变化、兼容性影响、测试命令和已知限制；live/设备测试未运行时明确写出所需环境。
- 任何新规则都应落到可自动执行的测试、脚本或文档中，避免只写口头约定。
