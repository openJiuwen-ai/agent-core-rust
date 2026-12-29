#!/usr/bin/env python3
"""在临时副本校验 AgentCommonSDK 二进制及源码兼容性，并可打包 WSL 金标服务。"""

import argparse
from collections import Counter
import csv
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from zipfile import ZipFile

JNI = Path(__file__).resolve().parents[1]
WORKSPACE = JNI.parents[2]
OUTPUT = JNI / "target" / "agent-common-sdk"
SERVICES = ("sa-service", "media-service", "navi-service", "carcontrol-service")
LEGACY = ("agent-core-java-cockpit", "agent-core-java")
NS = "{http://maven.apache.org/POM/4.0.0}"
ET.register_namespace("", NS[1:-1])


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def exactly_one(paths, label):
    values = list(paths)
    require(len(values) == 1, f"Expected one {label}, found {len(values)}")
    return values[0]


def run(command, cwd, log):
    env = {**os.environ, "NO_PROXY": "127.0.0.1,localhost", "no_proxy": "127.0.0.1,localhost"}
    with log.open("w", encoding="utf-8") as stream:
        process = subprocess.run(command, cwd=cwd, stdout=stream, stderr=subprocess.STDOUT, env=env)
    if process.returncode:
        errors = log.read_text(encoding="utf-8", errors="replace").splitlines()
        print("\n".join([line for line in errors if line.startswith("[ERROR]")][:12] or errors[-12:]),
              file=sys.stderr)
        raise RuntimeError(f"{command[0]} exited with {process.returncode} ({log.name})")


def stage(root, workspace, services):
    # 只复制当前工作树中受版本控制的文件，不复制 target、密钥和本地环境配置。
    paths = ["AgentCommonSDK", "openjiuwen_extension", "test/architecture/fixtures",
             ":(glob)mock_services/**/*.java", ":(glob)mock_services/**/pom.xml"]
    if services:
        paths += [f"mock_services/{service}" for service in SERVICES]
        paths += ["test/catalog-suite/fixtures/session", "test/catalog-suite/scripts/session_probe.sh"]
    files = subprocess.check_output(["git", "ls-files", "-z", "--", *paths], cwd=root)
    for name in os.fsdecode(files).split("\0"):
        source = root / name
        if not name or source.is_symlink() or not source.is_file():
            continue
        dest = workspace / name
        dest.parent.mkdir(exist_ok=True, parents=True)
        shutil.copy2(source, dest)


def coordinate(pom, artifact):
    candidates = [dep for dep in pom.iter(NS + "dependency")
                  if dep.findtext(NS + "artifactId") == artifact]
    item = exactly_one(candidates, artifact)
    group = item.findtext(NS + "groupId")
    version = item.findtext(NS + "version")
    if version and version.startswith("$" + "{"):
        version = pom.findtext(NS + "properties/" + NS + version[2:-1])
    return group, version


def add_artifact(repo, group, name, version, jar, pom):
    folder = repo / group.replace(".", "/") / name / version
    folder.mkdir(exist_ok=True, parents=True)
    shutil.copy2(pom, folder / f"{name}-{version}.pom")
    shutil.copy2(jar, folder / f"{name}-{version}.jar")


def configure_runtime(pom, excludes, jar):
    # 保留 SDK 自身 POM 声明及编译类路径。仅切换测试 JVM 的运行时类路径。
    tree = ET.parse(pom)
    plugin = exactly_one((p for p in tree.iter(NS + "plugin")
                          if p.findtext(NS + "artifactId") == "maven-surefire-plugin"), "Surefire plugin")
    config = plugin.find(NS + "configuration")
    if config is None:
        config = ET.SubElement(plugin, NS + "configuration")
    deps = ET.SubElement(config, NS + "classpathDependencyExcludes")
    for group, artifact in excludes:
        ET.SubElement(deps, NS + "classpathDependencyExclude").text = f"{group}:{artifact}"
    paths = ET.SubElement(config, NS + "additionalClasspathElements")
    ET.SubElement(paths, NS + "additionalClasspathElement").text = str(jar)
    tree.write(pom, encoding="utf-8", xml_declaration=True)


