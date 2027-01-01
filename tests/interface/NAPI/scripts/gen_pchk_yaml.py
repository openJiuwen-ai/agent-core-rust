# -*- coding: utf-8 -*-
"""gen_pchk_yaml.py — NAPI接口测试用例说明_v2.md 块③ PCHK 1059 行 + kvConnect DATA_211~231 21 行
→ openspec/tests/testcases/interface/napi_paramchk_testcase.yaml（TCB schema + 机器可读 call spec）

依据: NAPI接口测试用例说明_v2.md（2026-11-19）⑧ 节批次口径；签名权威 index.d.ts。
口径: 断言=首轮实测后固化（record 档），预期结果带显式 code/eq 断言的行按其断言物化。
"""
import io, os, re, json, sys
from collections import OrderedDict

ROOT = r"E:\01_ADS\04_rust\jiuwen-core"
DOC  = os.path.join(ROOT, "NAPI接口测试用例说明_v2.md")
DTS  = os.path.join(ROOT, "crates", "ffi", "napi", "index.d.ts")
OUT  = os.path.join(ROOT, "openspec", "tests", "testcases", "interface", "napi_paramchk_testcase.yaml")

# ---------- d.ts 签名 ----------
def split_top(s):
    out, depth, cur, q = [], 0, "", None
    for ch in s:
        if q:
            cur += ch
            if ch == q: q = None
            continue
        if ch in "'\"": q = ch; cur += ch; continue
        if ch in "{[(": depth += 1
        if ch in "})]": depth -= 1
        if ch == "," and depth == 0:
            out.append(cur.strip()); cur = ""
        else:
            cur += ch
    if cur.strip(): out.append(cur.strip())
    return out

def parse_dts():
    txt = io.open(DTS, encoding="utf-8").read()
    sigs = {}
    for m in re.finditer(r"export function (\w+)\s*\(", txt):
        name = m.group(1)
        i = m.end(); depth = 1; params = ""
        while i < len(txt) and depth > 0:
            ch = txt[i]
            if ch == "(": depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0: break
            params += ch; i += 1
        ps = []
        for p in split_top(params):
            p = p.strip()
            if not p: continue
            pm = re.match(r"(\w+)(\?)?\s*:\s*(.+)$", p, re.S)
            if pm: ps.append((pm.group(1), bool(pm.group(2)), pm.group(3).strip()))
        sigs[name] = ps
    return sigs

# ---------- 占位实参 ----------
def cb_stub(ptype):
    m = re.match(r"\(([^)]*)\)\s*=>\s*(.+)$", ptype.strip(), re.S)
    if not m:
        return None
    params_txt, ret = m.group(1).strip(), m.group(2).strip()
    args = [a.strip() for a in params_txt.split(",") if a.strip()]
    body = "{}" if ret.strip().startswith(("void", "Promise")) else "'cb-ok'"
    return "(" + ", ".join(args) + ") => " + body

def placeholder(ptype):
    t = (ptype or "").strip()
    stub = cb_stub(t)
    if stub: return stub
    if t == "string": return "'x'"
    if t == "number": return "1"
    if t == "boolean": return "true"
    if t.startswith("Array") or t.startswith("Record") or t.startswith("Map"):
        return "[]"
    return "'x'"  # ESObject / Object / 其余 — 文档口径：合法占位 'x'

def is_jsonish(pname, opt, ptype):
    return ptype == "string" and ("json" in pname.lower() or "Json" in pname or
                                  pname.lower() in ("config", "card", "body", "message", "cfg"))

