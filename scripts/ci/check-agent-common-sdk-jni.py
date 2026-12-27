#!/usr/bin/env python3
"""检查已编译的 AgentCommonSDK 对 agent-core-rust JAR 的 JVM 链接要求。"""

import argparse
import csv
import io
import re
import shutil
import struct
import sys
import zipfile
from collections import defaultdict
from pathlib import Path

PREFIX = "com/openjiuwen/"
DESCRIPTOR = re.compile(r"L(com/openjiuwen/[\w$/]+)")
# JVMS §4.4，长整型和双精度浮点数占两个常量池索引。
SIZES = {3: 4, 4: 4, 5: 8, 6: 8, 8: 2, 15: 3, 16: 2, 17: 4, 18: 4, 19: 2, 20: 2}
PUBLIC = 1


class ClassFile:
    """只读类名、常量池和成员声明，不加载类或执行其静态初始化代码。"""

    def __init__(self, data):
        stream = io.BytesIO(data)

        def u2():
            return int.from_bytes(stream.read(2), "big")

        if stream.read(4) != b"\xca\xfe\xba\xbe":
            raise ValueError("invalid Java class")
        stream.read(4)
        size = u2()
        pool = [None]
        classes = []
        members = []
        self.references = set()
        while len(pool) < size:
            tag = stream.read(1)[0]
            entry = None
            if tag == 1:
                entry = stream.read(u2()).decode("utf-8", errors="replace")
                # 包含泛型签名和 invokedynamic 引导方法使用的类型。
                self.references.update((name, "", "") for name in DESCRIPTOR.findall(entry))
            elif tag == 7:
                entry = u2()
                classes.append(entry)
            elif tag in (9, 10, 11, 12):
                entry = (u2(), u2())
                if tag != 12:
                    members.append(entry)
            else:
                stream.read(SIZES[tag])
                if tag in (5, 6):
                    pool.append(None)
            pool.append(entry)

        def class_name(index):
            return pool[pool[index]] if index else ""

        for idx in classes:
            if pool[idx].startswith(PREFIX):
                self.references.add((pool[idx], "", ""))
        for owner, member in members:
            name = class_name(owner)
            if name.startswith(PREFIX):
                key, desc = pool[member]
                self.references.add((name, pool[key], pool[desc]))

        self.public = bool(u2() & PUBLIC)
        self.name = class_name(u2())
        self.parents = [class_name(u2())]
        self.parents.extend(class_name(u2()) for _ in range(u2()))
        self.members = set()
        for _ in ("fields", "methods"):
            for _ in range(u2()):
                access, name, desc = u2(), pool[u2()], pool[u2()]
                if access & PUBLIC:
                    self.members.add((name, desc))
                for _ in range(u2()):
                    u2()
                    stream.seek(struct.unpack(">I", stream.read(4))[0], io.SEEK_CUR)


def scan_sdk(root):
    refs = defaultdict(lambda: (set(), set()))
    for test, path in enumerate(("classes", "test-classes")):
        for file in root.glob(f"*/target/{path}/**/*.class"):
            cls = ClassFile(file.read_bytes())
            for ref in cls.references:
                refs[ref][test].add(cls.name.partition("$")[0].replace("/", "."))
    if not any(main for main, _ in refs.values()):
        raise ValueError(f"no compiled openJiuwen calls under {root} (run Maven test-compile first)")
    return refs


def check_jar(path, refs):
    cache = {}

    # 枚举 name()、异常 getMessage() 等成员由 JDK 父类提供，按真实 JVM 继承链解析。
    javac = shutil.which("javac")
    if not javac:
        raise ValueError("a JDK with javac and jmods is required")
    modules = Path(javac).resolve().parents[1] / "jmods" / "java.base.jmod"
    with zipfile.ZipFile(path) as jar, zipfile.ZipFile(modules) as jdk:
        def lookup(name, key, desc):
            if name not in cache:
                try:
                    source, prefix = (jdk, "classes/") if name.startswith("java/") else (jar, "")
                    cache[name] = ClassFile(source.read(prefix + name + ".class"))
                except KeyError:
                    cache[name] = None
            cls = cache[name]
            if not cls or not cls.public:
                return False
            if not key or (key, desc) in cls.members:
                return True
            return key != "<init>" and any(
                lookup(base, key, desc) for base in cls.parents if base.startswith((PREFIX, "java/"))
            )

        return sorted(ref for ref in refs if not lookup(*ref))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sdk", type=Path, help="已编译的 AgentCommonSDK 多模块根目录")
    parser.add_argument("jar", type=Path, help="待校验的 agent-core-rust JAR")
    parser.add_argument("--csv", type=Path, help="按类、方法、字段和 JVM 描述符输出调用清单")
    args = parser.parse_args()
    refs = scan_sdk(args.sdk)
    if args.csv:
        with args.csv.open("w", encoding="utf-8", newline="") as out:
            rows = csv.writer(out, lineterminator="\n")
            rows.writerow(["class", "member", "descriptor", "main", "test"])
            for (owner, key, desc), (main_refs, test_refs) in sorted(refs.items()):
                rows.writerow([owner.replace("/", "."), key, desc,
                               "|".join(sorted(main_refs)), "|".join(sorted(test_refs))])
    missing = check_jar(args.jar, refs)
    for i, scope in enumerate(("main", "test")):
        selected = [ref for ref, sites in refs.items() if sites[i]]
        count = sum(not key for _, key, _ in selected)
        print(f"{scope}: {count} classes, {len(selected) - count} members")
    for name, key, desc in missing:
        print("missing", name.replace("/", "."), key, desc, file=sys.stderr)
    print(f"{len(refs) - len(missing)}/{len(refs)} JVM references available")
    return int(bool(missing))


if __name__ == "__main__":
    sys.exit(main())