def configure_source(pom, version):
    # 独立进行仅依赖 JNI 的源码编译，保留 SDK 设置的日志提供者排除项。
    tree = ET.parse(pom)
    # JNI 已提供宿主队列。源码核验中不能留下 Java 扩展提供的同名 class。
    dependencies = tree.getroot().find(NS + "dependencies")
    for item in list(dependencies):
        if (item.findtext(NS + "groupId"), item.findtext(NS + "artifactId")) == ("com.openjiuwen", "duplex-host"):
            dependencies.remove(item)
    dep = exactly_one((d for d in tree.iter(NS + "dependency")
                       if d.findtext(NS + "artifactId") == LEGACY[0]), LEGACY[0])
    dep.find(NS + "groupId").text = "com.openjiuwen"
    dep.find(NS + "artifactId").text = "agent-core-rust"
    tag = dep.find(NS + "version")
    if tag is None:
        tag = ET.SubElement(dep, NS + "version")
    tag.text = version
    tree.write(pom, encoding="utf-8", xml_declaration=True)


def verify_reports(sdk, jar):
    totals = [0, 0, 0, 0]
    modules = set()
    for report in sorted(sdk.glob("*/target/surefire-reports/TEST-*.xml")):
        suite = ET.parse(report).getroot()
        for i, key in enumerate(("tests", "failures", "errors", "skipped")):
            totals[i] += int(suite.get(key, 0))
        cp = suite.find("./properties/property[@name='java.class.path']")
        require(cp is not None, f"No classpath in {report.name}")
        paths = [Path(item) for item in cp.get("value").split(os.pathsep)]
        kernels = [item for item in paths if item.name.startswith("agent-core-")]
        require(not any(p.name.startswith("duplex-host-") for p in paths), "Unexpected duplex-host runtime")
        require(kernels == [jar], f"Unexpected runtime kernels in {report.name}: {kernels}")
        modules.add(report.parents[2].name)
    expected = {p.name for p in sdk.iterdir()
                if (p / "pom.xml").is_file() and any((p / "src/test/java").rglob("*Test.java"))}
    require("agent-common-sdk-jiuwen" in modules and totals[0] > 0, "Missing SDK integration reports")
    require(expected <= modules, f"Missing reports for {sorted(expected - modules)}")
    require(totals[1:3] == [0, 0], f"SDK test failures: {totals}")
    print(f"SDK tests: {totals[0]}, skipped: {totals[3]}, modules: {len(modules)}; only {jar.name}", flush=True)


def verify_dispatch_times(stream):
    # 对已发送的首个业务请求检查跨端口的因果顺序，握手、轮询和补偿请求不属于业务发送点。
    commits = {item.commit: item for item in stream.by_action["COMMIT"]}
    starts = {(item.group, item.call, item.facts["attempt"]): item for item in stream.by_action["START"]}
    sent = {}
    for item in stream.by_action["RPC"]:
        data = item.row
        if (data.get("stage") == "sent" and not data.get("control")
                and data.get("method") in ("tools/call", "SendStreamingMessage", "message/stream")):
            sent.setdefault((item.group, item.call, data["attempt"]), item)
    checked = 0
    for dispatch in stream.by_action["DISPATCH"]:
        key = (dispatch.group, dispatch.call, dispatch.facts["attempt"])
        if key[2] != 1 or key not in sent:
            continue
        require(key in starts and key[0] in commits, f"Incomplete dispatch evidence for {key}")
        plan = commits[key[0]].row["at"]
        deadline = dispatch.facts["deadline"]
        require(deadline == plan + dispatch.facts["budgetMs"] * 1_000_000, f"Incorrect budget for {key}")
        require(plan <= dispatch.row["at"] <= sent[key].row["at"] <= starts[key].row["at"] < deadline,
                f"Inconsistent session and RPC clocks for {key}")
        checked += 1
    return checked


