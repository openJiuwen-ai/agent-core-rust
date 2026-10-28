#!/usr/bin/env python3
"""按档生成 openjiuwen-napi 的两份对外契约产物。

《jiuwen-core-feature切分-方案与计划》§16.2 **方案 A**（N3 已决 2026-10-13）：

  * 源真值 = `surfaces.toml`（surface 名 → 所属刀）；
  * `index.d.ts` 与 `sdk/openjiuwen/src/main/ets/Index.ets` 是**按档生成的产物**；
  * `full` 档的生成物必须与仓内这两份**逐字节一致**（回归线）。

用法：

    # 生成某一档（默认写到 build/napi-surfaces/<profile>/）
    scripts/gen_napi_surfaces.py generate --profile l0
    scripts/gen_napi_surfaces.py generate --profile full --out-dir /tmp/x

    # 与仓内产物比对（只有 full 档有意义——仓内的就是 full 档产物）
    scripts/gen_napi_surfaces.py generate --profile full --check

    # 只看某档的名字集（供人工核对 / 门禁口径参照）
    scripts/gen_napi_surfaces.py names --profile l1

为什么是**过滤**而不是"从零渲染"：`index.d.ts` 的散文注释与分组标题是人工维护的
高价值内容（每条都记着签名依据与边界口径），从零渲染会把它们全丢掉。过滤法保证
`full` 档**恒等**（没有任何片段被丢掉），非 full 档则整段丢弃"所属刀未启用"的
`export function` 块连同它前面的注释段——注释贴在它描述的接口上，接口走了注释也走。

口径细节（与 `tests/arch_napi_naming.rs` 保持一致）：

  * `.d.ts` 分块：一个 `export function …` 行起，到**下一个以 `;` 结尾的行**止（多行
    签名以 `);` 收尾，单行签名自带 `;`；签名体内不出现 `;`）。区块之前的连续
    非 `export function` 行（空行 + `//` 注释）**归属该区块**，随之取舍。
  * `.ets`：只有一行 `export {a,b,c} from 'libjiuwenrust_napi.so';`，按名过滤逗号表。
"""

from __future__ import annotations

import argparse
import os
import re
import sys

try:
    import tomllib
except ModuleNotFoundError:  # Python < 3.11 — use the `tomli` backport.
    try:
        import tomli as tomllib
    except ModuleNotFoundError:
        raise SystemExit(
            "gen_napi_surfaces.py requires Python 3.11+ (tomllib) "
            "or the `tomli` backport (pip install tomli)"
        )

CRATE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MANIFEST = os.path.join(CRATE, "surfaces.toml")
CARGO_TOML = os.path.join(CRATE, "Cargo.toml")
DTS = os.path.join(CRATE, "index.d.ts")
ETS = os.path.join(CRATE, "sdk/openjiuwen/src/main/ets/Index.ets")

# 底座刀：8 个底座文件（§16.2 / §14.2），恒在，不随档裁剪。
BASE = "base"

EXPORT_RE = re.compile(r"^export function ([A-Za-z0-9_]+)\(", re.M)
ETS_RE = re.compile(r"export \{([^}]*)\} from 'libjiuwenrust_napi\.so';")


def load_manifest() -> tuple[dict[str, str], dict[str, str]]:
    with open(MANIFEST, "rb") as fh:
        doc = tomllib.load(fh)
    return doc["modules"], doc["surfaces"]


def expand_profile(profile: str) -> set[str]:
    """把 `Cargo.toml` 的 `[features]` 里 profile 展开成扁平刀名集（传递闭包）。

    profile 自身可以是一把刀（如 `plugin`），也可以是一个组合档（如 `l1`）。
    """
    with open(CARGO_TOML, "rb") as fh:
        features = tomllib.load(fh)["features"]
    if profile not in features:
        raise SystemExit(
            f"`{profile}` 不在 {CARGO_TOML} 的 [features] 里——该档尚未落地？"
        )
    seen: set[str] = set()
    stack = [profile]
    while stack:
        f = stack.pop()
        if f in seen:
            continue
        seen.add(f)
        for item in features.get(f, []):
            # 只跟本 crate 的 feature（`openjiuwen-core/F` 形态是 core 侧的事）
            if ":" not in item and "/" not in item:
                stack.append(item)
    return seen


def enabled_knives(profile: str) -> set[str]:
    knives = expand_profile(profile)
    return knives | {BASE}


