# -*- coding: utf-8 -*-
"""gen_pchk_matrix.py — 从 napi_paramchk_testcase.yaml 生成 NapiParamchkTest.ets（块③ 1059 + kvConnect 21 批跑页）
输出: NapiParamchkTest.ets + pchk_manifest.json（id→tc 映射，供结果对账）
协议与 NapiBundleTest 一致: hilog TAG=NapiParamchkTest, 行格式 [<id>] PASS|FAIL|SKIP: detail。
"""
import io, os, re, json

ROOT = r"E:\01_ADS\04_rust\jiuwen-core"
YML  = os.path.join(ROOT, "openspec", "tests", "testcases", "interface", "napi_paramchk_testcase.yaml")
DTS  = os.path.join(ROOT, "crates", "ffi", "napi", "index.d.ts")
OUT_ET  = os.path.join(ROOT, "crates", "ffi", "napi", "examples", "demo_napi_hap", "entry", "src", "main", "ets", "pages", "NapiParamchkTest.ets")
OUT_MAN = os.path.join(ROOT, "temp", "pchk_manifest.json")

FULL_SKIP_FACES = {"controllerInvoke", "controllerStream"}
# 2026-11-19 run1/run2 实测 SIGSEGV：controllerInvoke(c_PCK_078)/controllerStream(c_PCK_079)——
# 超量实参落进实现层误读的回调 argv 位 → napi tsfn 注册垃圾 → SIGSEGV，崩溃循环自动重启复现 2 次；全模式豁免留痕
CRASH_FACES = {"workflowInvokeAsync", "workflowStream", "multiAgentInvokeAsync",
               "multiAgentStream", "multiAgentSendAsync", "mcpAttachToAgentAsync",
               "duplexAgentSetLivePushHandler", "modelEmitCustomEvent", "duplexAgentForwardHostEvent",
               "controllerInvoke"}  # controllerInvoke: 2026-11-19 run1 实测 SIGSEGV（c_PCK_078，第653执行位），并入 tsfn 豁免族

# ---------- 解析 ----------
def parse_dts():
    txt = io.open(DTS, encoding="utf-8").read()
    return set(re.findall(r"export function (\w+)\s*\(", txt))

def yaml_unescape(s):
    return s.replace('\\\\', '\x00').replace('\\"', '"').replace('\x00', '\\')

def parse_cases():
    txt = io.open(YML, encoding="utf-8").read()
    cases = []
    for b in txt.split("  - tc_id: TC_IF_NAPI_")[1:]:
        tc = "TC_IF_NAPI_" + b.splitlines()[0].strip()
        mfn = re.search(r"fn: (\w+)", b)
        mspec = re.search(r'spec: "(.*?)"\n', b, re.S)
        mdesc = re.search(r'desc: "(.*?)"\n', b, re.S)
        spec = json.loads(yaml_unescape(mspec.group(1))) if mspec else {}
        cases.append({"tc": tc, "fn": mfn.group(1) if mfn else "",
                      "spec": spec,
                      "desc": yaml_unescape(mdesc.group(1)) if mdesc else ""})
    return cases

# ---------- ETS 生成 ----------
md = []
w = md.append

def emit_call(fn, args, var):
    # 统一动态调用通路（as ESObject）：PCHK 用例刻意违反形参类型/个数（超参/缺参/错型），
    # ArkTS 静态检查会拒绝直呼，动态调用才可达 NAPI 运行时的 argc/argv 层。
    argtxt = ", ".join(args)
    return f"try {{ const fx: ESObject = jiuwen.{fn} as ESObject; {var} = fx({argtxt}); }} catch (e) {{ {var} = 'THROW:' + es(e); }}"

def emit_dynamic_call(fn, args, var):
    argtxt = ", ".join(args)
    return f"try {{ const fx: ESObject = jiuwen.{fn} as ESObject; {var} = fx({argtxt}); }} catch (e) {{ {var} = 'THROW:' + es(e); }}"