def verify_contracts(bbp, sdk, started):
    # 复用 BBP 声明的组件方法、证据时效检查和交付判定，避免在 JNI 仓另写一份金标规则。
    suite = str(bbp / "test/catalog-suite")
    previous = sys.dont_write_bytecode
    sys.dont_write_bytecode = True
    sys.path.insert(0, suite)
    try:
        from case_runner.primary_contracts import CONTRACTS, contract_check
        from case_runner.session_evidence import Stream, delivery_problems, parse, session_of
    finally:
        sys.path.remove(suite)
        sys.dont_write_bytecode = previous

    counts = Counter()
    streams = 0
    calls = 0
    for contract in set(CONTRACTS.values()):
        report = sdk / contract.module / "target/surefire-reports" / f"TEST-{contract.classname}.xml"
        result = contract_check(contract, report, started)
        require(result["passed"], result["detail"])
        case = exactly_one((item for item in ET.parse(report).iter("testcase")
                            if item.get("classname") == contract.classname and item.get("name") == contract.method),
                           contract.selector)
        # JUL 控制台有级别前缀，业务日志中由启动脚本配置的分隔符则保持原样。
        lines = [line.removeprefix("INFO: ") for key in ("system-out", "system-err")
                 for line in (case.findtext(key) or "").splitlines()]
        sessions = {session_of(item[1]) for line in lines if (item := parse(line)) and item[0] == "SESSION"}
        require(sessions, f"No session evidence for {contract.selector}")
        for session in sessions:
            stream = Stream(lines, session)
            problems = delivery_problems(stream)
            require(not problems, f"{contract.selector}: {problems[:2]}")
            for dispatch in stream.by_action["DISPATCH"]:
                policy = dispatch.facts["policy"]
                require({"executor", "slow", "exempt", "window", "mock", "idempotent", "retries"} <= policy.keys(),
                        f"Missing execution policy in {contract.selector}")
            calls += verify_dispatch_times(stream)
            streams += 1
            counts.update(item.action for item in stream.rows)
    for action in ("DISPATCH", "RPC", "RESULT", "READY", "FREEZE", "CONSUME", "COMMIT"):
        require(counts[action], f"No {action} evidence in SDK contract tests")
    require(calls, "No correlated RPC and session timestamps in component tests")
    print(f"{len(CONTRACTS)} golden component contracts, {streams} session streams, {calls} RPC clocks verified",
          flush=True)


def boot_pom(pom, version, excludes):
    # 编译阶段沿用宿主完整的传递依赖，重打包时移除 Java 内核及已由 JNI 提供的宿主队列。
    tree = ET.parse(pom)
    project = tree.getroot()
    dependency = ET.SubElement(project.find(NS + "dependencies"), NS + "dependency")
    for key, value in (("groupId", "com.openjiuwen"), ("artifactId", "agent-core-rust"),
                       ("version", version), ("scope", "runtime")):
        ET.SubElement(dependency, NS + key).text = value
    # 配套的 Gson、Jackson、MCP 提供者已经由服务选定。不要随 JNI 再引入一套。
    exclusion = ET.SubElement(ET.SubElement(dependency, NS + "exclusions"), NS + "exclusion")
    for key in ("groupId", "artifactId"):
        ET.SubElement(exclusion, NS + key).text = "*"
    plugin = exactly_one((p for p in project.iter(NS + "plugin")
                          if p.findtext(NS + "artifactId") == "spring-boot-maven-plugin"), "Boot plugin")
    config = plugin.find(NS + "configuration")
    if config is None:
        config = ET.SubElement(plugin, NS + "configuration")
    exclude_list = ET.SubElement(config, NS + "excludes")
    for group, artifact in excludes:
        item = ET.SubElement(exclude_list, NS + "exclude")
        ET.SubElement(item, NS + "groupId").text = group
        ET.SubElement(item, NS + "artifactId").text = artifact
    tree.write(pom, encoding="utf-8", xml_declaration=True)