# ---------- 维度判定（行内容优先，区间兜底） ----------
DIM_KEYWORDS = [
    ("超量传参", "extra"), ("isSafeInteger", "safeint"), ("undefined", "undef_null"),
    ("顺序错位", "swap"), ("包装对象", "wrapper"), ("NaN", "nan_inf"), ("循环 1000", "loop_ok"),
    ("失败残留", "loop_fail"), ("幂等", "idem"), ("连续调用 2 次", "idem"),
    ("重复键", "dupkey"), ("顶层形态", "topshape"), ("BOM", "enc"), ("emoji", "enc"), ("纯空白", "enc"),
    ("缺省组合", "required_only"), ("依赖/互斥", "combo_pm"),
    ("错误码区分", "errcode"), ("规模 1MB", "scale"), ("并发调用", "concurrent"),
]

def dim_of(n, desc=""):
    for kw, m in DIM_KEYWORDS:
        if kw in desc:
            return m, None, None
    if n <= 244:  return "extra", "存在性·超量传参", "P0"
    if n <= 478:  return "undef_null", "存在性·显式 undefined/null", "P0"
    if n <= 617:  return "swap", "存在性·顺序错位", "P0"
    if n <= 812:  return "wrapper", "类型·伪装类型(包装对象)", "P0"
    if n <= 921:  return "nan_inf", "语义·数值 NaN/Infinity", "P0"
    if n <= 941:  return "loop_ok", "副作用·成功路径循环调用", "P0"
    if n <= 961:  return "loop_fail", "副作用·失败残留", "P0"
    if n <= 995:  return "idem", "副作用·重复调用幂等", "P0"
    if n <= 1003: return "dupkey", "格式·重复键", "P1"
    if n <= 1010: return "topshape", "格式·顶层形态不符", "P1"
    if n <= 1015: return "enc", "格式·BOM/emoji/纯空白", "P1"
    if n <= 1021: return "required_only", "参数间·缺省组合", "P1"
    if n <= 1024: return "combo_pm", "参数间·依赖/互斥", "P1"
    if n <= 1044: return "safeint", "结果契约·isSafeInteger", "P1"
    if n <= 1049: return "errcode", "结果契约·错误码区分", "P1"
    if n <= 1055: return "scale", "格式·规模 1MB/深嵌套", "P2"
    return "concurrent", "副作用·并发调用", "P2"

DIM_NAME = {"extra": ("存在性·超量传参", "P0"), "undef_null": ("存在性·显式 undefined/null", "P0"),
            "swap": ("存在性·顺序错位", "P0"), "wrapper": ("类型·伪装类型(包装对象)", "P0"),
            "nan_inf": ("语义·数值 NaN/Infinity", "P0"), "loop_ok": ("副作用·成功路径循环调用", "P0"),
            "loop_fail": ("副作用·失败残留", "P0"), "idem": ("副作用·重复调用幂等", "P0"),
            "dupkey": ("格式·重复键", "P1"), "topshape": ("格式·顶层形态不符", "P1"),
            "enc": ("格式·BOM/emoji/纯空白", "P1"), "required_only": ("参数间·缺省组合", "P1"),
            "combo_pm": ("参数间·依赖/互斥", "P1"), "safeint": ("结果契约·isSafeInteger", "P1"),
            "errcode": ("结果契约·错误码区分", "P1"), "scale": ("格式·规模 1MB/深嵌套", "P2"),
            "concurrent": ("副作用·并发调用", "P2")}

