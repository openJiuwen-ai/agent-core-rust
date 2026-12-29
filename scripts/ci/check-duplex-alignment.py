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
DUPLEX_AGENT = SOURCES / "duplex_agent"
JAVA_ROOT = "openjiuwen_extension"
PACKAGE = "/src/main/java/com/openjiuwen/core/"
COUNTS = {"duplex": 32, "foundation": 35, "protocol": 67}
# Java 的 foundation 子工程跨越多个 Rust 模块。按包校验归属，避免把同目录的
# 其他 Rust 源文件也算进这份清单。
FOUNDATION_PACKAGES = {
    "common/llm_task_scope": "common",
    "logging": "common/logging",
    "context": "context",
    "controller/schema": "controller/schema",
    "foundation/llm": "models",
    "foundation/llm/http": "models/http",
    "foundation/llm/model_clients": "models/model_clients",
    "singleagent/rail": "agent_base/rail",
}

# 接入层按职责对应。一个 Rust 模块可由多个 Java 类承担，保留公共层的逐文件校验。
HOST_UNITS = {
    "agent/Invocation": ("base",),
    "agent/DuplexReActAgent": ("mod", "config"),
    "agent/DuplexTurn": ("mod",),
    "agent/DuplexStream": ("mod",),
    "agent/react/ReactRuntimeConfig": ("config",),
    "agent/DuplexModelPort": ("inference",),
    "agent/DuplexPorts": ("context", "inference"),
    "agent/DuplexHistory": ("context", "checkpoint", "checkpoint/codec"),
    "agent/DuplexToolPort": ("tools",),
    "agent/DuplexLocalTools": ("tools",),
    "agent/DuplexAgentTurnRuntime": ("turns",),
    "voice/DuplexVoiceRuntime": ("mod", "types"),
    "voice/VoiceTurnRuntime": ("voice_turn_runtime",),
    "voice/VoiceAgentTurnExecutor": ("voice_agent_turn_executor", "registry"),
    "voice/VoiceContext": ("registry",),
    "voice/voice/CompactToolCallParser": ("parser",),
    "voice/voice/HttpAudioFcClient": ("http_audio_fc_client",),
    "voice/voice/VoiceTypes": ("types",),
}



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
    if base == Path("foundation"):
        package = source.parent.as_posix()
        if package not in FOUNDATION_PACKAGES:
            raise ValueError(f"未指定 Rust 模块的 Java 包 {package}")
        directory = SOURCES / FOUNDATION_PACKAGES[package]
        # 保留 OpenAI 客户端的私有子模块及既有的 openai 模块拼写。
        if source.name == "EngineBackedOpenAiCompatibleModelClient.java":
            directory /= "openai_client"
        elif source.name == "ModelCallIdAwareOpenAiCompatibleModelClient.java":
            name = "model_call_id_aware_openai_compatible_model_client"
        return directory / f"{name}.rs"
    return DUPLEX_AGENT / base / source.parent / f"{name}.rs"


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
            counts[Path(source).relative_to(JAVA_ROOT).parts[0]] += 1
            if not target.is_file():
                errors.append(f"缺少 Rust 源码 {target}")
                continue
            code = target.read_text(encoding="utf-8")
            if not code.strip() or re.search(r"\b(?:todo|unimplemented)!\s*\(", code):
                errors.append(f"存在空文件或占位实现 {target}")
    if counts != COUNTS:
        errors.append(f"模块统计偏离 {dict(counts)}")
    # 根目录只保留公开入口文件。嵌套在 Java 映射路径里的 duplexagent 是合法包名。
    for name in ("duplexagent", "duplex_host", "duplex", "protocol"):
        if (SOURCES / name).exists():
            errors.append(f"检测到旧版双工源码目录 src/{name}/，会话和协议应放在 src/duplex_agent/ 下")
    if (SOURCES / "foundation").exists():
        errors.append("共享组件应放在各自的 Rust 模块中，不能恢复 src/foundation/ 目录")
    # 只有 duplex 与 protocol 保留 Java 的目录结构。端侧模型和语音独立校验。
    extensions = (DUPLEX_AGENT / "duplex/agent", DUPLEX_AGENT / "duplex/voice")
    rust_files = {
        path
        for path in DUPLEX_AGENT.rglob("*.rs")
        if path.name != "mod.rs"
        and not any(path.is_relative_to(root) for root in extensions)
    }
    for path in sorted(rust_files - rust):
        errors.append(f"Rust 主源码未映射 {path.relative_to(ROOT)}")
    host_java, host_rust = set(), set()
    for name, modules in HOST_UNITS.items():
        layer, unit = name.split("/", 1)
        host_java.add(f"{JAVA_ROOT}/duplex/{layer}{PACKAGE}duplexagent/{unit}.java")
        host_rust.update(DUPLEX_AGENT / "duplex" / layer / f"{module}.rs" for module in modules)
    host_files = {path for root in extensions for path in root.rglob("*.rs") if path.name != "tests.rs"}
    errors.extend(compare(host_rust, host_files, "Rust 接入层主源码"))
    if args.java_root:
        observed = {
            path.relative_to(args.java_root).as_posix()
            for module in COUNTS
            for path in (args.java_root / JAVA_ROOT / module).rglob("*.java")
            if "/src/main/java/" in path.as_posix()
        }
        errors.extend(compare(java | host_java, observed, "Java 主源码"))
    if args.check_build:
        inputs = cargo_inputs()
        expected = rust | host_rust | {SOURCES / "duplex_agent.rs"}
        errors.extend(compare({path.resolve() for path in expected}, inputs, "rustc 输入", exact=False))
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"{len(java)} Java ↔ {len(rust)} Rust  {dict(counts)}")
    print(f"接入层 {len(host_java)} Java ↔ {len(host_rust)} Rust（按职责）")
    rust_counts = Counter(
        "/".join(path.relative_to(SOURCES).parts[:2]) if path.is_relative_to(DUPLEX_AGENT)
        else path.relative_to(SOURCES).parts[0]
        for path in rust
    )
    print(f"Rust 源码目录 {dict(sorted(rust_counts.items()))}")
    if args.java_root:
        print("Java 主源码清单一致")
    if args.check_build:
        print(f"同一次 cargo check 包含全部 {len(expected)} 个 Rust 文件（含双工入口）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
