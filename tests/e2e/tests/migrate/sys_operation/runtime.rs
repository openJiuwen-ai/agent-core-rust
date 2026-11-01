//! 迁移自 Java `local/LocalFsOperationTest.java`、`local/LocalCodeOperationTest.java`
//! 与 `local/LocalShellOperationTest.java` 中可映射到 Rust `SysOperationRuntime`
//! 的基础用例。
//!
//! Rust `SysOperationRuntime` 是 Java `SysOperation` 门面 + `LocalFsOperation` /
//! `LocalCodeOperation` / `LocalShellOperation` 的精简合并：
//! `read_file` / `write_file` / `write_file_sync` / `list_files` / `search_files`
//! / `execute_code` / `execute_cmd`。出错统一返回 `BaseError`
//! （`StatusCode::SysOperationError`），因此断言错误状态码为该值（Java 侧为
//! 各自更细的 `SYS_OPERATION_FS/CODE/SHELL_EXECUTION_ERROR`）。
//!
//! 依赖真实解释器/Shell 的用例（python、sh）按可用性门控：不可用时直接返回，
//! 等价 Java `Assumptions.assumeTrue` 跳过。

use std::path::PathBuf;

use openjiuwen_core::common::exception::StatusCode;
// —— 2026-10-11（C02 门面收窄）：子模块转 `pub(crate)`，改为根平铺路径 ——
use openjiuwen_core::sys_operation::{OperationMode, SysOperationCard, SysOperationRuntime};

// ==================== 测试辅助 ====================

fn make_runtime(work_dir: &str) -> SysOperationRuntime {
    let card = SysOperationCard::new(
        OperationMode::Local,
        serde_json::json!({"work_dir": work_dir}),
    );
    SysOperationRuntime::new(card)
}