# ---------- kvConnect DATA_211~231 手工映射（源 bak/kvConnect_configJson_补充测试用例.xlsx，v1 已并入 v2 文档） ----------
KV21 = {
    211: {"mode": "multi", "variants": ["__NOARG__"], "assert": ["record", None]},
    212: {"mode": "normal", "args": ["JSON.parse('{\"type\":\"in_process\"}')"], "assert": ["record", None]},
    213: {"mode": "multi", "variants": ["1", "true"], "assert": ["record", None]},
    214: {"mode": "multi", "variants": ["null", "undefined"], "assert": ["record", None]},
    215: {"mode": "extra", "args": ["'{\"type\":\"in_process\"}'"], "extras": ["'extra'"], "assert": ["gt", None]},
    216: {"mode": "normal", "args": ["'{}'"], "assert": ["record", None]},
    217: {"mode": "multi", "variants": ["'123'", "'[]'", "'null'", "'\"abc\"'"], "assert": ["code", 120901]},
    218: {"mode": "loop", "loop": 1000, "args": ["'{\"type\":\"in_process\"}'"], "assert": ["record", None]},
    219: {"mode": "multi", "variants": ["'{\"type\":\"sqlite\",\"dbPath\":\"\"}'",
                                        "'{\"type\":\"sqlite\",\"dbPath\":null}'",
                                        "'{\"type\":\"sqlite\",\"dbPath\":\"/system/kv.db\"}'"], "assert": ["record", None]},
    220: {"mode": "idem", "args": ["'{\"type\":\"sqlite\",\"dbPath\":\"kv_test.db\"}'"], "assert": ["record", None]},
    221: {"mode": "multi", "variants": ["'   '", "\"{'type':'in_process'}\"", "'{\"type\":\"in_process\",}'"],
          "assert": ["code", 120901]},
    222: {"mode": "safeint", "args": ["'{\"type\":\"in_process\"}'"], "assert": ["safeint", None]},
    223: {"mode": "multi", "variants": ["'{\"type\":\"bogus\"}'", "'{\"type\":\"sqlite\"}'", "'not json'", "''"],
          "assert": ["record", None]},
    224: {"mode": "multi", "variants": ["'{\"type\":\"SQLite\"}'", "'{\"type\":null}'", "'{\"type\":1}'",
                                        "'{\"type\":true}'"], "assert": ["record", None]},
    225: {"mode": "multi", "variants": ["'{\"type\":\"in_process\",\"dbPath\":\"x\"}'",
                                        "'{\"type\":\"in_process\",\"foo\":1}'",
                                        "'{\"type\":\"sqlite\",\"dbPath\":\"/data/storage/el2/base/cache/a.db\",\"extra\":1}'"], "assert": ["gt", None]},
    226: {"mode": "multi", "variants": ["'{\"type\":\"sqlite\",\"dbPath\":\"/data/storage/el2/base/cache\\\\kv_esc.db\"}'",
                                        "'{\"type\":\"sqlite\",\"dbPath\":\"/data/storage/el2/base/cache/数据kv.db\"}'",
                                        "'{\"type\":\"sqlite\",\"dbPath\":\"./sub/kv.db\"}'",
                                        "'{\"type\":\"sqlite\",\"dbPath\":\"/data/storage/el2/base/cache/😀kv.db\"}'"], "assert": ["record", None]},
    227: {"mode": "scale", "target": 0, "assert": ["record", None]},
    228: {"mode": "loop_fail", "variants": ["'{}'", "'{\"type\":\"bogus\"}'", "'not json'",
                                            "'{\"type\":\"sqlite\",\"dbPath\":\"Z:/nope/x.db\"}'"],
          "loop_n": 100, "assert": ["record", None]},
    229: {"mode": "concurrent", "n": 8, "args": ["'{\"type\":\"sqlite\",\"dbPath\":\"/data/storage/el2/base/cache/kv_test.db\"}'"],
          "assert": ["record", None]},
    230: {"mode": "multi", "variants": ["'{\"type\":\"sqlite\",\"dbPath\":\"/data/nonexistent_deep/nest/kv.db\"}'",
                                        "'{\"type\":\"sqlite\",\"dbPath\":\"/system/kv.db\"}'",
                                        "'{\"type\":\"sqlite\",\"dbPath\":\"/data/storage/el2/base/cache\"}'"], "assert": ["record", None]},
    231: {"mode": "normal", "args": ["'{\"type\":\"sqlite\",\"dbPath\":\"\"}'"], "assert": ["record", None]},
}

# ---------- 循环/幂等/并发维度的真实合法实参（成功路径可观测；args 内表达式按 ETS 原样发射） ----------
def _pre(decl, expr):
    return {"pre_decl": decl, "pre_expr": expr}

