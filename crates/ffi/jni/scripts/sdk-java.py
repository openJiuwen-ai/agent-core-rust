#!/usr/bin/env python3
"""独立的 WSL 金标入口。切换四个目标服务及金标组件测试的外部内核依赖。"""

import json
import os
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent
SETTINGS = json.loads((ROOT / "runtime.json").read_text(encoding="utf-8"))
BBP = Path(SETTINGS["bbp"])


def golden(args):
    # 只在当前运行及子进程中选择本地内核，退出后不修改终端环境。
    os.environ["JAVA_BIN"] = str(ROOT / "java-rust")
    os.environ["JIUWEN_JAVA_HOME"] = str(ROOT / "jdk")
    os.environ["PATH"] = str(ROOT / "bin") + os.pathsep + os.environ["PATH"]
    script = BBP / "test/catalog-suite/scripts/golden_wsl.sh"
    os.execvp("bash", ["bash", str(script), *args])


def project_pom(args):
    # 主判据在 SDK 目录执行，契约用例从 BBP 根目录通过 -f 选择工程。
    for i, arg in enumerate(args):
        if arg in ("-f", "--file") and i + 1 < len(args):
            project = Path(args[i + 1])
            break
        if arg.startswith(("-f=", "--file=")):
            project = Path(arg.split("=", 1)[1])
            break
    else:
        project = Path.cwd()
    return (project / "pom.xml" if project.is_dir() else project).resolve()


def maven(args):
    # 在原始测试模块和原报告目录运行。证据仍然由金标执行器检查时效和方法名。
    project = project_pom(args)
    targets = {
        BBP / "AgentCommonSDK/pom.xml",
        BBP / "mock_services/sa-service/pom.xml",
        BBP / "openjiuwen_extension/pom.xml",
    }
    if project in targets and any(arg.startswith("-Dtest=") for arg in args):
        # 源码模块本身仍参与单测，外部内核依赖还包括扩展直接引用的上游坐标。
        excludes = SETTINGS["exclude"] + ",com.openjiuwen:agent-core-java"
        args = [
            f"-Dmaven.repo.local={ROOT / 'repository'}",
            f"-Dmaven.repo.local.tail={SETTINGS['cache']}",
            f"-Dmaven.test.dependency.excludes={excludes}",
            f"-Dmaven.test.additionalClasspath={ROOT / SETTINGS['kernel']}",
            *args,
        ]
    os.execv(SETTINGS["maven"], [SETTINGS["maven"], *args])


def java(args):
    if "-jar" in args:
        index = args.index("-jar") + 1
        if index < len(args):
            name = Path(args[index]).name
            if re.fullmatch(r"(?:sa|media|navi|carcontrol)-service-main-[\w.-]+\.jar", name):
                replacement = ROOT / name
                if not replacement.is_file():
                    sys.exit(f"Missing JNI service package: {replacement}")
                print(f"[agent-core-rust] {replacement}", file=sys.stderr, flush=True)
                args[index] = str(replacement)
                if name.startswith("carcontrol-") and os.environ.get("CATALOG_SESSION_DIR"):
                    # 车控默认前缀以冒号结尾，金标会话读取器需要用短横线分隔日志正文。
                    os.environ.setdefault(
                        "LOGGING_PATTERN_CONSOLE",
                        "%d{yyyy-MM-dd HH:mm:ss.SSSXXX} %-5level [%thread] %logger{40} - %msg%n",
                    )
                if name.startswith("media-") and any(
                        arg.startswith("-javaagent:") and "=poll:" in arg for arg in args[:index]):
                    args.insert(0, "-Dopenjiuwen.catalog.poll=true")
    os.execv(SETTINGS["java"], [SETTINGS["java"], *args])


if __name__ == "__main__":
    entry = {"golden-rust": golden, "mvn": maven}.get(Path(sys.argv[0]).name, java)
    entry(sys.argv[1:])