fn temp_work_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sysop_migrate_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn python_available() -> bool {
    std::process::Command::new("python")
        .arg("-c")
        .arg("pass")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn sh_available() -> bool {
    std::process::Command::new("sh")
        .arg("-c")
        .arg("true")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

// ==================== 文件读写（LocalFsOperationTest）====================

#[tokio::test]
async fn write_then_read_roundtrip() {
    // Java `testBasicWriteAndRead`。
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());
    let content = "Hello, world!\nLine 2";

    let wr = rt.write_file("test_basics.txt", content.to_string()).await.unwrap();
    assert_eq!(wr.mode, "overwrite");
    assert_eq!(wr.size, content.len());

    let rr = rt.read_file("test_basics.txt", "utf-8").await.unwrap();
    assert_eq!(rr.content, content);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn write_file_creates_parent_directories() {
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    rt.write_file("sub/dir/file.txt", "nested".to_string()).await.unwrap();
    let rr = rt.read_file("sub/dir/file.txt", "utf-8").await.unwrap();
    assert_eq!(rr.content, "nested");
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn write_file_sync_roundtrip() {
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let wr = rt.write_file_sync("sync.txt", "sync content".to_string()).unwrap();
    assert_eq!(wr.size, "sync content".len());

    let rr = rt.read_file("sync.txt", "utf-8").await.unwrap();
    assert_eq!(rr.content, "sync content");
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn read_file_non_existent_returns_error() {
    // Java `testReadNonExistentFile`。
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let err = rt.read_file("nonexistent.txt", "utf-8").await.unwrap_err();
    assert_eq!(err.status(), StatusCode::SysOperationError);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn read_file_empty_path_returns_error() {
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let err = rt.read_file("", "utf-8").await.unwrap_err();
    assert_eq!(err.status(), StatusCode::SysOperationError);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn write_file_empty_path_returns_error() {
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let err = rt.write_file("", "x".to_string()).await.unwrap_err();
    assert_eq!(err.status(), StatusCode::SysOperationError);
    std::fs::remove_dir_all(&dir).ok();
}

// ==================== 目录列举（LocalFsOperationTest）====================

#[tokio::test]
async fn list_files_non_recursive() {
    // Java `testListFilesBasic`（非递归）。
    let dir = temp_work_dir();
    std::fs::write(dir.join("file1.txt"), "Content 1").unwrap();
    std::fs::create_dir_all(dir.join("dir1")).unwrap();
    std::fs::write(dir.join("dir1").join("file2.txt"), "Content 2").unwrap();
    let rt = make_runtime(dir.to_str().unwrap());

    let entries = rt.list_files(".", false, 8).await.unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"file1.txt"));
    assert!(names.contains(&"dir1"));
    // 非递归不进入子目录。
    assert!(!names.contains(&"file2.txt"));
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn list_files_recursive() {
    // Java `testListFilesRecursive`。
    let dir = temp_work_dir();
    std::fs::create_dir_all(dir.join("dir1").join("subdir1")).unwrap();
    std::fs::write(dir.join("file1.txt"), "Content 1").unwrap();
    std::fs::write(dir.join("dir1").join("file2.txt"), "Content 2").unwrap();
    std::fs::write(dir.join("dir1").join("subdir1").join("file3.txt"), "Content 3").unwrap();
    let rt = make_runtime(dir.to_str().unwrap());

    let entries = rt.list_files(".", true, 8).await.unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"file1.txt"));
    assert!(names.contains(&"file2.txt"));
    assert!(names.contains(&"file3.txt"));
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn list_files_empty_dir_returns_empty() {
    // Java `testListFilesEmptyDir`。
    let dir = temp_work_dir();
    std::fs::create_dir_all(dir.join("empty_dir")).unwrap();
    let rt = make_runtime(dir.to_str().unwrap());

    let entries = rt.list_files("empty_dir", false, 8).await.unwrap();
    assert!(entries.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

// ==================== 文件搜索（LocalFsOperationTest）====================

#[tokio::test]
async fn search_files_matches_pattern() {
    // Java `testSearchTxtFiles`。
    let dir = temp_work_dir();
    std::fs::write(dir.join("test1.txt"), "Content 1").unwrap();
    std::fs::write(dir.join("test2.txt"), "Content 2").unwrap();
    std::fs::write(dir.join("data1.csv"), "CSV").unwrap();
    std::fs::create_dir_all(dir.join("subdir")).unwrap();
    std::fs::write(dir.join("subdir").join("test3.txt"), "Content 3").unwrap();
    let rt = make_runtime(dir.to_str().unwrap());

    let entries = rt.search_files(".", "*.txt").await.unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"test1.txt"));
    assert!(names.contains(&"test2.txt"));
    assert!(names.contains(&"test3.txt"));
    assert!(!names.contains(&"data1.csv"));
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn search_files_no_match_returns_empty() {
    // Java `testSearchNoMatch`。
    let dir = temp_work_dir();
    std::fs::write(dir.join("test.txt"), "Content").unwrap();
    let rt = make_runtime(dir.to_str().unwrap());

    let entries = rt.search_files(".", "*.xyz").await.unwrap();
    assert!(entries.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn search_files_empty_pattern_returns_error() {
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let err = rt.search_files(".", "").await.unwrap_err();
    assert_eq!(err.status(), StatusCode::SysOperationError);
    std::fs::remove_dir_all(&dir).ok();
}

// ==================== 代码执行（LocalCodeOperationTest）====================

#[tokio::test]
async fn execute_code_empty_returns_error() {
    // Java `testExecuteEmptyCode`：Rust 侧仅真正为空串时返回错误（`code.is_empty()`），
    // 空白串（如 "   "）会正常执行返回 exit 0。此处按 Rust 语义只断言空串报错。
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let err = rt.execute_code("", "python", 300).await.unwrap_err();
    assert_eq!(err.status(), StatusCode::SysOperationError);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn execute_code_unsupported_language_returns_error() {
    // Java `testExecuteUnsupportedLanguage`。
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    for lang in ["java", "c++", "ruby", "go"] {
        let err = rt.execute_code("print('test')", lang, 300).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::SysOperationError);
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn execute_code_python_success() {
    // Java `testExecutePythonCodeSuccess`（按 python 可用性门控）。
    if !python_available() {
        return;
    }
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let code = "print('Hello, Python!'); x = 1 + 2; print(x)";
    let outcome = rt.execute_code(code, "python", 300).await.unwrap();
    assert_eq!(outcome.exit_code, Some(0));
    assert_eq!(outcome.language, "python");
    assert!(outcome.stdout.contains("Hello, Python!"));
    assert!(outcome.stdout.contains("3"));
    std::fs::remove_dir_all(&dir).ok();
}

// ==================== Shell 执行（LocalShellOperationTest）====================

#[tokio::test]
async fn execute_cmd_empty_command_returns_error() {
    // Java `testShellEmptyCommand`。
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let err = rt.execute_cmd("", None, 300).await.unwrap_err();
    assert_eq!(err.status(), StatusCode::SysOperationError);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn execute_cmd_success() {
    // Java `testShellBasicEcho`（按 sh 可用性门控；Rust 用 `sh -c` 执行）。
    if !sh_available() {
        return;
    }
    let dir = temp_work_dir();
    let rt = make_runtime(dir.to_str().unwrap());

    let outcome = rt.execute_cmd("echo hello world", None, 300).await.unwrap();
    assert_eq!(outcome.exit_code, Some(0));
    assert!(outcome.stdout.trim().contains("hello world"));
    std::fs::remove_dir_all(&dir).ok();
}