VALID_ARGS = {
    "checkpointCreate":           {"args": ["'{\"type\":\"in_memory\"}'"]},
    "checkpointDispose":          {"pre": [("let CKH: number = 0;", "CKH = jiuwen.checkpointCreate('{\"type\":\"in_memory\"}')")], "args": ["CKH"]},
    "checkpointSave":             {"pre": [("let CKH: number = 0;", "CKH = jiuwen.checkpointCreate('{\"type\":\"in_memory\"}')")],
                                   "args": ["CKH", "'s-p1'", "'{\"v\":1}'"]},
    "contextEngineCreate":        {"args": ["'{}'"]},
    "contextEngineDispose":       {"pre": [("let CEH: string = '';", "CEH = jiuwen.contextEngineCreate('{}')")], "args": ["CEH"]},
    "contextCreate":              {"pre": [("let CEH: string = '';", "CEH = jiuwen.contextEngineCreate('{}')")],
                                   "args": ["CEH", "'c-p1'", "'s-p1'"]},
    "agentCreate":                {"args": ["'agt-p1'", "'n'", "'d'"]},
    "agentConfigure":             {"pre": [("let AGT: string = '';", "AGT = jiuwen.agentCreate('agt-p2', 'n', 'd') as string")],
                                   "args": ["'agt-p2'", "llmConfig()"]},
    "runnerStart":                {"args": []},
    "runnerGetResource":          {"pre": [("", "jiuwen.runnerStart()")], "args": ["'tool'", "'x'"]},
    "controllerCreate":           {"args": ["'ctl-p1'", "'n'", "'d'"]},
    "duplexAgentCreate":          {"args": ["'dx-p1'", "'n'", "'d'"]},
    "duplexAgentClearGatedSession": {"args": ["'sess-p1'"]},
    "duplexAgentGetCard":         {"args": ["'dx-p1'"]},
    "duplexAgentIsGatedToolCall": {"args": ["'sess-p1'", "'call-p1'"]},
    "duplexAgentParkGatedToolCall": {"args": ["'sess-p1'", "'{\"id\":\"call-p1\"}'"]},
    "duplexAgentReleaseSession":  {"args": ["'dx-p1'", "'sess-p1'"]},
    "duplexAgentSetGatedReleaseTimeoutMs": {"args": ["1000"]},
    "remoteAgentAccessCreate":    {"args": ["'rm-p1'", "true", "remoteCfgJson()"]},
    "a2aServerStart":             {"args": ["serverCardJson()"]},
    "a2aCreate":                  {"args": ["a2aCfg()"]},
    "a2aSendStreamingStart":      {"pre": [("let A2H: number = 0;", "A2H = jiuwen.a2aCreate(a2aCfg()) as number")],
                                   "args": ["A2H", "streamReqJson()"]},
    "kvConnect":                  {"args": ["'{\"type\":\"in_process\"}'"]},
    "kvDispose":                  {"pre": [("let KVH: number = 0;", "KVH = jiuwen.kvConnect('{\"type\":\"in_process\"}') as number")], "args": ["KVH"]},
    "kvPut":                      {"pre": [("let KVH: number = 0;", "KVH = jiuwen.kvConnect('{\"type\":\"in_process\"}') as number")],
                                   "args": ["KVH", "'k-p1'", "'\"v\"'"]},
    "mcpConnect":                 {"pre": [("let MCPH: number = 0;", "MCPH = jiuwen.mcpCreate(mcpCfgJson()) as number")],
                                   "args": ["MCPH"]},
    "mcpCreate":                  {"args": ["mcpCfgJson()"]},
    "memoryCreateMem0Provider":   {"args": ["'sk-mock'", "'u-p1'"]},
    "modelCreate":                {"args": ["modelClientCfg()"]},
    "modelInvoke":                {"pre": [("let MDH: string = '';", "MDH = modelHandle(jiuwen.modelCreate(modelClientCfg()))")],
                                   "args": ["MDH", "'[{\"role\":\"user\",\"content\":\"hi\"}]'"]},
    "multiAgentCreate":           {"args": ["multiAgentCfgJson()"]},
    "multiAgentStart":            {"pre": [("let MAH: number = 0;", "MAH = jiuwen.multiAgentCreate(multiAgentCfgJson()) as number")],
                                   "args": ["MAH"]},
    "pluginCreateManager":        {"args": ["'[]'"]},
    "sysOperationCreate":         {"args": ["'{}'"]},
    "workflowCreate":             {"args": ["workflowCardJson()"]},
    "workflowDestroy":            {"pre": [("let WFH: number = 0;", "WFH = jiuwen.workflowCreate(workflowCardJson()) as number")],
                                   "args": ["WFH"]},
    "workflowSetStartComp":       {"pre": [("let WFH: number = 0;", "WFH = jiuwen.workflowCreate(workflowCardJson()) as number")],
                                   "args": ["WFH", "'start'", "(x: string) => x"]},
}