def prepare_catalog(workspace, jar, cache):
    # 沿用本地执行器的原始探针。Java 的 ProtocolAttempt 发送点在本版本由 Rust 接管，
    # 所以使用真实请求前监听器把轮询屏障接到同一 Probe.poll。
    folder = workspace / "catalog"
    run(["env", f"CATALOG_SESSION_DIR={folder}", f"MAVEN_REPO_LOCAL={cache}",
         "bash", "-ec", "source test/catalog-suite/scripts/session_probe.sh"], workspace, workspace / "agent.log")
    resources = workspace / "mock_services/media-service/media-service-main/src/main/resources"
    services = resources / "META-INF/services"
    services.mkdir(exist_ok=True, parents=True)
    subprocess.run(["javac", "-proc:none", "-cp", os.pathsep.join([str(jar), str(folder / "probe.jar")]),
                    "-d", str(resources), str(JNI / "scripts" / "CatalogPollObserver.java")], check=True)
    (services / "com.openjiuwen.core.duplexagent.sessionadapter.RpcTransport$Observer").write_text(
        "CatalogPollObserver\n", encoding="utf-8")
    (folder / "poll").write_text("probe-run\tprobe\tpoll\tui_agent\t2000", encoding="utf-8")
    (folder / "poll-go").write_text("probe-run\tprobe", encoding="utf-8")


def check_service(service, jar, workspace):
    with (workspace / "interfaces.csv").open(encoding="utf-8") as inventory:
        owners = {row["class"].replace(".", "/") + ".class" for row in csv.DictReader(inventory)}
    with ZipFile(service) as boot:
        kernels = [name for name in boot.namelist() if name.startswith("BOOT-INF/lib/agent-core-")]
        require(kernels == [f"BOOT-INF/lib/{jar.name}"], f"Unexpected kernel in {service.name}: {kernels}")
        require(hashlib.sha256(boot.read(kernels[0])).digest() == hashlib.sha256(jar.read_bytes()).digest(),
                f"Outdated kernel in {service.name}")
        # 旧实现也可能藏在名称不同的模块中。防止 Spring Boot 的加载顺序掩盖内核混用。
        for name in boot.namelist():
            if name.startswith("BOOT-INF/classes/"):
                require(name.removeprefix("BOOT-INF/classes/") not in owners, f"Shadowed kernel class: {name}")
            if name in kernels or not name.startswith("BOOT-INF/lib/") or not name.endswith(".jar"):
                continue
            with boot.open(name) as entry, ZipFile(entry) as dependency:
                duplicate = owners.intersection(dependency.namelist())
            require(not duplicate, f"Duplicate kernel classes in {name}: {sorted(duplicate)[:3]}")
        require(any(name.startswith("BOOT-INF/lib/agent-common-sdk-jiuwen-") for name in boot.namelist()),
                f"No AgentCommonSDK found in {service.name}")
        launcher = next((name for name in boot.namelist()
                         if name.endswith("/PropertiesLauncher.class")), None)
        require(launcher, f"Missing Spring Boot PropertiesLauncher: {service.name}")
    # 使用服务实际的嵌套类加载器验证 native 资源解压和 JNI 注册，不启动业务端口。
    catalog = workspace / "catalog"
    media = service.name.startswith("media-")
    opts = ["-Dopenjiuwen.session.trace=true"]
    if media:
        opts += [f"-javaagent:{catalog / 'probe.jar'}=poll:{catalog}", "-Dopenjiuwen.catalog.poll=true"]
    elif not service.name.startswith("carcontrol-"):
        opts.append(f"-javaagent:{catalog / 'probe.jar'}={catalog}")
    run(["java", *opts, f"-Dloader.path={workspace / 'probe'}", "-Dloader.main=SdkKernelProbe",
         "-cp", str(service), launcher[:-6].replace("/", ".")], workspace, workspace / "probe.log")
    log = (workspace / "probe.log").read_text(encoding="utf-8")
    require("JNI probe OK" in log, f"Probe failed: {service.name}")
    for action in ("FREEZE", "COMMIT", "OUTPUT"):
        require(any("[SESSION]" in line and f'"action":"{action}"' in line for line in log.splitlines()),
                f"Missing {action} event in {service.name}")
    if media:
        for marker in ('"phase":"poll","state":"wait"', '"phase":"poll","state":"release"', '[RPC] '):
            require(marker in log, f"Missing catalog evidence {marker}")