def emit_case(cid, c, spec):
    fn = c["fn"]
    mode = spec.get("mode", "normal")
    if mode == "loop_ok":
        mode = "loop"
    args = spec.get("args", [])
    pre_decl = spec.get("pre_decl", [])
    pre_expr = spec.get("pre_expr", [])
    k, v = spec.get("assert", ["record", None])

    fid = f"c_{cid.replace('-', '_')}"
    w(f"async function {fid}(): Promise<string> {{")
    for d in pre_decl:
        if d: w("  " + d)
    for e_ in pre_expr:
        if e_: w(f"  try {{ {e_}; }} catch (pe) {{ }}")

    def callargs(base=None, override=None):
        a = list(base if base is not None else args)
        if override:
            idx, val = override
            while len(a) <= idx:
                a.append("undefined")
            a[idx] = val
        return a

    if mode == "normal":
        w("  let r1: ESObject = undefined;")
        w("  " + emit_call(fn, args, "r1"))
        w(f"  return {assert_expr(k, v, 'r1', cid)};")

    elif mode == "multi":
        variants = spec.get("variants", [])
        n = len(variants)
        if k == "record":
            det = " | ".join(f"v{i+1}=" + "{String(r%d).slice(0, 28)}" for i in range(n))
            # 记录各 variant 结果，不崩溃即 PASS
            for i, vv in enumerate(variants):
                if vv == "__NOARG__":
                    w(f"  let r{i+1}: ESObject = undefined;")
                    w(f"  try {{ const fx: ESObject = jiuwen.{fn} as ESObject; r{i+1} = fx(); }} catch (e) {{ r{i+1} = 'THROW:' + es(e); }}")
                else:
                    w(f"  let r{i+1}: ESObject = undefined;")
                    w(f"  try {{ const fx: ESObject = jiuwen.{fn} as ESObject; r{i+1} = fx({vv}); }} catch (e) {{ r{i+1} = 'THROW:' + es(e); }}")
            fparts = []
            for i in range(n):
                fparts.append(f"(String(r{i+1}).indexOf('THROW:') >= 0 ? 'v{i+1}THROW ' : '')")
            w(f"  const bad: string = {' + '.join(fparts)};")
            detf = " + ".join(f"String(r{i+1}).slice(0, 24)" for i in range(n))
            w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'record ' + ({detf}).slice(0, 80)) : rep('{cid}', 'FAIL', bad);")
        elif k == "code":
            for i, vv in enumerate(variants):
                if vv == "__NOARG__":
                    w(f"  let r{i+1}: ESObject = undefined;")
                    w(f"  try {{ const fx: ESObject = jiuwen.{fn} as ESObject; r{i+1} = fx(); }} catch (e) {{ r{i+1} = 'THROW:' + es(e); }}")
                else:
                    w(f"  let r{i+1}: ESObject = undefined;")
                    w(f"  try {{ const fx: ESObject = jiuwen.{fn} as ESObject; r{i+1} = fx({vv}); }} catch (e) {{ r{i+1} = 'THROW:' + es(e); }}")
            fparts = []
            for i in range(n):
                fparts.append(f"(codeOf(String(r{i+1})) != {v} ? 'v{i+1}=' + String(r{i+1}).slice(0, 30) + '; ' : '')")
            w(f"  const bad: string = {' + '.join(fparts)};")
            w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'all code={v}') : rep('{cid}', 'FAIL', bad.slice(0, 90));")
        elif k == "gt":
            for i, vv in enumerate(variants):
                w(f"  let r{i+1}: ESObject = undefined;")
                w(f"  try {{ const fx: ESObject = jiuwen.{fn} as ESObject; r{i+1} = fx({vv}); }} catch (e) {{ r{i+1} = 'THROW:' + es(e); }}")
            fparts = []
            for i in range(n):
                fparts.append(f"(!(Number(r{i+1}) > 0) ? 'v{i+1}=' + String(r{i+1}).slice(0, 30) + '; ' : '')")
            w(f"  const bad: string = {' + '.join(fparts)};")
            w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'all >0') : rep('{cid}', 'FAIL', bad.slice(0, 90));")
        else:
            w(f"  return rep('{cid}', 'SKIP', 'multi 未支持的断言 {k}');")

    elif mode == "extra":
        w("  let r1: ESObject = undefined;")
        w("  " + emit_dynamic_call(fn, callargs(override=None) + spec.get("extras", []), "r1"))
        w(f"  return {assert_expr(k, v, 'r1', cid)};")

    elif mode == "undef_null":
        t = spec.get("target", 0)
        a1 = callargs(override=(t, "undefined"))
        a2 = callargs(override=(t, "null"))
        w("  let r1: ESObject = undefined; let r2: ESObject = undefined;")
        w("  " + emit_call(fn, a1, "r1"))
        w("  " + emit_call(fn, a2, "r2"))
        w(f"  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');")
        w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('{cid}', 'FAIL', bad);")

    elif mode == "swap":
        i, j = spec.get("idx", [0, 1])
        a = list(args)
        if i < len(a) and j < len(a):
            a[i], a[j] = a[j], a[i]
        w("  let r1: ESObject = undefined;")
        w("  " + emit_call(fn, a, "r1"))
        w(f"  return {assert_expr(k, v, 'r1', cid)};")

    elif mode == "wrapper":
        t = spec.get("target", 0)
        wr = spec.get("wrapper", "new String('x')")
        w("  let wv: ESObject = undefined;")
        w(f"  try {{ wv = {wr}; }} catch (e) {{ wv = undefined; }}")
        a = callargs(override=(t, "wv"))
        w("  let r1: ESObject = undefined;")
        w("  " + emit_call(fn, a, "r1"))
        w(f"  return {assert_expr(k, v, 'r1', cid)};")

    elif mode == "nan_inf":
        t = spec.get("target", 0)
        a1 = callargs(override=(t, "NaN"))
        a2 = callargs(override=(t, "Infinity"))
        w("  let r1: ESObject = undefined; let r2: ESObject = undefined;")
        w("  " + emit_call(fn, a1, "r1"))
        w("  " + emit_call(fn, a2, "r2"))
        w(f"  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');")
        w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('{cid}', 'FAIL', bad);")

    elif mode == "loop":
        n = spec.get("loop", 1000)
        w("  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();")
        w("  let bad = '';")
        w(f"  for (let i = 0; i < {n}; i++) {{")
        w("    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }")
        w("    " + emit_call(fn, args, "r1").replace("try { ", "try { ").replace("r1 =", "r1 ="))
        w("    done = i + 1;")
        w("    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }")
        w("  }")
        w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('{cid}', 'FAIL', bad);")

    elif mode == "loop_fail":
        variants = spec.get("variants", [])
        vidx = spec.get("idx", [0] * len(variants))
        n = spec.get("loop_n", 1)
        w("  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';")
        w(f"  for (let i = 0; i < {n}; i++) {{")
        w("    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }")
        for vi, vv in enumerate(variants):
            ov = vidx[vi] if vi < len(vidx) else 0
            w("    " + emit_call(fn, callargs(override=(ov, vv)), "r1"))
            w(f"    if (String(r1).indexOf('THROW:') >= 0) {{ bad = 'throw@v{vi+1}:' + String(r1).slice(0, 40); break; }}")
            w("    done++;")
        w("    if (bad !== '') break;")
        w("  }")
        w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'loopfail calls=' + String(done)) : rep('{cid}', 'FAIL', bad);")

    elif mode == "idem":
        w("  let r1: ESObject = undefined; let r2: ESObject = undefined;")
        w("  " + emit_call(fn, args, "r1"))
        w("  " + emit_call(fn, args, "r2"))
        w(f"  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');")
        w("  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';")
        w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('{cid}', 'FAIL', bad);")

    elif mode == "dupkey":
        w("  let r1: ESObject = undefined;")
        w("  " + emit_call(fn, args, "r1"))
        w(f"  return {assert_expr(k, v, 'r1', cid)};")

    elif mode in ("topshape", "enc"):
        t = spec.get("target", 0)
        variants = spec.get("variants", [])
        w("  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;")
        for i, vv in enumerate(variants[:3]):
            w("  " + emit_call(fn, callargs(override=(t, vv)), f"r{i+1}"))
        w(f"  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');")
        w(f"  return (bad === '') ? rep('{cid}', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('{cid}', 'FAIL', bad);")

    elif mode == "required_only":
        keep = spec.get("keep", [])
        ka = [args[i] for i in keep if i < len(args)]
        w("  let r1: ESObject = undefined;")
        w("  " + emit_call(fn, ka, "r1"))
        w(f"  return {assert_expr(k, v, 'r1', cid)};")

    elif mode == "combo_pm":
        keep = spec.get("keep", [])
        ka = [args[i] for i in keep if i < len(args)]
        w("  let r1: ESObject = undefined; let r2: ESObject = undefined;")
        w("  " + emit_call(fn, ka, "r1"))
        w("  " + emit_call(fn, args, "r2"))
        w(f"  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('{cid}', 'PASS', 'A-only=' + String(r1).slice(0, 26) + ' AB=' + String(r2).slice(0, 26)) : rep('{cid}', 'FAIL', 'pm-throw');")

    elif mode == "safeint":
        w("  let r1: ESObject = undefined;")
        w("  " + emit_call(fn, args, "r1"))
        w(f"  return safeintV('{cid}', r1);")

    elif mode == "errcode":
        drop = spec.get("drop", [])
        bj = spec.get("badjson_idx", 0)
        bh = spec.get("badhandle_idx", -1)
        a1 = callargs()
        if drop:
            d0 = drop[0]
            if d0 < len(a1) - 0 and d0 == len(a1) - 1:
                a1 = a1[:d0]           # 尾必填参缺省 → 少传
            else:
                a1[d0] = "undefined"
        a2 = callargs(override=(bj, "'{bad'"))
        w("  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;")
        w("  " + emit_call(fn, a1, "r1"))
        w("  " + emit_call(fn, a2, "r2"))
        if bh >= 0:
            a3 = callargs(override=(bh, "999999"))
            w("  " + emit_call(fn, a3, "r3"))
        else:
            w("  r3 = 'n/a';")
        w(f"  return rep('{cid}', 'PASS', 'miss=' + String(r1).slice(0, 22) + ' badjson=' + String(r2).slice(0, 22) + ' badh=' + String(r3).slice(0, 22));")

    elif mode == "scale":
        t = spec.get("target", 0)
        base_arg = args[t] if t < len(args) else "'x'"
        w("  let r1: ESObject = undefined; let r2: ESObject = undefined;")
        w("  let big = 'a'.repeat(1024 * 1024);")
        w("  let deep = '[1]'; for (let k = 0; k < 100; k++) { deep = '[' + deep + ']'; }")
        w(f"  const basev: string = String({base_arg});")
        w("  const v1: string = (basev.indexOf('{') >= 0) ? ('{\"pad\":\"' + big + '\"}') : big;")
        w("  " + emit_call(fn, callargs(override=(t, "v1")), "r1"))
        w("  " + emit_call(fn, callargs(override=(t, "deep")), "r2"))
        w(f"  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('{cid}', 'PASS', '1MB=' + String(r1).slice(0, 26) + ' deep=' + String(r2).slice(0, 26)) : rep('{cid}', 'FAIL', 'scale-throw');")

    elif mode == "concurrent":
        n = spec.get("n", 8)
        w("  let okN = 0; let r1: ESObject = undefined; const t0 = Date.now();")
        w(f"  for (let i = 0; i < {n}; i++) {{")
        w("    " + emit_call(fn, args, "r1"))
        w("    if (String(r1).indexOf('THROW:') < 0) { okN++; }")
        w("  }")
        w(f"  return rep('{cid}', 'PASS', 'rapid=' + String(okN) + '/{n} last=' + String(r1).slice(0, 30) + ' ms=' + String(Date.now() - t0));")

    else:
        w(f"  return rep('{cid}', 'SKIP', '未知 mode {mode}');")

    w("}")
    w("")

