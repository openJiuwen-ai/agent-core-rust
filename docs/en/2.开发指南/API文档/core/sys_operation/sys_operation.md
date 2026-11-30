# openjiuwen_core::sys_operation

[Module overview](../sys_operation.README.md)

Source: `crates/core/src/sys_operation/`. This module provides system operation cards and a local execution runtime for controlled code, command, and filesystem operations.

| API | Purpose |
| --- | --- |
| `OperationMode` | `Local` and `Sandbox` mode identifiers |
| `SysOperationCard` | System operation `id`, `mode`, and `work_config` |
| `LocalWorkConfig` | Local working directory configuration with `work_dir: Option<String>` |
| `SysOperationRuntime` | Run code/commands and read/write files |
| `CodeOutcome`, `CmdOutcome` | Code and command results |
| `ReadFileOutcome`, `WriteFileOutcome` | File read/write results |
| `FileEntry` | File listing item |

## Configuration and construction

`LocalWorkConfig::new(work_dir: Option<&str>)` creates the working directory configuration. `to_json()` converts it to the JSON consumed by `SysOperationCard`. `SysOperationCard::new(mode, work_config)` generates a UUID string for `id`.

`SysOperationRuntime::new(card)` reads `work_dir` from the card. Relative file paths resolve against that directory; without it, they use the process working directory. Absolute paths are used as supplied. `work_dir()` returns `Option<&Path>`. The current runtime executes local operations directly; the `Sandbox` identifier does not create a sandbox.

## Operations

| Method | Parameters and return value |
| --- | --- |
| `read_file(path, encoding).await` | Returns `Result<ReadFileOutcome, BaseError>`; currently ignores `encoding` and decodes as UTF-8 with replacement characters |
| `write_file(path, content).await` | Takes `content: String`; creates parent directories and overwrites the file, returning `Result<WriteFileOutcome, BaseError>` |
| `write_file_sync(path, content)` | Synchronous write with the same return type |
| `list_files(path, recursive, max_depth).await` | Returns `Result<Vec<FileEntry>, BaseError>` |
| `search_files(path, pattern).await` | Matches file names or paths with a glob pattern, with recursion capped at depth 8; returns `Result<Vec<FileEntry>, BaseError>` |
| `execute_code(code, language, timeout_secs).await` | Supports Python and JavaScript through local `python` / `node` executables; returns `Result<CodeOutcome, BaseError>` |
| `execute_cmd(command, cwd, timeout_secs).await` | Runs through `sh -c`; `cwd: Option<&str>` overrides the working directory; returns `Result<CmdOutcome, BaseError>` |

Code and command timeouts are supplied per call as `timeout_secs: u64`, with a minimum of 1 second. Empty read/write paths, empty code or commands, unsupported languages, I/O or subprocess failures, and timeouts return `SysOperationError`. A completed subprocess with a nonzero exit code still returns `Ok`; inspect `exit_code` to determine success.

## Example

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

The root facade hides the internal `card`, `config`, and `runtime` paths. Import through `openjiuwen_core::sys_operation`.