def package_services(workspace, version, jar, excludes, maven):
    probe = workspace / "probe"
    probe.mkdir()
    subprocess.run(["javac", "-cp", str(jar), "-d", str(probe),
                    str(JNI / "scripts" / "SdkKernelProbe.java")], check=True)
    outputs = []
    for name in SERVICES:
        root = workspace / "mock_services" / name
        main = root / f"{name}-main"
        boot_pom(main / "pom.xml", version, excludes)
        maven(root, "clean", "package", "-DskipTests")
        service = exactly_one((main / "target").glob(f"{name}-main-*.jar"), name)
        check_service(service, jar, workspace)
        outputs.append(service)
        print(f"Spring Boot JNI probe OK: {service.name}", flush=True)
    for service in outputs:
        shutil.copy2(service, OUTPUT / service.name)
    wrapper = OUTPUT / "java-rust"
    shutil.copyfile(JNI / "scripts" / "sdk-java.py", wrapper)
    wrapper.chmod(0o755)
    print(f"JAVA_BIN={wrapper}", flush=True)


def launchers(args, jar, excludes, repo):
    # 金标通过 -pl 单独测试子模块，缺少 -am 时需从隔离仓库读取本次构建的同版本依赖。
    # 只复制本地安装的产物，用户 Maven 缓存仅作为只读的后备仓库。
    shutil.copytree(repo, OUTPUT / "repository", dirs_exist_ok=True)
    kernel = OUTPUT / jar.name
    shutil.copy2(jar, kernel)
    real_java = Path(shutil.which("java")).resolve()
    real_javac = Path(shutil.which("javac")).resolve()
    settings = {"bbp": str(args.bbp_root), "java": str(real_java),
                "maven": str(Path(shutil.which("mvn")).resolve()), "kernel": jar.name,
                "cache": str(args.cache), "exclude": ",".join(f"{g}:{a}" for g, a in excludes)}
    (OUTPUT / "runtime.json").write_text(json.dumps(settings, indent=2) + "\n", encoding="utf-8")
    # service_ctl 在用例重启时以 JIUWEN_JAVA_HOME 重设 JAVA_BIN，需要同时指向相同的入口。
    launcher = OUTPUT / "golden-rust"
    if launcher.is_symlink():
        launcher.unlink()
    shutil.copy2(OUTPUT / "java-rust", launcher)
    links = {"jdk/bin/java": "../../java-rust", "jdk/bin/javac": str(real_javac),
             "bin/mvn": "../java-rust"}
    for name, destination in links.items():
        link = OUTPUT / name
        link.parent.mkdir(exist_ok=True, parents=True)
        if link.is_symlink():
            link.unlink()
        link.symlink_to(destination)
    print(f"Golden launcher: {OUTPUT / 'golden-rust'}", flush=True)


