#!/usr/bin/env python3
"""核对 Duplex Java 主源码清单、Rust 路径和可选的 Cargo 编译输入。"""

import argparse
import csv
import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "docs/architecture/duplex-java-rust.csv"
SOURCES = ROOT / "crates/core/src"
JAVA_ROOT = "openjiuwen_extension"
PACKAGE = "/src/main/java/com/openjiuwen/core/"
COUNTS = {"duplex": 30, "foundation": 35, "protocol": 67}


def rust_path(java):
    module, separator, unit = java.partition(PACKAGE)
    if not separator or not module.startswith(JAVA_ROOT + "/"):
        raise ValueError(f"Java 包路径不匹配 {java}")
    base = Path(module.removeprefix(JAVA_ROOT + "/"))
    source = Path(unit)
    if base.is_absolute() or source.is_absolute() or ".." in (*base.parts, *source.parts):
        raise ValueError(f"无效源码路径 {java}")
    if source.suffix != ".java" or not base.parts or base.parts[0] not in COUNTS:
        raise ValueError(f"超出 Duplex 清单范围 {java}")
    name = source.stem
    name = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", name)
    name = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", name).lower()
    return SOURCES / base / source.parent / f"{name}.rs"


def compare(expected, actual, label, exact=True):
    errors = []
    for path in sorted(expected - actual):
        errors.append(f"{label} 缺失 {path}")
    if exact:
        for path in sorted(actual - expected):
            errors.append(f"{label} 未映射 {path}")
    return errors


def cargo_inputs():
    # 从本次 Cargo 返回的 rmeta 定位完整 dep-info，不能混合多次构建或旧目标。
    command = [
        "cargo", "check", "--locked", "-p", "openjiuwen-core",
        "--no-default-features", "--features", "duplex_agent,models-openai,models-custom",
        "--message-format=json",
    ]
    check = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, text=True, encoding="utf-8")
    dep_info = None
    for line in check.stdout.splitlines():
        event = json.loads(line)
        if event.get("reason") == "compiler-message" and event["message"]["level"] == "error":
            print(event["message"]["rendered"], file=sys.stderr)
        if event.get("reason") != "compiler-artifact" or event["target"]["name"] != "openjiuwen_core":
            continue
        for name in event["filenames"]:
            path = Path(name)
            if path.suffix == ".rmeta":
                dep_info = path.with_name(path.stem.removeprefix("lib") + ".d")
    check.check_returncode()
    if dep_info is None:
        raise ValueError("找不到 openjiuwen_core 编译清单")
    paths = set()
    for line in dep_info.read_text(encoding="utf-8").splitlines():
        if line.endswith(".rs:"):
            paths.add((ROOT / line[:-1].replace(r"\ ", " ")).resolve())
    return paths


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--java-root", type=Path, help="包含 openjiuwen_extension 的 Java 项目根目录")
    parser.add_argument("--check-build", action="store_true", help="执行 cargo check 并比对 rustc 真实输入")
    args = parser.parse_args()
    errors = []
    java, rust = set(), set()
    counts = Counter()
    with MANIFEST.open(encoding="utf-8", newline="") as manifest:
        reader = csv.DictReader(manifest)
        if reader.fieldnames != ["java", "rust"]:
            raise ValueError("CSV 列必须为 java,rust")
        for row in reader:
            source = row["java"]
            target = rust_path(source)
            if target.relative_to(ROOT).as_posix() != row["rust"]:
                errors.append(f"路径偏离 {source} → {row['rust']}")
            if source in java or target in rust:
                errors.append(f"重复映射 {source}")
            java.add(source)
            rust.add(target)
            counts[target.relative_to(SOURCES).parts[0]] += 1
            if not target.is_file():
                errors.append(f"缺少 Rust 源码 {target}")
                continue
            code = target.read_text(encoding="utf-8")
            if not code.strip() or re.search(r"\b(?:todo|unimplemented)!\s*\(", code):
                errors.append(f"存在空文件或占位实现 {target}")
    if counts != COUNTS:
        errors.append(f"模块统计偏离 {dict(counts)}")
    # 根目录只保留公开入口文件。嵌套在 Java 映射路径里的 duplexagent 是合法包名。
    for name in ("duplexagent", "duplex_host"):
        if (SOURCES / name).exists():
            errors.append(f"检测到旧版双工源码目录 {name}，宿主能力应放在 duplex/ 下")
    # 端侧模型和语音没有对应的 Java 主源码，独立校验。其余目录仍要求逐文件对齐。
    extensions = (SOURCES / "duplex/runtime", SOURCES / "duplex/voice")
    rust_files = {
        path
        for module in COUNTS
        for path in (SOURCES / module).rglob("*.rs")
        if path.name != "mod.rs"
        and not any(path.is_relative_to(root) for root in extensions)
    }
    for path in sorted(rust_files - rust):
        errors.append(f"Rust 主源码未映射 {path.relative_to(ROOT)}")
    if args.java_root:
        observed = {
            path.relative_to(args.java_root).as_posix()
            for module in COUNTS
            for path in (args.java_root / JAVA_ROOT / module).rglob("*.java")
            if "/src/main/java/" in path.as_posix()
        }
        errors.extend(compare(java, observed, "Java 主源码"))
    if args.check_build:
        inputs = cargo_inputs()
        errors.extend(compare({path.resolve() for path in rust}, inputs, "rustc 输入", exact=False))
        # 仅比对 CSV 会漏掉错误地断开宿主或语音入口的情况。
        for entry in ("duplexagent.rs", "duplex/runtime/mod.rs", "duplex/runtime/turns.rs",
                      "duplex/runtime/inference.rs", "duplex/runtime/tools.rs",
                      "duplex/voice/mod.rs", "duplex/voice/voice_turn_runtime.rs",
                      "duplex/voice/voice_agent_turn_executor.rs"):
            if (SOURCES / entry).resolve() not in inputs:
                errors.append(f"rustc 未编译双工入口 {entry}")
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"{len(java)} Java ↔ {len(rust)} Rust  {dict(counts)}")
    if args.java_root:
        print("Java 主源码清单一致")
    if args.check_build:
        print(f"同一次 cargo check 包含全部 {len(rust)} 个 Rust 文件")
    return 0


if __name__ == "__main__":
    sys.exit(main())