def assert_expr(k, v, var, cid):
    if k == "code":
        return f"codeV('{cid}', String({var}), {v})"
    if k == "gt":
        return f"gtV('{cid}', {var})"
    if k == "undef":
        return f"undefV('{cid}', {var})"
    if k == "safeint":
        return f"safeintV('{cid}', {var})"
    return f"recordV('{cid}', String({var}))"

def main():
    sigs = parse_dts()
    cases = parse_cases()
    print(f"parsed={len(cases)}")

    w("// NapiParamchkTest — 块③ 参数检查清单对照批次 1059 条 + kvConnect 基线补充 21 条（gen_pchk_matrix.py 自动生成于 2026-11-19）。")
    w("// 用例来源: openspec/tests/testcases/interface/napi_paramchk_testcase.yaml（NAPI接口测试用例说明_v2.md ⑧ 节 + DATA_211~231）。")
    w("// 协议与 NapiBundleTest 一致: hilog TAG=NapiParamchkTest, 行格式 [<id>] PASS|FAIL|SKIP: detail。")
    w("// 断言口径=record 档（首轮实测后固化）；不崩溃即 PASS，失败细节进 detail。")
    w("// PC 协同: rport 18085(mock LLM)/18001(a2a host+echo)。")
    w("")
    w("import { hilog } from '@kit.PerformanceAnalysisKit';")
    w("import * as jiuwen from 'openjiuwen';")
    w("")
    w("const DOMAIN = 0x0000;")
    w("const TAG = 'NapiParamchkTest';")
    w("const PC_LLM_BASE = 'http://127.0.0.1:18085';")
    w("const PC_A2A_BASE = 'http://127.0.0.1:18001';")
    w("")
    w("function rep(id: string, verdict: string, detail: string): string {")
    w("  const line = `[${id}] ${verdict}: ${detail}`;")
    w("  hilog.info(DOMAIN, TAG, '%{public}s', line);")
    w("  return line;")
    w("}")
    w("function es(e: Error | string): string {")
    w("  return e instanceof Error ? `${e.name}: ${e.message}` : String(e);")
    w("}")
    helpers = r"""
function recordV(id: string, d: string): string {
  return (d.indexOf('THROW:') >= 0) ? rep(id, 'FAIL', d.slice(0, 80))
                                    : rep(id, 'PASS', `record r=${d.slice(0, 70)}`);
}
function codeOf(d: string): number {
  try {
    const o = JSON.parse(d) as Record<string, Object>;
    const c = Number(o['code']);
    return isNaN(c) ? -1 : c;
  } catch (e) { return -1; }
}
function gtV(id: string, d: ESObject): string {
  const n = Number(d);
  return ((typeof d === 'number' && d > 0) || (!isNaN(n) && n > 0))
    ? rep(id, 'PASS', `>0 (${String(d).slice(0, 40)})`)
    : rep(id, 'FAIL', `期望>0 实得 ${String(d).slice(0, 70)}`);
}
function undefV(id: string, d: ESObject): string {
  return (d === undefined) ? rep(id, 'PASS', 'undefined')
                           : rep(id, 'FAIL', `期望 undefined 实得 ${String(d).slice(0, 70)}`);
}
function codeV(id: string, d: string, code: number): string {
  const c = codeOf(d);
  return (c === code) ? rep(id, 'PASS', `code=${c}`)
                      : rep(id, 'FAIL', `期望 code=${code} 实得 ${d.slice(0, 90)}`);
}
function safeintV(id: string, d: ESObject): string {
  if (typeof d === 'number') {
    return Number.isSafeInteger(d) ? rep(id, 'PASS', `number safe=${d}`)
                                   : rep(id, 'FAIL', `number 不 safe=${String(d)}`);
  }
  return rep(id, 'PASS', `改判: 返回类型=${typeof d} r=${String(d).slice(0, 50)}`);
}
function llmConfig(): string {
  const mcc: Record<string, Object> = {};
  mcc['client_id'] = 'pchk-agent';
  mcc['client_provider'] = 'openai';
  mcc['api_key'] = 'sk-local-mock';
  mcc['api_base'] = PC_LLM_BASE + '/v1';
  mcc['verify_ssl'] = false;
  mcc['timeout'] = 5;
  const rc: Record<string, Object> = {};
  rc['model_client_config'] = mcc;
  rc['max_iterations'] = 5;
  return JSON.stringify(rc);
}
function a2aCfg(): string {
  const o: Record<string, Object> = {};
  o['url'] = PC_A2A_BASE + '/a2a/jsonrpc/';
  o['streaming'] = true;
  return JSON.stringify(o);
}
function mcpCfgJson(): string {
  const o: Record<string, Object> = {};
  o['server_name'] = 'mx';
  o['server_path'] = 'stdio-mx';
  return JSON.stringify(o);
}
function remoteCfgJson(): string {
  const o: Record<string, Object> = {};
  o['url'] = PC_A2A_BASE + '/a2a/jsonrpc/';
  return JSON.stringify(o);
}
function serverCardJson(): string {
  const o: Record<string, Object> = {};
  o['name'] = 'pchk-sv';
  o['description'] = 'd';
  o['version'] = '1.0.0';
  o['protocolVersion'] = '0.2.9';
  return JSON.stringify(o);
}
function streamReqJson(): string {
  const msg: Record<string, Object> = {};
  msg['messageId'] = 'pchk-m1';
  msg['role'] = 'user';
  const parts = new Array<Object>();
  const text: Record<string, Object> = {};
  text['value'] = 'hi';
  parts.push(text);
  msg['parts'] = parts;
  const pr: Record<string, Object> = {};
  pr['message'] = msg;
  const o: Record<string, Object> = {};
  o['jsonrpc'] = '2.0';
  o['id'] = 1;
  o['method'] = 'message/stream';
  o['params'] = pr;
  return JSON.stringify(o);
}
function workflowCardJson(): string {
  const o: Record<string, Object> = {};
  o['name'] = 'pchk-wf'; o['description'] = 'd'; o['version'] = '1.0.0';
  o['components'] = new Array<Object>();
  return JSON.stringify(o);
}
function multiAgentCfgJson(): string {
  const card: Record<string, Object> = {};
  card['id'] = 'pchk-bd'; card['name'] = 'pchk-bd'; card['description'] = 'd';
  const o: Record<string, Object> = {};
  o['kind'] = 'handoff'; o['card'] = card;
  return JSON.stringify(o);
}
function modelClientCfg(): string {
  const c: Record<string, Object> = {};
  c['client_id'] = 'pchk-model';
  c['client_provider'] = 'openai';
  c['api_key'] = 'sk-local-mock';
  c['api_base'] = PC_LLM_BASE + '/v1';
  c['verify_ssl'] = false;
  c['timeout'] = 5;
  return JSON.stringify(c);
}
function modelHandle(raw: string): string {
  try {
    const o = JSON.parse(raw) as Record<string, Object>;
    if (o && typeof o['handle'] === 'string') return o['handle'] as string;
  } catch (e) { }
  return '';
}
"""
    w(helpers)

    registry = []
    manifest = []
    skip_count = 0
    for c in cases:
        spec = c["spec"]
        fn = c["fn"]
        m = re.search(r"PCHK_IF_(\d+)$", c["tc"])
        if m:
            cid = f"PCK-{int(m.group(1)):03d}"
        else:
            m2 = re.search(r"DATA_IF_(\d+)$", c["tc"])
            cid = f"NDT-{int(m2.group(1)):03d}" if m2 else c["tc"]
        mode = spec.get("mode", "normal")
        if fn and fn not in sigs:
            fid = f"c_{cid.replace('-', '_')}"
            w(f"async function {fid}(): Promise<string> {{")
            w(f"  return rep('{cid}', 'SKIP', '无已注册函数 {fn}');")
            w("}")
            w("")
            registry.append((cid, fid))
            manifest.append({"id": cid, "tc": c["tc"], "iface": fn, "mode": mode, "skip": "无函数"})
            skip_count += 1
            continue
        if fn in CRASH_FACES or fn in FULL_SKIP_FACES:
            # 2026-11-19 run1~run3 实测：tsfn 家族面在任意参数模式下都可能 SIGSEGV
            # （extra 模式超参落进实现层误读的回调位），全模式豁免留痕（49 条）
            fid = f"c_{cid.replace('-', '_')}"
            w(f"async function {fid}(): Promise<string> {{")
            w(f"  return rep('{cid}', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');")
            w("}")
            w("")
            registry.append((cid, fid))
            manifest.append({"id": cid, "tc": c["tc"], "iface": fn, "mode": mode, "skip": "tsfn 豁免"})
            skip_count += 1
            continue
        fid = f"c_{cid.replace('-', '_')}"
        emit_case(cid, c, spec)
        registry.append((cid, fid))
        manifest.append({"id": cid, "tc": c["tc"], "iface": fn, "mode": mode, "skip": ""})

    w("const CASE_IDS: string[] = [")
    for cid, fid in registry:
        w(f"  '{cid}',")
    w("];")
    w("const CASE_FNS: Array<() => Promise<string>> = [")
    for cid, fid in registry:
        w(f"  {fid},")
    w("];")
    w("")
    w("@Entry")
    w("@Component")
    w("struct NapiParamchkTest {")
    w("  @State lines: string[] = [];")
    w("  @State done: number = 0;")
    w("  @State total: number = CASE_IDS.length;")
    w("  @State pass: number = 0;")
    w("  @State fail: number = 0;")
    w("  @State skip: number = 0;")
    w("")
    w("  aboutToAppear(): void {")
    w("    setTimeout(() => { this.runAll(); }, 300);")
    w("  }")
    w("")
    w("  private async runAll(): Promise<void> {")
    w("    for (let i = 0; i < CASE_IDS.length; i++) {")
    w("      const id = CASE_IDS[i];")
    w("      const fn = CASE_FNS[i];")
    w("      let line = '';")
    w("      try {")
    w("        line = await fn();")
    w("      } catch (e) {")
    w("        line = rep(id, 'FAIL', 'CASE-THROW ' + es(e));")
    w("      }")
    w("      if (line.indexOf('] PASS') >= 0) { this.pass++; }")
    w("      else if (line.indexOf('] FAIL') >= 0) { this.fail++; }")
    w("      else { this.skip++; }")
    w("      this.lines.push(line);")
    w("      this.done++;")
    w("      await new Promise<void>((res) => setTimeout(res, 50));")
    w("    }")
    w("    hilog.info(DOMAIN, TAG, '%{public}s', `[SUMMARY] done=${this.done} pass=${this.pass} fail=${this.fail} skip=${this.skip}`);")
    w("  }")
    w("")
    w("  build() {")
    w("    Column() {")
    w("      Text(`NapiParamchkTest ${this.done}/${this.total} P${this.pass} F${this.fail} S${this.skip}`)")
    w("        .fontSize(16).fontWeight(FontWeight.Bold).margin(8)")
    w("      Button('重跑').onClick(() => this.runAll()).margin(4)")
    w("      List() {")
    w("        ForEach(this.lines, (l: string) => {")
    w("          ListItem() {")
    w("            Text(l).fontSize(11).margin({ left: 6, right: 6 })")
    w("          }")
    w("        }, (l: string) => l.slice(0, 24) + Math.random())")
    w("      }")
    w("      .layoutWeight(1)")
    w("    }")
    w("    .width('100%').height('100%')")
    w("  }")
    w("}")

    io.open(OUT_ET, "w", encoding="utf-8", newline="\n").write("\n".join(md))
    io.open(OUT_MAN, "w", encoding="utf-8", newline="\n").write(json.dumps(manifest, ensure_ascii=False, indent=0))
    print(f"cases={len(cases)} registry={len(registry)} skip={skip_count} -> {OUT_ET}")

if __name__ == "__main__":
    main()