# 循环 1000 次需要每轮唯一实参的接口（避免同 id 冲突/复用）——args 中的 String(i) 由循环体提供 i
LOOP_UNIQUE_ARGS = {
    "agentCreate":              ["'agt-' + String(i)", "'n'", "'d'"],
    "duplexAgentCreate":        ["'dx-' + String(i)", "'n'", "'d'"],
    "remoteAgentAccessCreate":  ["'rm-' + String(i)", "true", "remoteCfgJson()"],
    "contextCreate":            ["CEH", "'c-' + String(i)", "'s1'"],
}

# ---------- 断言推断 ----------
def classify_assert(exp):
    """预期结果文本 → (kind, value)"""
    m = re.search(r"code\s*==\s*(\d+)", exp)
    if m: return ("code", int(m.group(1)))
    if re.search(r"code\s*==\s*ERR_STORE_PAYLOAD", exp): return ("record", None)
    if "isSafeInteger" in exp: return ("safeint", None)
    if re.search(r"ret\s*>\s*0|句柄\s*>\s*0", exp) and "record" not in exp: return ("gt", None)
    if re.search(r"ret\s*===\s*undefined|返回 undefined", exp): return ("undef", None)
    return ("record", None)

# ---------- 行解析 ----------
def split_row(line):
    cells = line.split("|")
    return [c.strip() for c in cells[1:-1]]

def parse_doc():
    txt = io.open(DOC, encoding="utf-8").read()
    pchk, data21 = [], []
    for line in txt.split("\n"):
        if not line.startswith("|TC_IF_NAPI_"): continue
        cells = split_row(line)
        m = re.match(r"TC_IF_NAPI_PCHK_IF_(\d+)$", cells[0])
        if m and len(cells) == 9:
            pchk.append((int(m.group(1)), cells))
            continue
        m = re.match(r"TC_IF_NAPI_DATA_IF_(2[0-3]\d)$", cells[0])
        if m and len(cells) == 9 and cells[1] == "kvConnect":
            data21.append((int(m.group(1)), cells))
    return pchk, data21

# ---------- call spec 物化 ----------
def find_param(params, name):
    for i, (pn, opt, pt) in enumerate(params):
        if pn.lower() == name.lower(): return i
    return -1

def first_idx(params, pred):
    for i, (pn, opt, pt) in enumerate(params):
        if pred(pn, opt, pt): return i
    return -1

