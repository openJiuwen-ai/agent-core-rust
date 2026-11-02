# openjiuwen_core::sys_operation

[模块总览](../sys_operation.README.md)

源码：`crates/core/src/sys_operation/`。该模块提供系统操作卡片和本地执行运行时，用于受控地执行代码、命令和文件读写。

## 公开 API

| API | 说明 |
| --- | --- |
| `OperationMode` | `Local`、`Sandbox` 两种模式标识 |
| `SysOperationCard` | 系统操作的 `id`、`mode` 和 `work_config` |
| `LocalWorkConfig` | 本地工作目录配置，字段为 `work_dir: Option<String>` |
| `SysOperationRuntime` | 运行代码、命令、读文件和写文件 |
| `CodeOutcome`、`CmdOutcome` | 代码/命令执行结果 |
| `ReadFileOutcome`、`WriteFileOutcome` | 文件读写结果 |
| `FileEntry` | 文件列表条目 |

## 配置与创建

`LocalWorkConfig::new(work_dir: Option<&str>)` 创建工作目录配置，`to_json()` 将其转换为 `SysOperationCard` 使用的 JSON。`SysOperationCard::new(mode, work_config)` 自动生成 UUID 字符串作为 `id`。

`SysOperationRuntime::new(card)` 读取卡片中的 `work_dir`。相对文件路径基于该目录解析；未设置目录时使用进程当前目录，绝对路径按原值使用。`work_dir()` 返回 `Option<&Path>`。当前运行时直接执行本地操作，不会根据 `Sandbox` 标识创建沙箱。

## 操作方法

| 方法 | 参数和返回值 |
| --- | --- |
| `read_file(path, encoding).await` | 返回 `Result<ReadFileOutcome, BaseError>`；当前忽略 `encoding`，按 UTF-8 有损解码 |
| `write_file(path, content).await` | `content` 为 `String`；自动创建父目录并覆盖写入，返回 `Result<WriteFileOutcome, BaseError>` |
| `write_file_sync(path, content)` | 同步写入版本，返回值与异步版本相同 |
| `list_files(path, recursive, max_depth).await` | 返回 `Result<Vec<FileEntry>, BaseError>` |
| `search_files(path, pattern).await` | 使用 glob 匹配文件名或路径，递归深度上限为 8，返回 `Result<Vec<FileEntry>, BaseError>` |
| `execute_code(code, language, timeout_secs).await` | 支持 Python 和 JavaScript，依赖本机 `python` / `node`，返回 `Result<CodeOutcome, BaseError>` |
| `execute_cmd(command, cwd, timeout_secs).await` | 通过 `sh -c` 执行，`cwd: Option<&str>` 可覆盖工作目录，返回 `Result<CmdOutcome, BaseError>` |

代码与命令方法的超时由各次调用的 `timeout_secs: u64` 指定，最少按 1 秒执行。空文件读写路径、空代码、空命令、不支持的语言、I/O 或子进程错误以及超时会返回 `SysOperationError`；子进程正常结束但退出码非零时，结果仍为 `Ok`，调用方通过 `exit_code` 判断。

## 样例

```rust
use openjiuwen_core::sys_operation::{
    LocalWorkConfig, OperationMode, SysOperationCard, SysOperationRuntime,
};

fn main() {
    let config = LocalWorkConfig::new(Some("workspace"));
    let card = SysOperationCard::new(OperationMode::Local, config.to_json());
    let runtime = SysOperationRuntime::new(card);
    assert_eq!(runtime.work_dir(), Some(std::path::Path::new("workspace")));
}
```

模块根门面已经隐藏 `card`、`config`、`runtime` 的内部路径；使用方应通过 `openjiuwen_core::sys_operation::*` 导入。