def dts_order(src: str) -> list[str]:
    """`index.d.ts` 里 `export function` 的出场顺序。"""
    return EXPORT_RE.findall(src)


def names_for(profile: str) -> list[str]:
    _, surfaces = load_manifest()
    on = enabled_knives(profile)
    return [n for n in dts_order(open(DTS, encoding="utf-8").read()) if surfaces[n] in on]


def partition_dts(src: str) -> list[tuple[str, str | None]]:
    """切成 [(前置文本, 导出名 or None)]——切片首尾相接，拼回去 == 原文。"""
    lines = src.splitlines(keepends=True)
    blocks: list[tuple[str, str | None]] = []
    pending: list[str] = []
    i = 0
    while i < len(lines):
        m = EXPORT_RE.match(lines[i])
        if not m:
            pending.append(lines[i])
            i += 1
            continue
        body = [lines[i]]
        i += 1
        while not body[-1].rstrip().endswith(";") and i < len(lines):
            body.append(lines[i])
            i += 1
        assert body[-1].rstrip().endswith(";"), f"导出块未以 `;` 收尾: {body[0]!r}"
        blocks.append(("".join(pending) + "".join(body), m.group(1)))
        pending = []
    if pending:
        blocks.append(("".join(pending), None))
    return blocks


def gen_dts(profile: str) -> str:
    _, surfaces = load_manifest()
    on = enabled_knives(profile)
    src = open(DTS, encoding="utf-8").read()
    out: list[str] = []
    for text, name in partition_dts(src):
        if name is None or surfaces[name] in on:
            out.append(text)
    return "".join(out)


def gen_ets(profile: str) -> str:
    _, surfaces = load_manifest()
    on = enabled_knives(profile)
    src = open(ETS, encoding="utf-8").read()
    m = ETS_RE.search(src)
    if not m:
        raise SystemExit(f"{ETS} 里找不到 re-export 行")
    kept = [n for n in m.group(1).split(",") if surfaces[n] in on]
    return src[: m.start(1)] + ",".join(kept) + src[m.end(1) :]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)

    g = sub.add_parser("generate", help="按档生成 d.ts / ets")
    g.add_argument("--profile", required=True)
    g.add_argument("--out-dir", default=None, help="默认 build/napi-surfaces/<profile>/")
    g.add_argument(
        "--check",
        action="store_true",
        help="不改文件，只与仓内 index.d.ts / Index.ets 比对（full 档回归线）",
    )

    n = sub.add_parser("names", help="打印某档的名字集（每行一个，按 d.ts 顺序）")
    n.add_argument("--profile", required=True)

    args = ap.parse_args()

    if args.cmd == "names":
        for name in names_for(args.profile):
            print(name)
        return 0

    dts_out = gen_dts(args.profile)
    ets_out = gen_ets(args.profile)

    if args.check:
        bad = 0
        for label, got, path in (("index.d.ts", dts_out, DTS), ("Index.ets", ets_out, ETS)):
            want = open(path, encoding="utf-8").read()
            if got == want:
                print(f"[ok]   {label} 与仓内文件逐字节一致（profile={args.profile}）")
            else:
                bad += 1
                gl, wl = got.splitlines(), want.splitlines()
                first = next(
                    (i for i, (a, b) in enumerate(zip(gl, wl)) if a != b), min(len(gl), len(wl))
                )
                print(
                    f"[FAIL] {label} 不一致（profile={args.profile}）："
                    f"生成 {len(gl)} 行 / 仓内 {len(wl)} 行；首个分歧在第 {first + 1} 行\n"
                    f"  生成: {gl[first] if first < len(gl) else '<EOF>'}\n"
                    f"  仓内: {wl[first] if first < len(wl) else '<EOF>'}",
                    file=sys.stderr,
                )
        return 1 if bad else 0

    out_dir = args.out_dir or os.path.join(CRATE, "build/napi-surfaces", args.profile)
    os.makedirs(out_dir, exist_ok=True)
    dts_path = os.path.join(out_dir, "index.d.ts")
    ets_path = os.path.join(out_dir, "Index.ets")
    with open(dts_path, "w", encoding="utf-8") as fh:
        fh.write(dts_out)
    with open(ets_path, "w", encoding="utf-8") as fh:
        fh.write(ets_out)
    count = len(names_for(args.profile))
    print(f"profile={args.profile}  面数={count}")
    print(f"  {dts_path}")
    print(f"  {ets_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
