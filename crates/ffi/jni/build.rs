//! 构建指纹（build id）：把「本次编译所针对的 openjiuwen-core 源码身份」烙进本 .so。
//!
//! 背景：memory AAR（libjiuwen_memory_jni.so）与 core AAR（libjiuwenrust_jni.so）
//! 各自静态链接一份 openjiuwen-core。跨 .so 传递 `Arc<LongTermMemory>` 裸指针时，
//! 两侧对该类型的内存布局必须一致，否则 `Arc::from_raw` 是未定义行为。两侧 AAR
//! 若取自不同 commit / 不同源码状态，布局就可能不一致——本指纹即用于在 rail
//! 装配时拒绝这种错配（比对失败返回配置错误，绝不进入 from_raw）。
//!
//! 指纹构成：`<workspace version>-<target_os>-<target_arch>-<sha256 前 16 hex>`。
//! 哈希输入（相对路径与内容都参与，按路径排序）：workspace 根 Cargo.toml、
//! Cargo.lock、crates/core/Cargo.toml、crates/core/src/**.rs。core 任何源码或
//! 依赖解析变动都会使两侧指纹同时变化；错配批次在 attach 时被保守拒绝——
//! 宁可要求两 AAR 同批重建，也不冒布局错配风险。
//!
//! 刻意**不含**本 crate 的 feature 集合：两个 AAR 的 core feature 面故意不同
//! （memory 桥启用 store-net，主线 cockipt 档不启用），纳入会恒拒绝；跨桥类型
//! `LongTermMemory` 的字段经核实无任何 feature 门控，feature 差异不改变其布局。
//! 即本指纹保证「同源同解析」，不试图证明任意 feature 组合间的 ABI 兼容。
//!
//! 本文件同时存在于 crates/ffi/jni 与 crates/ffi/jni-memory，**两份必须逐字节
//! 一致**，保证同一份 core 源码在两侧算出同一指纹。

use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // 本 crate 位于 <root>/crates/ffi/<crate>；workspace 根与 core crate 按此推出。
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let root = manifest
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .expect("ffi crate must live at <workspace>/crates/ffi/<crate>")
        .to_path_buf();
    let core = root.join("crates/core");

    // 指纹输入：workspace 根 Cargo.toml、Cargo.lock、core/Cargo.toml 与 core 全部源码。
    let mut inputs = vec![
        root.join("Cargo.toml"),
        root.join("Cargo.lock"),
        core.join("Cargo.toml"),
    ];
    collect_sources(&core.join("src"), &mut inputs);
    inputs.sort();

    let mut hasher = Sha256::new();
    for path in &inputs {
        let relative = path.strip_prefix(&root).unwrap_or(path);
        // 路径参与哈希：同名内容挪位置或文件删除同样视为源码状态变化。
        hasher.update(relative.to_string_lossy().as_bytes());
        hasher.update([0]);
        let bytes = fs::read(path)
            .unwrap_or_else(|error| panic!("build id: cannot read {}: {error}", path.display()));
        hasher.update(&bytes);
        hasher.update([0]);
    }

    // 版本取本 crate 的 CARGO_PKG_VERSION（version.workspace = true，两个 ffi crate
    // 与 core 共用 workspace 版本，天然一致）。
    let build_id = format!(
        "{}-{}-{}-{}",
        std::env::var("CARGO_PKG_VERSION").unwrap_or_default(),
        std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default(),
        std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default(),
        hex16(&hasher.finalize()),
    );
    println!("cargo:rustc-env=OPENJIUWEN_CORE_BUILD_ID={build_id}");
    // 指纹输入变化时重算（对目录的监听递归生效）。
    println!("cargo:rerun-if-changed={}", root.join("Cargo.toml").display());
    println!("cargo:rerun-if-changed={}", root.join("Cargo.lock").display());
    println!("cargo:rerun-if-changed={}", core.join("Cargo.toml").display());
    println!("cargo:rerun-if-changed={}", core.join("src").display());
}

/// 递归收集 core/src 下全部 .rs 文件（测试代码也在内——保守方向）。
fn collect_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => panic!("build id: cannot walk {}: {error}", dir.display()),
    };
    for entry in entries {
        let entry = entry.expect("build id: directory entry");
        let path = entry.path();
        if path.is_dir() {
            collect_sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// sha256 摘要前 8 字节 → 16 位 hex（64 位碰撞域对「不同批次误配」检测足够）。
fn hex16(digest: &[u8]) -> String {
    digest.iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}
