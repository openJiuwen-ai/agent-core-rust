# -*- coding: utf-8 -*-
"""parse_pchk_results.py — 解析 pchk_hilog_<label>.txt + pchk_manifest.json → 结果报告
用法: python -I parse_pchk_results.py <label>
输出: temp/pchk_results_<label>.md + 控制台摘要
"""
import io, os, re, json, sys
from collections import Counter, defaultdict

ROOT = r"E:\01_ADS\04_rust\jiuwen-core"
LABEL = sys.argv[1] if len(sys.argv) > 1 else "run1"
LOG = os.path.join(ROOT, "temp", f"pchk_hilog_{LABEL}.txt")
MAN = os.path.join(ROOT, "temp", "pchk_manifest.json")
OUT = os.path.join(ROOT, "temp", f"pchk_results_{LABEL}.md")

man = {}
for m in json.load(io.open(MAN, encoding="utf-8")):
    man[m["id"]] = m

pat = re.compile(r"\[([PCK|NDT][A-Za-z]*-\d+)\] (PASS|FAIL|SKIP): (.*)$")
rows = {}
for line in io.open(LOG, encoding="utf-8", errors="replace"):
    m = pat.search(line)
    if m:
        rows[m.group(1)] = (m.group(2), m.group(3).strip())

total_reg = len(man)
run = len(rows)
verdicts = Counter(v for v, _ in rows.values())

by_mode = defaultdict(Counter)
by_fn_fail = Counter()
fails = []
for cid, (v, d) in rows.items():
    m = man.get(cid, {})
    mode = m.get("mode", "?")
    by_mode[mode][v] += 1
    if v == "FAIL":
        by_fn_fail[m.get("iface", "?")] += 1
        fails.append((cid, m.get("tc", ""), m.get("iface", ""), mode, d))

out = []
w = out.append
w(f"# NapiParamchkTest 结果（{LABEL}，2026-11-19）")
w("")
w(f"|口径|数值|")
w("|---|---|")
w(f"|注册用例|{total_reg}|")
w(f"|hilog 判定行|{run}|")
for v in ("PASS", "FAIL", "SKIP"):
    w(f"|{v}|{verdicts.get(v, 0)}|")
miss = [cid for cid in man if cid not in rows]
w(f"|无判定行（缺失）|{len(miss)}|")
w("")
w("## 分维度统计")
w("")
w("|维度|PASS|FAIL|SKIP|")
w("|---|---|---|---|")
for mode in sorted(by_mode):
    c = by_mode[mode]
    w(f"|{mode}|{c.get('PASS',0)}|{c.get('FAIL',0)}|{c.get('SKIP',0)}|")
w("")
w("## 失败集中接口（FAIL≥2）")
w("")
w("|接口|FAIL 数|")
w("|---|---|")
for fn, n in by_fn_fail.most_common():
    if n >= 2:
        w(f"|{fn}|{n}|")
w("")
w("## FAIL 明细")
w("")
w("|id|tc|接口|模式|detail|")
w("|---|---|---|---|---|")
for cid, tc, fn, mode, d in fails:
    w(f"|{cid}|{tc}|{fn}|{mode}|{d[:120]}|")
if miss:
    w("")
    w("## 无判定行用例")
    w("")
    w(", ".join(sorted(miss)[:80]))
w("")

io.open(OUT, "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")
print(f"run={run}/{total_reg} " + " ".join(f"{v}={verdicts.get(v,0)}" for v in ("PASS", "FAIL", "SKIP")))
print(f"missing={len(miss)} -> {OUT}")