def verify(args, workspace, jar, version):
    sdk = workspace / "AgentCommonSDK"
    stage(args.bbp_root, workspace, args.services)
    repo = workspace / "repository"
    add_artifact(repo, "com.openjiuwen", "agent-core-rust", version, jar, JNI / "pom.xml")

    def maven(root, *goals):
        print(f"{root.name}: mvn {' '.join(goals)}", flush=True)
        run(["mvn", "-o", "-ntp", "-B", "-Dstyle.color=never",
             f"-Dmaven.repo.local={repo}", f"-Dmaven.repo.local.tail={args.cache}", *goals],
            root, workspace / f"{root.name}.log")

    # 复用部署 POM 中的传递依赖。扩展必须用同一个工作树构建，缓存里的同名快照可能较旧。
    extension = workspace / "openjiuwen_extension"
    # SDK 编译时直接依赖 duplex-host。将当前构建安装到独立仓库，避免误用本地旧快照。
    maven(extension, "install", "-DskipTests")
    full = extension / "distribution" / "full" / "target"
    cockpit = exactly_one(full.glob("agent-core-java-cockpit-*.jar"), "Java cockpit")
    bom = ET.parse(sdk / "agent-common-sdk-bom" / "pom.xml").getroot()
    coords = {name: coordinate(bom, name) for name in LEGACY}
    group, revision = coords[LEGACY[0]]
    pom = args.cache / group.replace(".", "/") / LEGACY[0] / revision / f"{LEGACY[0]}-{revision}.pom"
    require(pom.is_file(), f"Prepare the BBP Maven cache first. Missing {pom.name}")
    add_artifact(repo, group, LEGACY[0], revision, cockpit, pom)
    excludes = [(coords[name][0], name) for name in LEGACY] + [("com.openjiuwen", "duplex-host")]
    parent = sdk / "pom.xml"
    original = parent.read_bytes()
    configure_runtime(parent, excludes, jar)
    started = time.time()
    if args.services:
        maven(sdk, "clean", "install", "-Dopenjiuwen.session.trace=true")
    else:
        maven(sdk, "clean", "test")
    verify_reports(sdk, jar)
    if args.services:
        verify_contracts(args.bbp_root, sdk, started)
    inventory = workspace / "interfaces.csv"
    subprocess.run([sys.executable, str(WORKSPACE / "scripts/ci/check-agent-common-sdk-jni.py"),
                    str(sdk), str(jar), "--csv", str(inventory)], check=True)
    parent.write_bytes(original)
    configure_source(sdk / "agent-common-sdk-jiuwen" / "pom.xml", version)
    maven(sdk, "clean", "test-compile")
    print("SDK source compilation against JNI passed", flush=True)
    OUTPUT.mkdir(exist_ok=True, parents=True)
    shutil.copy2(inventory, OUTPUT / inventory.name)
    if args.services:
        prepare_catalog(workspace, jar, args.cache)
        package_services(workspace, version, jar, excludes, maven)
        launchers(args, jar, excludes, repo)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bbp-root", type=Path, required=True, help="Jiuwen-BBP 仓库根目录")
    parser.add_argument("--cache", type=Path, default=Path.home() / ".m2/repository", help="已准备好的 Maven 缓存")
    parser.add_argument("--services", action="store_true", help="校验并输出金标使用的四个 Spring Boot 服务")
    args = parser.parse_args()
    args.bbp_root = args.bbp_root.resolve(strict=True)
    args.cache = args.cache.resolve(strict=True)
    version = ET.parse(JNI / "pom.xml").getroot().findtext(NS + "version")
    jar = JNI / "target" / f"agent-core-rust-{version}.jar"
    require(jar.is_file(), "Build the desktop JNI JAR before running this check")
    with ZipFile(jar) as archive:
        require(any(n.startswith("native/") and n.endswith("/libjiuwenrust_jni.so")
                    for n in archive.namelist()), "Build the JNI JAR on Linux/WSL with its embedded native library")
    scratch = WORKSPACE / "temp"
    scratch.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch, prefix="agent-common-jni-") as directory:
        verify(args, Path(directory), jar, version)


if __name__ == "__main__":
    main()