def materialize(n, iface, inp, exp, params, desc=""):
    mode, _dn, _dp = dim_of(n, desc)
    dimname, prio = DIM_NAME[mode]
    spec = {"mode": mode, "args": [placeholder(pt) for (_, _, pt) in params]}
    names = [pn for (pn, _, _) in params]
    low = inp + " " + exp

    if mode in ("loop_ok", "idem", "concurrent") and iface in VALID_ARGS:
        va = VALID_ARGS[iface]
        if "pre" in va:
            spec["pre_decl"], spec["pre_expr"] = [p[0] for p in va["pre"]], [p[1] for p in va["pre"]]
        spec["args"] = va["args"]
        if mode == "loop_ok" and iface in LOOP_UNIQUE_ARGS:
            spec["args"] = LOOP_UNIQUE_ARGS[iface]

    if mode == "extra":
        m = re.search(r"多余实参[:：]\s*([^；;（]+)", inp)
        extras = split_top(m.group(1)) if m else ["12345"]
        spec["extras"] = extras

    elif mode == "undef_null":
        m = re.search(r"(\w+)\s*[:：]\s*undefined", inp)
        idx = find_param(params, m.group(1)) if m else -1
        if idx < 0: idx = first_idx(params, lambda pn, o, pt: pt == "string")
        if idx < 0: idx = 0
        spec["target"] = idx

    elif mode == "swap":
        m = re.search(r"（\s*(\w+)\s*[↔]\s*(\w+)\s*）", inp)
        i = j = -1
        if m:
            i = find_param(params, m.group(1)); j = find_param(params, m.group(2))
        if i < 0 or j < 0 or i == j:
            i, j = 0, min(1, len(params) - 1)
        spec["idx"] = [i, j]

    elif mode == "wrapper":
        m = re.search(r"(\w+)\s*[:：]\s*new\s+(String|Number|Boolean)", inp)
        idx = find_param(params, m.group(1)) if m else -1
        if idx < 0: idx = first_idx(params, lambda pn, o, pt: pt == "string")
        if idx < 0: idx = 0
        m2 = re.search(r"new\s+(?:String|Number|Boolean)\s*\(([^)]*)\)", inp)
        spec["target"] = idx
        spec["wrapper"] = ("new " + (m.group(2) if m else "String") + "(" + (m2.group(1) if m2 else "'x'") + ")")

    elif mode == "nan_inf":
        m = re.search(r"(\w+)\s*[:：]\s*NaN", inp)
        idx = find_param(params, m.group(1)) if m else -1
        if idx < 0: idx = first_idx(params, lambda pn, o, pt: pt == "number")
        if idx < 0: idx = 0
        spec["target"] = idx

    elif mode == "loop_ok":
        spec["loop"] = 1000

    elif mode == "loop_fail":
        idx0 = 0
        idx_s = first_idx(params, lambda pn, o, pt: pt == "string")
        idx_n = first_idx(params, lambda pn, o, pt: pt == "number")
        spec["variants"] = ["null", "'{bad'", "999999"]
        spec["idx"] = [idx0, idx_s if idx_s >= 0 else 0, idx_n if idx_n >= 0 else 0]

    elif mode == "dupkey":
        m = re.search(r"'(\{[^']*\"(\w+)\"[^']*\"(\w+)\"[^']*)'", inp)
        idx = first_idx(params, is_jsonish)
        if idx < 0: idx = first_idx(params, lambda pn, o, pt: pt == "string")
        if idx < 0: idx = 0
        lit = "'" + (m.group(1) if m else '{"type":"a","type":"b"}') + "'"
        spec["args"][idx] = lit

    elif mode == "topshape":
        idx = first_idx(params, is_jsonish)
        if idx < 0: idx = first_idx(params, lambda pn, o, pt: pt == "string")
        if idx < 0: idx = 0
        spec["target"] = idx
        spec["variants"] = ["'123'", "'[]'", "'\"abc\"'"]

    elif mode == "enc":
        idx = first_idx(params, lambda pn, o, pt: pt == "string")
        if idx < 0: idx = 0
        spec["target"] = idx
        spec["variants"] = ["'\\uFEFF x'", "'   '", "'😀key'"]

    elif mode == "required_only":
        keep = [i for i, (_, opt, _) in enumerate(params) if not opt]
        spec["keep"] = keep if keep else [0]

    elif mode == "combo_pm":
        spec["keep"] = [i for i, (_, opt, _) in enumerate(params) if not opt] or [0]

    elif mode == "safeint":
        pass

    elif mode == "errcode":
        idx_s = first_idx(params, lambda pn, o, pt: pt == "string")
        idx_n = first_idx(params, lambda pn, o, pt: pt == "number")
        spec["drop"] = [i for i, (_, opt, _) in enumerate(params) if not opt][:1]
        spec["badjson_idx"] = idx_s if idx_s >= 0 else 0
        spec["badhandle_idx"] = idx_n

    elif mode == "scale":
        idx = first_idx(params, is_jsonish)
        if idx < 0: idx = first_idx(params, lambda pn, o, pt: pt == "string")
        if idx < 0: idx = 0
        spec["target"] = idx

    elif mode == "concurrent":
        m = re.search(r"[×x]\s*(\d+)", inp)
        spec["n"] = int(m.group(1)) if m else 8

    spec["assert"] = classify_assert(exp)
    return spec

# ---------- 主流程 ----------
def yaml_str(s):
    """单行 YAML 安全字符串（双引号风格）"""
    s = str(s).replace("\\", "\\\\").replace('"', '\\"')
    return '"' + s + '"'

def main():
    sigs = parse_dts()
    pchk, data21 = parse_doc()
    if len(pchk) != 1079:
        print(f"WARN: PCHK rows = {len(pchk)} (expect 1079)")
    if len(data21) != 21:
        print(f"WARN: kvConnect DATA_21x rows = {len(data21)} (expect 21)")

    out = []
    w = out.append
    w("# ============================================================")
    w("# Test Case Bundle — NAPI 参数检查清单对照批次（块③ 1059 条）+ kvConnect 基线补充 21 条")
    w("# design: NAPI接口测试用例说明_v2.md ⑧ 节（块③ 暂未落 YAML/TCB，待评审后落库 —— 本文件即落库草稿）")
    w("# generated_by: gen_pchk_yaml.py (2026-11-19), 签名权威 crates/ffi/napi/index.d.ts")
    w("# 口径注记:")
    w("#   - 七维度物化: 存在性(超量/undefined-null/顺序错位)·类型(包装对象)·语义(NaN/Infinity)·")
    w("#     副作用(循环/残留/幂等/并发)·格式(重复键/顶层形态/编码/规模)·参数间(缺省/依赖互斥)·结果契约(isSafeInteger/错误码)")
    w("#   - 断言=record 档（首轮实测后固化）；预期结果带显式 code/eq 断言的行按其断言物化（kvConnect DATA_211~231 源码取证行）")
    w("#   - input.spec 为机器可读调用规约（fn/mode/args/extras/target/loop/...），由 gen_pchk_matrix.py 消费生成 ArkTS")
    w("#   - 循环/幂等/并发行按文档『合法占位实参』口径物化；真机+PC 协同沿用主清单口径")
    w("# ============================================================")
    w("bundle_info:")
    w("  bundle_id: TCB_IF_NAPI_PARAMCHK_20261119")
    w('  design_id: "NAPI接口测试用例说明_v2.md ⑧ napi_paramchk（块③ 1059）+ 第三部分 kvConnect DATA_211~231"')
    w("  category: interface")
    w('  extend_of: "TCB_IF_NAPI_{DATA,AGENT,DUPLEX,A2A,ORCH,CAP,SUPP}_20261116~18 七 bundle"')
    w("  version: 1.0.0")
    w("  generated_at: 2026-11-19")
    w("  generated_by: gen_pchk_yaml.py")
    w('  code_root: "temp/gen_pchk_matrix.py -> crates/ffi/napi/examples/demo_napi_hap/entry/src/main/ets/pages/NapiParamchkTest.ets"')
    w("")
    w("testcases:")
    stats = {}
    missing_sig = []
    for seq, cells in pchk:
        n = seq
        iface = cells[1]
        params = sigs.get(iface)
        if params is None:
            missing_sig.append(iface)
            params = []
        spec = materialize(n, iface, cells[3], cells[6], params, desc=cells[2])
        mode = spec["mode"]
        dimname, prio = DIM_NAME[mode]
        stats[mode] = stats.get(mode, 0) + 1
        w(f"  - tc_id: TC_IF_NAPI_PCHK_IF_{n:03d}")
        w(f"    testpoint_ref: TP-IF-{n:03d}")
        w(f"    priority: {prio}")
        w("    case_type: A")
        w("    automation: { enabled: true, status: pending, layer_impl: native }")
        w("    timeout_ms: 60000")
        w(f"    tags: [napi, pchk, dim-{mode}, {iface}]")
        w(f'    note: {yaml_str(cells[2])}')
        w('    preconditions: ["fixture_arkts_shell"]')
        w("    steps:")
        w("      - order: 1")
        w(f'        action: {yaml_str(cells[4])}')
        w("        input:")
        w(f'          fn: {iface}')
        w(f'          dim: {yaml_str(dimname)}')
        w(f'          spec: {yaml_str(json.dumps(spec, ensure_ascii=False))}')
        w(f'          raw_input: {yaml_str(cells[3])}')
        w("    expected:")
        w("      external:")
        w("        - id: EXT-1")
        w(f'          desc: {yaml_str(cells[5])}')
        w(f'          observable: {yaml_str(cells[6])}')
        k, v = spec["assert"]
        w(f'          assert_fn: {"assert_code_" + str(v) if k == "code" else "assert_" + k}')
        w("      side_effects: []")
        w("")
    for num, cells in data21:
        iface = "kvConnect"
        spec = dict(KV21.get(num, {"mode": "normal", "args": ["'x'"], "assert": ["record", None]}))
        spec = {k: (list(v) if isinstance(v, list) else v) for k, v in spec.items()}
        w(f"  - tc_id: TC_IF_NAPI_DATA_IF_{num}")
        w(f"    testpoint_ref: TP-IF-{num}")
        w("    priority: P0")
        w("    case_type: A")
        w("    automation: { enabled: true, status: pending, layer_impl: native }")
        w("    timeout_ms: 60000")
        w(f"    tags: [napi, pchk, kvconnect-supp, {iface}]")
        w(f'    note: {yaml_str(cells[2])}')
        w('    preconditions: ["fixture_arkts_shell"]')
        w("    steps:")
        w("      - order: 1")
        w(f'        action: {yaml_str(cells[4])}')
        w("        input:")
        w(f'          fn: {iface}')
        w('          dim: "kvConnect 基线补充（DATA_211~231, 源 bak/kvConnect_configJson_补充测试用例.xlsx）"')
        w(f'          spec: {yaml_str(json.dumps(spec, ensure_ascii=False))}')
        w(f'          raw_input: {yaml_str(cells[3])}')
        w("    expected:")
        w("      external:")
        w("        - id: EXT-1")
        w(f'          desc: {yaml_str(cells[5])}')
        w(f'          observable: {yaml_str(cells[6])}')
        k, v = spec["assert"]
        w(f'          assert_fn: {"assert_code_" + str(v) if k == "code" else "assert_" + k}')
        w("      side_effects: []")
        w("")

    io.open(OUT, "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")
    print(f"cases={len(pchk) + len(data21)} (pchk={len(pchk)}, data21={len(data21)}) -> {OUT}")
    print("mode stats:", json.dumps(stats, ensure_ascii=False))
    if missing_sig:
        uniq = sorted(set(missing_sig))
        print(f"MISSING d.ts signature ({len(uniq)}): {uniq[:20]}{' ...' if len(uniq) > 20 else ''}")

if __name__ == "__main__":
    main()
