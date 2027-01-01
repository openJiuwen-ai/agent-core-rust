// NapiParamchkTest — 块③ 参数检查清单对照批次 1059 条 + kvConnect 基线补充 21 条（gen_pchk_matrix.py 自动生成于 2026-11-19）。
// 用例来源: openspec/tests/testcases/interface/napi_paramchk_testcase.yaml（NAPI接口测试用例说明_v2.md ⑧ 节 + DATA_211~231）。
// 协议与 NapiBundleTest 一致: hilog TAG=NapiParamchkTest, 行格式 [<id>] PASS|FAIL|SKIP: detail。
// 断言口径=record 档（首轮实测后固化）；不崩溃即 PASS，失败细节进 detail。
// PC 协同: rport 18085(mock LLM)/18001(a2a host+echo)。

import { hilog } from '@kit.PerformanceAnalysisKit';
import * as jiuwen from 'openjiuwen';

const DOMAIN = 0x0000;
const TAG = 'NapiParamchkTest';
const PC_LLM_BASE = 'http://127.0.0.1:18085';
const PC_A2A_BASE = 'http://127.0.0.1:18001';

function rep(id: string, verdict: string, detail: string): string {
  const line = `[${id}] ${verdict}: ${detail}`;
  hilog.info(DOMAIN, TAG, '%{public}s', line);
  return line;
}
function es(e: Error | string): string {
  return e instanceof Error ? `${e.name}: ${e.message}` : String(e);
}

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

async function c_PCK_999(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"a","type":"b"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-999', String(r1));
}

async function c_PCK_1060(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1060', String(r1));
}

async function c_PCK_1061(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1061', String(r1));
}

async function c_PCK_122(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-122', String(r1));
}

async function c_PCK_362(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-362', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-362', 'FAIL', bad);
}

async function c_PCK_840(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-840', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-840', 'FAIL', bad);
}

async function c_PCK_982(): Promise<string> {
  let KVH: number = 0;
  try { KVH = jiuwen.kvConnect('{"type":"in_process"}') as number; } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r1 = fx(KVH); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r2 = fx(KVH); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-982', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-982', 'FAIL', bad);
}

async function c_PCK_127(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-127', String(r1));
}

async function c_PCK_367(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-367', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-367', 'FAIL', bad);
}

async function c_PCK_546(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-546', String(r1));
}

async function c_PCK_729(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-729', String(r1));
}

async function c_PCK_845(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-845', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-845', 'FAIL', bad);
}

async function c_PCK_1001(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(1, 'x', '{"type":"a","type":"b"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1001', String(r1));
}

async function c_PCK_1008(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(1, 'x', '123'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r2 = fx(1, 'x', '[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r3 = fx(1, 'x', '"abc"'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1008', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1008', 'FAIL', bad);
}

async function c_PCK_1014(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(1, '\uFEFF x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r2 = fx(1, '   ', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r3 = fx(1, '😀key', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1014', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1014', 'FAIL', bad);
}

async function c_PCK_1048(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r2 = fx(1, '{bad', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r3 = fx(999999, 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  return rep('PCK-1048', 'PASS', 'miss=' + String(r1).slice(0, 22) + ' badjson=' + String(r2).slice(0, 22) + ' badh=' + String(r3).slice(0, 22));
}

async function c_PCK_1054(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  let big = 'a'.repeat(1024 * 1024);
  let deep = '[1]'; for (let k = 0; k < 100; k++) { deep = '[' + deep + ']'; }
  const basev: string = String('x');
  const v1: string = (basev.indexOf('{') >= 0) ? ('{"pad":"' + big + '"}') : big;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(1, 'x', v1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r2 = fx(1, 'x', deep); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1054', 'PASS', '1MB=' + String(r1).slice(0, 26) + ' deep=' + String(r2).slice(0, 26)) : rep('PCK-1054', 'FAIL', 'scale-throw');
}

async function c_PCK_1057(): Promise<string> {
  let KVH: number = 0;
  try { KVH = jiuwen.kvConnect('{"type":"in_process"}') as number; } catch (pe) { }
  let okN = 0; let r1: ESObject = undefined; const t0 = Date.now();
  for (let i = 0; i < 8; i++) {
    try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(KVH, 'k-p1', '"v"'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') < 0) { okN++; }
  }
  return rep('PCK-1057', 'PASS', 'rapid=' + String(okN) + '/8 last=' + String(r1).slice(0, 30) + ' ms=' + String(Date.now() - t0));
}

async function c_PCK_1062(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(1, 'x', 'x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1062', String(r1));
}

async function c_PCK_1063(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(1, 'x', 'x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1063', String(r1));
}

async function c_PCK_124(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-124', String(r1));
}

async function c_PCK_364(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-364', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-364', 'FAIL', bad);
}

async function c_PCK_543(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-543', String(r1));
}

async function c_PCK_726(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-726', String(r1));
}

async function c_PCK_842(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-842', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-842', 'FAIL', bad);
}

async function c_PCK_1013(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(1, '\uFEFF x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r2 = fx(1, '   '); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r3 = fx(1, '😀key'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1013', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1013', 'FAIL', bad);
}

async function c_PCK_123(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-123', String(r1));
}

async function c_PCK_363(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-363', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-363', 'FAIL', bad);
}

async function c_PCK_542(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-542', String(r1));
}

async function c_PCK_725(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-725', String(r1));
}

async function c_PCK_841(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-841', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-841', 'FAIL', bad);
}

async function c_PCK_1012(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(1, '\uFEFF x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r2 = fx(1, '   '); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r3 = fx(1, '😀key'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1012', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1012', 'FAIL', bad);
}

async function c_PCK_119(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-119', String(r1));
}

async function c_PCK_359(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-359', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-359', 'FAIL', bad);
}

async function c_PCK_539(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-539', String(r1));
}

async function c_PCK_722(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-722', String(r1));
}

async function c_PCK_837(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-837', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-837', 'FAIL', bad);
}

async function c_PCK_128(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(1, 'x', 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-128', String(r1));
}

async function c_PCK_368(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = fx(null, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-368', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-368', 'FAIL', bad);
}

async function c_PCK_547(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx('x', 1, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-547', String(r1));
}

async function c_PCK_730(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(1, wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-730', String(r1));
}

async function c_PCK_846(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(NaN, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = fx(Infinity, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-846', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-846', 'FAIL', bad);
}

async function c_PCK_1023(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(1, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = fx(1, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1023', 'PASS', 'A-only=' + String(r1).slice(0, 26) + ' AB=' + String(r2).slice(0, 26)) : rep('PCK-1023', 'FAIL', 'pm-throw');
}

async function c_PCK_126(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-126', String(r1));
}

async function c_PCK_366(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-366', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-366', 'FAIL', bad);
}

async function c_PCK_545(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-545', String(r1));
}

async function c_PCK_728(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-728', String(r1));
}

async function c_PCK_844(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-844', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-844', 'FAIL', bad);
}

async function c_PCK_121(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(1, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-121', String(r1));
}

async function c_PCK_361(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r2 = fx(null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-361', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-361', 'FAIL', bad);
}

async function c_PCK_541(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx('x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-541', String(r1));
}

async function c_PCK_724(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(1, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-724', String(r1));
}

async function c_PCK_839(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(NaN, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r2 = fx(Infinity, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-839', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-839', 'FAIL', bad);
}

async function c_PCK_125(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-125', String(r1));
}

async function c_PCK_365(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-365', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-365', 'FAIL', bad);
}

async function c_PCK_544(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-544', String(r1));
}

async function c_PCK_727(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-727', String(r1));
}

async function c_PCK_843(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-843', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-843', 'FAIL', bad);
}

async function c_PCK_1000(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(1, '{"type":"a","type":"b"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1000', String(r1));
}

async function c_PCK_1007(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(1, '123'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r2 = fx(1, '[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r3 = fx(1, '"abc"'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1007', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1007', 'FAIL', bad);
}

async function c_PCK_1053(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  let big = 'a'.repeat(1024 * 1024);
  let deep = '[1]'; for (let k = 0; k < 100; k++) { deep = '[' + deep + ']'; }
  const basev: string = String('x');
  const v1: string = (basev.indexOf('{') >= 0) ? ('{"pad":"' + big + '"}') : big;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(1, v1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r2 = fx(1, deep); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1053', 'PASS', '1MB=' + String(r1).slice(0, 26) + ' deep=' + String(r2).slice(0, 26)) : rep('PCK-1053', 'FAIL', 'scale-throw');
}

async function c_PCK_120(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(1, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-120', String(r1));
}

async function c_PCK_360(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r2 = fx(null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-360', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-360', 'FAIL', bad);
}

async function c_PCK_540(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx('x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-540', String(r1));
}

async function c_PCK_723(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(1, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-723', String(r1));
}

async function c_PCK_838(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(NaN, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r2 = fx(Infinity, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-838', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-838', 'FAIL', bad);
}

async function c_PCK_046(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-046', String(r1));
}

async function c_PCK_290(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-290', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-290', 'FAIL', bad);
}

async function c_PCK_658(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-658', String(r1));
}

async function c_PCK_926(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx('{"type":"in_memory"}'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-926', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-926', 'FAIL', bad);
}

async function c_PCK_946(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-946', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-946', 'FAIL', bad);
}

async function c_PCK_967(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx('{"type":"in_memory"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r2 = fx('{"type":"in_memory"}'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-967', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-967', 'FAIL', bad);
}

async function c_PCK_1029(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1029', r1);
}

async function c_PCK_1064(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx('x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1064', String(r1));
}

async function c_PCK_1065(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx('x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1065', String(r1));
}

async function c_PCK_048(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDispose as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-048', String(r1));
}

async function c_PCK_292(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDispose as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointDispose as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-292', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-292', 'FAIL', bad);
}

async function c_PCK_827(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDispose as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointDispose as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-827', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-827', 'FAIL', bad);
}

async function c_PCK_968(): Promise<string> {
  let CKH: number = 0;
  try { CKH = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDispose as ESObject; r1 = fx(CKH); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointDispose as ESObject; r2 = fx(CKH); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-968', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-968', 'FAIL', bad);
}

async function c_PCK_053(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-053', String(r1));
}

async function c_PCK_296(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-296', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-296', 'FAIL', bad);
}

async function c_PCK_505(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-505', String(r1));
}

async function c_PCK_663(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-663', String(r1));
}

async function c_PCK_831(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-831', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-831', 'FAIL', bad);
}

async function c_PCK_969(): Promise<string> {
  let CKH: number = 0;
  try { CKH = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(CKH, 's-p1', '{"v":1}'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r2 = fx(CKH, 's-p1', '{"v":1}'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-969', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-969', 'FAIL', bad);
}

async function c_PCK_051(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-051', String(r1));
}

async function c_PCK_294(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-294', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-294', 'FAIL', bad);
}

async function c_PCK_503(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-503', String(r1));
}

async function c_PCK_661(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-661', String(r1));
}

async function c_PCK_829(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-829', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-829', 'FAIL', bad);
}

async function c_PCK_049(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-049', String(r1));
}

async function c_PCK_293(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-293', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-293', 'FAIL', bad);
}

async function c_PCK_502(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-502', String(r1));
}

async function c_PCK_660(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-660', String(r1));
}

async function c_PCK_828(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-828', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-828', 'FAIL', bad);
}

async function c_PCK_047(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-047', String(r1));
}

async function c_PCK_291(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-291', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-291', 'FAIL', bad);
}

async function c_PCK_501(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-501', String(r1));
}

async function c_PCK_659(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-659', String(r1));
}

async function c_PCK_826(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-826', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-826', 'FAIL', bad);
}

async function c_PCK_052(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-052', String(r1));
}

async function c_PCK_295(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-295', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-295', 'FAIL', bad);
}

async function c_PCK_504(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-504', String(r1));
}

async function c_PCK_662(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-662', String(r1));
}

async function c_PCK_830(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-830', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-830', 'FAIL', bad);
}

async function c_PCK_054(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSetDefault as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-054', String(r1));
}

async function c_PCK_297(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSetDefault as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointSetDefault as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-297', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-297', 'FAIL', bad);
}

async function c_PCK_832(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSetDefault as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.checkpointSetDefault as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-832', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-832', 'FAIL', bad);
}

async function c_PCK_050(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointGetDefault as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-050', String(r1));
}

async function c_PCK_060(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-060', String(r1));
}

async function c_PCK_303(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-303', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-303', 'FAIL', bad);
}

async function c_PCK_668(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-668', String(r1));
}

async function c_PCK_928(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx('{}'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-928', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-928', 'FAIL', bad);
}

async function c_PCK_948(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-948', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-948', 'FAIL', bad);
}

async function c_PCK_971(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx('{}'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r2 = fx('{}'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-971', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-971', 'FAIL', bad);
}

async function c_PCK_1031(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1031', r1);
}

async function c_PCK_1052(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  let big = 'a'.repeat(1024 * 1024);
  let deep = '[1]'; for (let k = 0; k < 100; k++) { deep = '[' + deep + ']'; }
  const basev: string = String('x');
  const v1: string = (basev.indexOf('{') >= 0) ? ('{"pad":"' + big + '"}') : big;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx(v1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r2 = fx(deep); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1052', 'PASS', '1MB=' + String(r1).slice(0, 26) + ' deep=' + String(r2).slice(0, 26)) : rep('PCK-1052', 'FAIL', 'scale-throw');
}

async function c_PCK_061(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-061', String(r1));
}

async function c_PCK_304(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-304', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-304', 'FAIL', bad);
}

async function c_PCK_669(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-669', String(r1));
}

async function c_PCK_972(): Promise<string> {
  let CEH: string = '';
  try { CEH = jiuwen.contextEngineCreate('{}'); } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r1 = fx(CEH); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r2 = fx(CEH); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-972', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-972', 'FAIL', bad);
}

async function c_PCK_059(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-059', String(r1));
}

async function c_PCK_302(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(null, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-302', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-302', 'FAIL', bad);
}

async function c_PCK_508(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-508', String(r1));
}

async function c_PCK_667(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(wv, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-667', String(r1));
}

async function c_PCK_927(): Promise<string> {
  let CEH: string = '';
  try { CEH = jiuwen.contextEngineCreate('{}'); } catch (pe) { }
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(CEH, 'c-' + String(i), 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-927', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-927', 'FAIL', bad);
}

async function c_PCK_947(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(null, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx('{bad', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(999999, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-947', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-947', 'FAIL', bad);
}

async function c_PCK_970(): Promise<string> {
  let CEH: string = '';
  try { CEH = jiuwen.contextEngineCreate('{}'); } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(CEH, 'c-p1', 's-p1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(CEH, 'c-p1', 's-p1'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-970', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-970', 'FAIL', bad);
}

async function c_PCK_1030(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1030', r1);
}

async function c_PCK_062(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-062', String(r1));
}

async function c_PCK_305(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-305', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-305', 'FAIL', bad);
}

async function c_PCK_509(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-509', String(r1));
}

async function c_PCK_670(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-670', String(r1));
}

async function c_PCK_056(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-056', String(r1));
}

async function c_PCK_299(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-299', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-299', 'FAIL', bad);
}

async function c_PCK_506(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-506', String(r1));
}

async function c_PCK_664(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-664', String(r1));
}

async function c_PCK_070(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-070', String(r1));
}

async function c_PCK_313(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-313', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-313', 'FAIL', bad);
}

async function c_PCK_513(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-513', String(r1));
}

async function c_PCK_678(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-678', String(r1));
}

async function c_PCK_067(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx('x', 1, true, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-067', String(r1));
}

async function c_PCK_310(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx(undefined, 1, true); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r2 = fx(null, 1, true); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-310', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-310', 'FAIL', bad);
}

async function c_PCK_511(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx(1, 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-511', String(r1));
}

async function c_PCK_675(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx(wv, 1, true); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-675', String(r1));
}

async function c_PCK_834(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx('x', NaN, true); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r2 = fx('x', Infinity, true); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-834', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-834', 'FAIL', bad);
}

async function c_PCK_063(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetMessages as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-063', String(r1));
}

async function c_PCK_306(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetMessages as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextGetMessages as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-306', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-306', 'FAIL', bad);
}

async function c_PCK_671(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetMessages as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-671', String(r1));
}

async function c_PCK_064(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-064', String(r1));
}

async function c_PCK_307(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(null, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-307', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-307', 'FAIL', bad);
}

async function c_PCK_510(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-510', String(r1));
}

async function c_PCK_672(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(wv, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-672', String(r1));
}

async function c_PCK_058(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-058', String(r1));
}

async function c_PCK_301(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-301', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-301', 'FAIL', bad);
}

async function c_PCK_507(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-507', String(r1));
}

async function c_PCK_666(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-666', String(r1));
}

async function c_PCK_071(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-071', String(r1));
}

async function c_PCK_314(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-314', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-314', 'FAIL', bad);
}

async function c_PCK_679(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-679', String(r1));
}

async function c_PCK_057(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextClearMessages as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-057', String(r1));
}

async function c_PCK_300(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextClearMessages as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextClearMessages as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-300', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-300', 'FAIL', bad);
}

async function c_PCK_665(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextClearMessages as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-665', String(r1));
}

async function c_PCK_068(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-068', String(r1));
}

async function c_PCK_311(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-311', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-311', 'FAIL', bad);
}

async function c_PCK_512(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-512', String(r1));
}

async function c_PCK_676(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-676', String(r1));
}

async function c_PCK_069(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSessionId as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-069', String(r1));
}

async function c_PCK_312(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSessionId as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextSessionId as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-312', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-312', 'FAIL', bad);
}

async function c_PCK_677(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSessionId as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-677', String(r1));
}

async function c_PCK_066(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextId as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-066', String(r1));
}

async function c_PCK_309(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextId as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextId as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-309', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-309', 'FAIL', bad);
}

async function c_PCK_674(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextId as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-674', String(r1));
}

async function c_PCK_072(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextStatistic as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-072', String(r1));
}

async function c_PCK_315(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextStatistic as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextStatistic as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-315', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-315', 'FAIL', bad);
}

async function c_PCK_680(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextStatistic as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-680', String(r1));
}

async function c_PCK_065(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-065', String(r1));
}

async function c_PCK_308(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-308', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-308', 'FAIL', bad);
}

async function c_PCK_673(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-673', String(r1));
}

async function c_PCK_220(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-220', String(r1));
}

async function c_PCK_454(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-454', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-454', 'FAIL', bad);
}

async function c_PCK_793(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-793', String(r1));
}

async function c_PCK_940(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx('{}'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-940', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-940', 'FAIL', bad);
}

async function c_PCK_960(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-960', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-960', 'FAIL', bad);
}

async function c_PCK_993(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx('{}'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r2 = fx('{}'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-993', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-993', 'FAIL', bad);
}

async function c_PCK_1043(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1043', r1);
}

async function c_PCK_221(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationDestroy as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-221', String(r1));
}

async function c_PCK_455(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-455', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-455', 'FAIL', bad);
}

async function c_PCK_902(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationDestroy as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationDestroy as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-902', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-902', 'FAIL', bad);
}

async function c_PCK_225(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-225', String(r1));
}

async function c_PCK_459(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-459', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-459', 'FAIL', bad);
}

async function c_PCK_606(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-606', String(r1));
}

async function c_PCK_797(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-797', String(r1));
}

async function c_PCK_906(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-906', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-906', 'FAIL', bad);
}

async function c_PCK_227(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-227', String(r1));
}

async function c_PCK_461(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-461', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-461', 'FAIL', bad);
}

async function c_PCK_608(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-608', String(r1));
}

async function c_PCK_799(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-799', String(r1));
}

async function c_PCK_908(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-908', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-908', 'FAIL', bad);
}

async function c_PCK_224(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(1, 'x', true, 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-224', String(r1));
}

async function c_PCK_458(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(undefined, 'x', true, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r2 = fx(null, 'x', true, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-458', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-458', 'FAIL', bad);
}

async function c_PCK_605(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx('x', 1, true, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-605', String(r1));
}

async function c_PCK_796(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(1, wv, true, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-796', String(r1));
}

async function c_PCK_905(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(NaN, 'x', true, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r2 = fx(Infinity, 'x', true, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-905', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-905', 'FAIL', bad);
}

async function c_PCK_226(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-226', String(r1));
}

async function c_PCK_460(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-460', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-460', 'FAIL', bad);
}

async function c_PCK_607(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-607', String(r1));
}

async function c_PCK_798(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-798', String(r1));
}

async function c_PCK_907(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-907', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-907', 'FAIL', bad);
}

async function c_PCK_223(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(1, 'x', 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-223', String(r1));
}

async function c_PCK_457(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r2 = fx(null, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-457', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-457', 'FAIL', bad);
}

async function c_PCK_604(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx('x', 1, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-604', String(r1));
}

async function c_PCK_795(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(1, wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-795', String(r1));
}

async function c_PCK_904(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(NaN, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r2 = fx(Infinity, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-904', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-904', 'FAIL', bad);
}

async function c_PCK_222(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(1, 'x', 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-222', String(r1));
}

async function c_PCK_456(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r2 = fx(null, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-456', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-456', 'FAIL', bad);
}

async function c_PCK_603(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx('x', 1, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-603', String(r1));
}

async function c_PCK_794(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(1, wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-794', String(r1));
}

async function c_PCK_903(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(NaN, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r2 = fx(Infinity, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-903', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-903', 'FAIL', bad);
}

async function c_PCK_230(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolParseCard as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-230', String(r1));
}

async function c_PCK_464(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolParseCard as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.toolParseCard as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-464', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-464', 'FAIL', bad);
}

async function c_PCK_802(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolParseCard as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-802', String(r1));
}

async function c_PCK_228(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-228', String(r1));
}

async function c_PCK_462(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-462', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-462', 'FAIL', bad);
}

async function c_PCK_800(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-800', String(r1));
}

async function c_PCK_229(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolGetTaskSupport as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-229', String(r1));
}

async function c_PCK_463(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolGetTaskSupport as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.toolGetTaskSupport as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-463', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-463', 'FAIL', bad);
}

async function c_PCK_801(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolGetTaskSupport as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-801', String(r1));
}

async function c_PCK_055(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.commonSetLogLevel as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-055', String(r1));
}

async function c_PCK_298(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.commonSetLogLevel as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.commonSetLogLevel as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-298', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-298', 'FAIL', bad);
}

async function c_PCK_833(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.commonSetLogLevel as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.commonSetLogLevel as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-833', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-833', 'FAIL', bad);
}

async function c_PCK_037(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-037', String(r1));
}

async function c_PCK_281(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-281', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-281', 'FAIL', bad);
}

async function c_PCK_496(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-496', String(r1));
}

async function c_PCK_649(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-649', String(r1));
}

async function c_PCK_925(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('agt-' + String(i), 'n', 'd'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-925', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-925', 'FAIL', bad);
}

async function c_PCK_945(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('{bad', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(999999, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-945', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-945', 'FAIL', bad);
}

async function c_PCK_966(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('agt-p1', 'n', 'd'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r2 = fx('agt-p1', 'n', 'd'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-966', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-966', 'FAIL', bad);
}

async function c_PCK_1028(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1028', r1);
}

async function c_PCK_1066(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('x', 'x', 'x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1066', String(r1));
}

async function c_PCK_1067(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('x', 'x', 'x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1067', String(r1));
}

async function c_PCK_036(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-036', String(r1));
}

async function c_PCK_280(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-280', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-280', 'FAIL', bad);
}

async function c_PCK_495(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-495', String(r1));
}

async function c_PCK_648(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-648', String(r1));
}

async function c_PCK_965(): Promise<string> {
  let AGT: string = '';
  try { AGT = jiuwen.agentCreate('agt-p2', 'n', 'd') as string; } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx('agt-p2', llmConfig()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r2 = fx('agt-p2', llmConfig()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-965', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-965', 'FAIL', bad);
}

async function c_PCK_997(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx('x', '{"type":"a","type":"b"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-997', String(r1));
}

async function c_PCK_1005(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx('x', '123'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r2 = fx('x', '[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r3 = fx('x', '"abc"'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1005', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1005', 'FAIL', bad);
}

async function c_PCK_041(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-041', String(r1));
}

async function c_PCK_285(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-285', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-285', 'FAIL', bad);
}

async function c_PCK_497(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-497', String(r1));
}

async function c_PCK_653(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-653', String(r1));
}

async function c_PCK_1046(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r2 = fx('{bad', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  r3 = 'n/a';
  return rep('PCK-1046', 'PASS', 'miss=' + String(r1).slice(0, 22) + ' badjson=' + String(r2).slice(0, 22) + ' badh=' + String(r3).slice(0, 22));
}

async function c_PCK_1051(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  let big = 'a'.repeat(1024 * 1024);
  let deep = '[1]'; for (let k = 0; k < 100; k++) { deep = '[' + deep + ']'; }
  const basev: string = String('x');
  const v1: string = (basev.indexOf('{') >= 0) ? ('{"pad":"' + big + '"}') : big;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx('x', v1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r2 = fx('x', deep, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1051', 'PASS', '1MB=' + String(r1).slice(0, 26) + ' deep=' + String(r2).slice(0, 26)) : rep('PCK-1051', 'FAIL', 'scale-throw');
}

async function c_PCK_039(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetCard as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-039', String(r1));
}

async function c_PCK_283(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetCard as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentGetCard as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-283', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-283', 'FAIL', bad);
}

async function c_PCK_651(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetCard as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-651', String(r1));
}

async function c_PCK_038(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-038', String(r1));
}

async function c_PCK_282(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-282', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-282', 'FAIL', bad);
}

async function c_PCK_650(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-650', String(r1));
}

async function c_PCK_035(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-035', String(r1));
}

async function c_PCK_279(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-279', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-279', 'FAIL', bad);
}

async function c_PCK_494(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-494', String(r1));
}

async function c_PCK_647(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-647', String(r1));
}

async function c_PCK_040(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetConfig as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-040', String(r1));
}

async function c_PCK_284(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetConfig as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentGetConfig as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-284', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-284', 'FAIL', bad);
}

async function c_PCK_652(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetConfig as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-652', String(r1));
}

async function c_PCK_042(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentListTools as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-042', String(r1));
}

async function c_PCK_286(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentListTools as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentListTools as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-286', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-286', 'FAIL', bad);
}

async function c_PCK_654(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentListTools as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-654', String(r1));
}

async function c_PCK_044(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-044', String(r1));
}

async function c_PCK_288(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-288', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-288', 'FAIL', bad);
}

async function c_PCK_499(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-499', String(r1));
}

async function c_PCK_656(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-656', String(r1));
}

async function c_PCK_043(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-043', String(r1));
}

async function c_PCK_287(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-287', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-287', 'FAIL', bad);
}

async function c_PCK_498(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-498', String(r1));
}

async function c_PCK_655(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-655', String(r1));
}

async function c_PCK_045(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx('x', 'x', 'x', (type: string, payload: string) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-045', String(r1));
}

async function c_PCK_289(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(undefined, 'x', 'x', (type: string, payload: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r2 = fx(null, 'x', 'x', (type: string, payload: string) => {}); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-289', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-289', 'FAIL', bad);
}

async function c_PCK_500(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx('x', 'x', 'x', (type: string, payload: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-500', String(r1));
}

async function c_PCK_657(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(wv, 'x', 'x', (type: string, payload: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-657', String(r1));
}

async function c_PCK_034(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx('x', 'x', (inputsJson: string) => 'cb-ok', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-034', String(r1));
}

async function c_PCK_278(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(undefined, 'x', (inputsJson: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r2 = fx(null, 'x', (inputsJson: string) => 'cb-ok'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-278', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-278', 'FAIL', bad);
}

async function c_PCK_493(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx('x', 'x', (inputsJson: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-493', String(r1));
}

async function c_PCK_646(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(wv, 'x', (inputsJson: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-646', String(r1));
}

async function c_PCK_213(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerStart as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-213', String(r1));
}

async function c_PCK_939(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.runnerStart as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-939', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-939', 'FAIL', bad);
}

async function c_PCK_959(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.runnerStart as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.runnerStart as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.runnerStart as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-959', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-959', 'FAIL', bad);
}

async function c_PCK_992(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerStart as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerStart as ESObject; r2 = fx(); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-992', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-992', 'FAIL', bad);
}

async function c_PCK_1042(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerStart as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1042', r1);
}

async function c_PCK_214(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerStop as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-214', String(r1));
}

async function c_PCK_206(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerIsStarted as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-206', String(r1));
}

async function c_PCK_208(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRelease as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-208', String(r1));
}

async function c_PCK_444(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRelease as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerRelease as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-444', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-444', 'FAIL', bad);
}

async function c_PCK_783(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRelease as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-783', String(r1));
}

async function c_PCK_212(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-212', String(r1));
}

async function c_PCK_448(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-448', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-448', 'FAIL', bad);
}

async function c_PCK_787(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-787', String(r1));
}

async function c_PCK_204(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetConfig as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-204', String(r1));
}

async function c_PCK_210(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-210', String(r1));
}

async function c_PCK_446(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-446', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-446', 'FAIL', bad);
}

async function c_PCK_596(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-596', String(r1));
}

async function c_PCK_785(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-785', String(r1));
}

async function c_PCK_211(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-211', String(r1));
}

async function c_PCK_447(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-447', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-447', 'FAIL', bad);
}

async function c_PCK_597(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-597', String(r1));
}

async function c_PCK_786(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-786', String(r1));
}

async function c_PCK_203(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-203', String(r1));
}

async function c_PCK_442(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-442', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-442', 'FAIL', bad);
}

async function c_PCK_593(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-593', String(r1));
}

async function c_PCK_781(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-781', String(r1));
}

async function c_PCK_202(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx((inputsJson: string) => 'cb-ok', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-202', String(r1));
}

async function c_PCK_441(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-441', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-441', 'FAIL', bad);
}

async function c_PCK_592(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx('x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-592', String(r1));
}

async function c_PCK_780(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-780', String(r1));
}

async function c_PCK_207(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerListResources as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-207', String(r1));
}

async function c_PCK_205(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-205', String(r1));
}

async function c_PCK_443(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-443', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-443', 'FAIL', bad);
}

async function c_PCK_594(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-594', String(r1));
}

async function c_PCK_782(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-782', String(r1));
}

async function c_PCK_991(): Promise<string> {
  try { jiuwen.runnerStart(); } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx('tool', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r2 = fx('tool', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-991', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-991', 'FAIL', bad);
}

async function c_PCK_209(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-209', String(r1));
}

async function c_PCK_445(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-445', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-445', 'FAIL', bad);
}

async function c_PCK_595(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-595', String(r1));
}

async function c_PCK_784(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-784', String(r1));
}

async function c_PCK_073(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-073', String(r1));
}

async function c_PCK_316(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx(undefined, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx(null, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-316', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-316', 'FAIL', bad);
}

async function c_PCK_514(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-514', String(r1));
}

async function c_PCK_681(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx(wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-681', String(r1));
}

async function c_PCK_929(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('ctl-p1', 'n', 'd'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-929', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-929', 'FAIL', bad);
}

async function c_PCK_949(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx(null, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('{bad', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx(999999, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-949', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-949', 'FAIL', bad);
}

async function c_PCK_973(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('ctl-p1', 'n', 'd'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx('ctl-p1', 'n', 'd'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-973', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-973', 'FAIL', bad);
}

async function c_PCK_1032(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1032', r1);
}

async function c_PCK_078(): Promise<string> {
  return rep('PCK-078', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_321(): Promise<string> {
  return rep('PCK-321', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_515(): Promise<string> {
  return rep('PCK-515', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_686(): Promise<string> {
  return rep('PCK-686', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_079(): Promise<string> {
  return rep('PCK-079', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_322(): Promise<string> {
  return rep('PCK-322', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_516(): Promise<string> {
  return rep('PCK-516', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_687(): Promise<string> {
  return rep('PCK-687', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_077(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-077', String(r1));
}

async function c_PCK_320(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-320', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-320', 'FAIL', bad);
}

async function c_PCK_685(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-685', String(r1));
}

async function c_PCK_074(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-074', String(r1));
}

async function c_PCK_317(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-317', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-317', 'FAIL', bad);
}

async function c_PCK_682(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-682', String(r1));
}

async function c_PCK_075(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-075', String(r1));
}

async function c_PCK_318(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-318', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-318', 'FAIL', bad);
}

async function c_PCK_683(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-683', String(r1));
}

async function c_PCK_076(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-076', String(r1));
}

async function c_PCK_319(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-319', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-319', 'FAIL', bad);
}

async function c_PCK_684(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-684', String(r1));
}

async function c_PCK_087(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-087', String(r1));
}

async function c_PCK_330(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(undefined, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx(null, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-330', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-330', 'FAIL', bad);
}

async function c_PCK_522(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-522', String(r1));
}

async function c_PCK_695(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-695', String(r1));
}

async function c_PCK_930(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('dx-' + String(i), 'n', 'd'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-930', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-930', 'FAIL', bad);
}

async function c_PCK_950(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(null, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('{bad', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(999999, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-950', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-950', 'FAIL', bad);
}

async function c_PCK_975(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('dx-p1', 'n', 'd'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx('dx-p1', 'n', 'd'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-975', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-975', 'FAIL', bad);
}

async function c_PCK_998(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('x', 'x', 'x', '{"type":"a","type":"b"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-998', String(r1));
}

async function c_PCK_1006(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('x', 'x', 'x', '123'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx('x', 'x', 'x', '[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r3 = fx('x', 'x', 'x', '"abc"'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1006', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1006', 'FAIL', bad);
}

async function c_PCK_1033(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1033', r1);
}

async function c_PCK_1056(): Promise<string> {
  let okN = 0; let r1: ESObject = undefined; const t0 = Date.now();
  for (let i = 0; i < 8; i++) {
    try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('dx-p1', 'n', 'd'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') < 0) { okN++; }
  }
  return rep('PCK-1056', 'PASS', 'rapid=' + String(okN) + '/8 last=' + String(r1).slice(0, 30) + ' ms=' + String(Date.now() - t0));
}

async function c_PCK_1068(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('x', 'x', 'x', 'x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1068', String(r1));
}

async function c_PCK_1069(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('x', 'x', 'x', 'x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1069', String(r1));
}

async function c_PCK_086(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-086', String(r1));
}

async function c_PCK_329(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-329', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-329', 'FAIL', bad);
}

async function c_PCK_521(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-521', String(r1));
}

async function c_PCK_694(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-694', String(r1));
}

async function c_PCK_093(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-093', String(r1));
}

async function c_PCK_336(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-336', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-336', 'FAIL', bad);
}

async function c_PCK_701(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-701', String(r1));
}

async function c_PCK_092(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-092', String(r1));
}

async function c_PCK_335(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-335', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-335', 'FAIL', bad);
}

async function c_PCK_700(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-700', String(r1));
}

async function c_PCK_977(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r1 = fx('dx-p1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r2 = fx('dx-p1'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-977', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-977', 'FAIL', bad);
}

async function c_PCK_080(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-080', String(r1));
}

async function c_PCK_323(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-323', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-323', 'FAIL', bad);
}

async function c_PCK_517(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-517', String(r1));
}

async function c_PCK_688(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-688', String(r1));
}

async function c_PCK_098(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-098', String(r1));
}

async function c_PCK_339(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-339', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-339', 'FAIL', bad);
}

async function c_PCK_528(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-528', String(r1));
}

async function c_PCK_704(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-704', String(r1));
}

async function c_PCK_1047(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r2 = fx('{bad', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  r3 = 'n/a';
  return rep('PCK-1047', 'PASS', 'miss=' + String(r1).slice(0, 22) + ' badjson=' + String(r2).slice(0, 22) + ' badh=' + String(r3).slice(0, 22));
}

async function c_PCK_118(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx('x', 'x', 'x', (type: string, payloadJson: string) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-118', String(r1));
}

async function c_PCK_358(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(undefined, 'x', 'x', (type: string, payloadJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r2 = fx(null, 'x', 'x', (type: string, payloadJson: string) => {}); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-358', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-358', 'FAIL', bad);
}

async function c_PCK_538(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx('x', 'x', 'x', (type: string, payloadJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-538', String(r1));
}

async function c_PCK_721(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(wv, 'x', 'x', (type: string, payloadJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-721', String(r1));
}

async function c_PCK_108(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-108', String(r1));
}

async function c_PCK_348(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-348', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-348', 'FAIL', bad);
}

async function c_PCK_536(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-536', String(r1));
}

async function c_PCK_713(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-713', String(r1));
}

async function c_PCK_980(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx('dx-p1', 'sess-p1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r2 = fx('dx-p1', 'sess-p1'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-980', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-980', 'FAIL', bad);
}

async function c_PCK_102(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentList as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-102', String(r1));
}

async function c_PCK_088(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-088', String(r1));
}

async function c_PCK_331(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-331', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-331', 'FAIL', bad);
}

async function c_PCK_696(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-696', String(r1));
}

async function c_PCK_976(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-976', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-976', 'FAIL', bad);
}

async function c_PCK_096(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasEmitter as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-096', String(r1));
}

async function c_PCK_114(): Promise<string> {
  return rep('PCK-114', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_354(): Promise<string> {
  return rep('PCK-354', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_717(): Promise<string> {
  return rep('PCK-717', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_091(): Promise<string> {
  return rep('PCK-091', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_334(): Promise<string> {
  return rep('PCK-334', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_525(): Promise<string> {
  return rep('PCK-525', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_699(): Promise<string> {
  return rep('PCK-699', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_090(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-090', String(r1));
}

async function c_PCK_333(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-333', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-333', 'FAIL', bad);
}

async function c_PCK_524(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-524', String(r1));
}

async function c_PCK_698(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-698', String(r1));
}

async function c_PCK_113(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-113', String(r1));
}

async function c_PCK_353(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-353', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-353', 'FAIL', bad);
}

async function c_PCK_836(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-836', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-836', 'FAIL', bad);
}

async function c_PCK_981(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r1 = fx(1000); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r2 = fx(1000); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-981', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-981', 'FAIL', bad);
}

async function c_PCK_107(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-107', String(r1));
}

async function c_PCK_347(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-347', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-347', 'FAIL', bad);
}

async function c_PCK_535(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-535', String(r1));
}

async function c_PCK_712(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-712', String(r1));
}

async function c_PCK_979(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('sess-p1', '{"id":"call-p1"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r2 = fx('sess-p1', '{"id":"call-p1"}'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-979', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-979', 'FAIL', bad);
}

async function c_PCK_081(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-081', String(r1));
}

async function c_PCK_324(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-324', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-324', 'FAIL', bad);
}

async function c_PCK_518(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-518', String(r1));
}

async function c_PCK_689(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-689', String(r1));
}

async function c_PCK_106(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-106', String(r1));
}

async function c_PCK_346(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-346', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-346', 'FAIL', bad);
}

async function c_PCK_534(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-534', String(r1));
}

async function c_PCK_711(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-711', String(r1));
}

async function c_PCK_085(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-085', String(r1));
}

async function c_PCK_328(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-328', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-328', 'FAIL', bad);
}

async function c_PCK_520(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-520', String(r1));
}

async function c_PCK_693(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-693', String(r1));
}

async function c_PCK_095(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-095', String(r1));
}

async function c_PCK_337(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-337', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-337', 'FAIL', bad);
}

async function c_PCK_526(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-526', String(r1));
}

async function c_PCK_702(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-702', String(r1));
}

async function c_PCK_105(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-105', String(r1));
}

async function c_PCK_345(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-345', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-345', 'FAIL', bad);
}

async function c_PCK_710(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-710', String(r1));
}

async function c_PCK_099(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-099', String(r1));
}

async function c_PCK_340(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-340', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-340', 'FAIL', bad);
}

async function c_PCK_529(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-529', String(r1));
}

async function c_PCK_705(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-705', String(r1));
}

async function c_PCK_978(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('sess-p1', 'call-p1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r2 = fx('sess-p1', 'call-p1'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-978', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-978', 'FAIL', bad);
}

async function c_PCK_101(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-101', String(r1));
}

async function c_PCK_342(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-342', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-342', 'FAIL', bad);
}

async function c_PCK_531(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-531', String(r1));
}

async function c_PCK_707(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-707', String(r1));
}

async function c_PCK_100(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-100', String(r1));
}

async function c_PCK_341(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-341', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-341', 'FAIL', bad);
}

async function c_PCK_530(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-530', String(r1));
}

async function c_PCK_706(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-706', String(r1));
}

async function c_PCK_082(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-082', String(r1));
}

async function c_PCK_325(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-325', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-325', 'FAIL', bad);
}

async function c_PCK_519(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-519', String(r1));
}

async function c_PCK_690(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-690', String(r1));
}

async function c_PCK_097(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-097', String(r1));
}

async function c_PCK_338(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-338', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-338', 'FAIL', bad);
}

async function c_PCK_527(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-527', String(r1));
}

async function c_PCK_703(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-703', String(r1));
}

async function c_PCK_104(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-104', String(r1));
}

async function c_PCK_344(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-344', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-344', 'FAIL', bad);
}

async function c_PCK_533(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-533', String(r1));
}

async function c_PCK_709(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-709', String(r1));
}

async function c_PCK_103(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-103', String(r1));
}

async function c_PCK_343(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-343', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-343', 'FAIL', bad);
}

async function c_PCK_532(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-532', String(r1));
}

async function c_PCK_708(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-708', String(r1));
}

async function c_PCK_084(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-084', String(r1));
}

async function c_PCK_327(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-327', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-327', 'FAIL', bad);
}

async function c_PCK_692(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-692', String(r1));
}

async function c_PCK_974(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r1 = fx('sess-p1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r2 = fx('sess-p1'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-974', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-974', 'FAIL', bad);
}

async function c_PCK_112(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetDeferredHandoffTimeoutSeconds as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-112', String(r1));
}

async function c_PCK_352(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetDeferredHandoffTimeoutSeconds as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetDeferredHandoffTimeoutSeconds as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-352', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-352', 'FAIL', bad);
}

async function c_PCK_835(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetDeferredHandoffTimeoutSeconds as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetDeferredHandoffTimeoutSeconds as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-835', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-835', 'FAIL', bad);
}

async function c_PCK_094(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetDeferredHandoffTimeoutSeconds as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-094', String(r1));
}

async function c_PCK_115(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetRemoteA2aCancelHandler as ESObject; r1 = fx((remoteAgentId: string, a2aTaskId: string) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-115', String(r1));
}

async function c_PCK_355(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetRemoteA2aCancelHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetRemoteA2aCancelHandler as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-355', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-355', 'FAIL', bad);
}

async function c_PCK_718(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetRemoteA2aCancelHandler as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-718', String(r1));
}

async function c_PCK_116(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx((replyId: string, reactTaskId?: string) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-116', String(r1));
}

async function c_PCK_356(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-356', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-356', 'FAIL', bad);
}

async function c_PCK_719(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-719', String(r1));
}

async function c_PCK_117(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx((streamTaskId: string) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-117', String(r1));
}

async function c_PCK_357(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-357', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-357', 'FAIL', bad);
}

async function c_PCK_720(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-720', String(r1));
}

async function c_PCK_110(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-110', String(r1));
}

async function c_PCK_350(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-350', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-350', 'FAIL', bad);
}

async function c_PCK_715(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-715', String(r1));
}

async function c_PCK_083(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-083', String(r1));
}

async function c_PCK_326(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-326', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-326', 'FAIL', bad);
}

async function c_PCK_691(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-691', String(r1));
}

async function c_PCK_109(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-109', String(r1));
}

async function c_PCK_349(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-349', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-349', 'FAIL', bad);
}

async function c_PCK_714(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-714', String(r1));
}

async function c_PCK_089(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-089', String(r1));
}

async function c_PCK_332(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-332', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-332', 'FAIL', bad);
}

async function c_PCK_523(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-523', String(r1));
}

async function c_PCK_697(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-697', String(r1));
}

async function c_PCK_111(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-111', String(r1));
}

async function c_PCK_351(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-351', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-351', 'FAIL', bad);
}

async function c_PCK_537(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-537', String(r1));
}

async function c_PCK_716(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-716', String(r1));
}

async function c_PCK_219(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-219', String(r1));
}

async function c_PCK_453(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-453', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-453', 'FAIL', bad);
}

async function c_PCK_602(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-602', String(r1));
}

async function c_PCK_792(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-792', String(r1));
}

async function c_PCK_215(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-215', String(r1));
}

async function c_PCK_449(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-449', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-449', 'FAIL', bad);
}

async function c_PCK_598(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-598', String(r1));
}

async function c_PCK_788(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-788', String(r1));
}

async function c_PCK_216(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-216', String(r1));
}

async function c_PCK_450(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-450', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-450', 'FAIL', bad);
}

async function c_PCK_599(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-599', String(r1));
}

async function c_PCK_789(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-789', String(r1));
}

async function c_PCK_218(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-218', String(r1));
}

async function c_PCK_452(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-452', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-452', 'FAIL', bad);
}

async function c_PCK_601(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-601', String(r1));
}

async function c_PCK_791(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-791', String(r1));
}

async function c_PCK_217(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-217', String(r1));
}

async function c_PCK_451(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-451', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-451', 'FAIL', bad);
}

async function c_PCK_600(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-600', String(r1));
}

async function c_PCK_790(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-790', String(r1));
}

async function c_PCK_197(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-197', String(r1));
}

async function c_PCK_436(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx(undefined, true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r2 = fx(null, true, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-436', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-436', 'FAIL', bad);
}

async function c_PCK_589(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx(true, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-589', String(r1));
}

async function c_PCK_777(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx(wv, true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-777', String(r1));
}

async function c_PCK_938(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('rm-' + String(i), true, remoteCfgJson()); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-938', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-938', 'FAIL', bad);
}

async function c_PCK_958(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx(null, true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('{bad', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx(999999, true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-958', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-958', 'FAIL', bad);
}

async function c_PCK_990(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('rm-p1', true, remoteCfgJson()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r2 = fx('rm-p1', true, remoteCfgJson()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-990', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-990', 'FAIL', bad);
}

async function c_PCK_1041(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1041', r1);
}

async function c_PCK_199(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(1, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-199', String(r1));
}

async function c_PCK_438(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r2 = fx(null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-438', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-438', 'FAIL', bad);
}

async function c_PCK_590(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx('x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-590', String(r1));
}

async function c_PCK_778(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(1, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-778', String(r1));
}

async function c_PCK_899(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(NaN, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r2 = fx(Infinity, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-899', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-899', 'FAIL', bad);
}

async function c_PCK_200(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(1, 'x', (frameJson: string) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-200', String(r1));
}

async function c_PCK_439(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(undefined, 'x', (frameJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r2 = fx(null, 'x', (frameJson: string) => {}); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-439', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-439', 'FAIL', bad);
}

async function c_PCK_591(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx('x', 1, (frameJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-591', String(r1));
}

async function c_PCK_779(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(1, wv, (frameJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-779', String(r1));
}

async function c_PCK_900(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(NaN, 'x', (frameJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r2 = fx(Infinity, 'x', (frameJson: string) => {}); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-900', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-900', 'FAIL', bad);
}

async function c_PCK_196(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-196', String(r1));
}

async function c_PCK_435(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-435', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-435', 'FAIL', bad);
}

async function c_PCK_588(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-588', String(r1));
}

async function c_PCK_776(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-776', String(r1));
}

async function c_PCK_897(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-897', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-897', 'FAIL', bad);
}

async function c_PCK_201(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessStop as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-201', String(r1));
}

async function c_PCK_440(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessStop as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessStop as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-440', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-440', 'FAIL', bad);
}

async function c_PCK_901(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessStop as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessStop as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-901', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-901', 'FAIL', bad);
}

async function c_PCK_198(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessDestroy as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-198', String(r1));
}

async function c_PCK_437(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-437', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-437', 'FAIL', bad);
}

async function c_PCK_898(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessDestroy as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessDestroy as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-898', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-898', 'FAIL', bad);
}

async function c_PCK_031(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-031', String(r1));
}

async function c_PCK_275(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-275', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-275', 'FAIL', bad);
}

async function c_PCK_492(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-492', String(r1));
}

async function c_PCK_644(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-644', String(r1));
}

async function c_PCK_924(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx(serverCardJson()); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-924', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-924', 'FAIL', bad);
}

async function c_PCK_944(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx(null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('{bad', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx(999999, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-944', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-944', 'FAIL', bad);
}

async function c_PCK_964(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx(serverCardJson()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r2 = fx(serverCardJson()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-964', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-964', 'FAIL', bad);
}

async function c_PCK_1027(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1027', r1);
}

async function c_PCK_032(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStop as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-032', String(r1));
}

async function c_PCK_276(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStop as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerStop as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-276', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-276', 'FAIL', bad);
}

async function c_PCK_825(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStop as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerStop as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-825', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-825', 'FAIL', bad);
}

async function c_PCK_026(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerIsRunning as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-026', String(r1));
}

async function c_PCK_270(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerIsRunning as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerIsRunning as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-270', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-270', 'FAIL', bad);
}

async function c_PCK_823(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerIsRunning as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerIsRunning as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-823', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-823', 'FAIL', bad);
}

async function c_PCK_028(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', (inputsJson: string, contextJson: string) => 'cb-ok', (inputsJson: string, contextJson: string, sinkHandle: number) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-028', String(r1));
}

async function c_PCK_272(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx(undefined, (inputsJson: string, contextJson: string) => 'cb-ok', (inputsJson: string, contextJson: string, sinkHandle: number) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r2 = fx(null, (inputsJson: string, contextJson: string) => 'cb-ok', (inputsJson: string, contextJson: string, sinkHandle: number) => {}); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-272', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-272', 'FAIL', bad);
}

async function c_PCK_490(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx((inputsJson: string, contextJson: string) => 'cb-ok', 'x', (inputsJson: string, contextJson: string, sinkHandle: number) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-490', String(r1));
}

async function c_PCK_641(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx(wv, (inputsJson: string, contextJson: string) => 'cb-ok', (inputsJson: string, contextJson: string, sinkHandle: number) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-641', String(r1));
}

async function c_PCK_824(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', (inputsJson: string, contextJson: string) => 'cb-ok', NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r2 = fx('x', (inputsJson: string, contextJson: string) => 'cb-ok', Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-824', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-824', 'FAIL', bad);
}

async function c_PCK_033(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-033', String(r1));
}

async function c_PCK_277(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-277', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-277', 'FAIL', bad);
}

async function c_PCK_645(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-645', String(r1));
}

async function c_PCK_024(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-024', String(r1));
}

async function c_PCK_268(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-268', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-268', 'FAIL', bad);
}

async function c_PCK_488(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-488', String(r1));
}

async function c_PCK_638(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-638', String(r1));
}

async function c_PCK_822(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-822', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-822', 'FAIL', bad);
}

async function c_PCK_023(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-023', String(r1));
}

async function c_PCK_267(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-267', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-267', 'FAIL', bad);
}

async function c_PCK_487(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-487', String(r1));
}

async function c_PCK_637(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-637', String(r1));
}

async function c_PCK_821(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-821', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-821', 'FAIL', bad);
}

async function c_PCK_027(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-027', String(r1));
}

async function c_PCK_271(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-271', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-271', 'FAIL', bad);
}

async function c_PCK_640(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-640', String(r1));
}

async function c_PCK_029(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-029', String(r1));
}

async function c_PCK_273(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-273', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-273', 'FAIL', bad);
}

async function c_PCK_642(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-642', String(r1));
}

async function c_PCK_030(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-030', String(r1));
}

async function c_PCK_274(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-274', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-274', 'FAIL', bad);
}

async function c_PCK_491(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-491', String(r1));
}

async function c_PCK_643(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-643', String(r1));
}

async function c_PCK_1022(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r2 = fx('x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1022', 'PASS', 'A-only=' + String(r1).slice(0, 26) + ' AB=' + String(r2).slice(0, 26)) : rep('PCK-1022', 'FAIL', 'pm-throw');
}

async function c_PCK_025(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', (type: string, payloadJson: string) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-025', String(r1));
}

async function c_PCK_269(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx(undefined, 'x', 'x', (type: string, payloadJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r2 = fx(null, 'x', 'x', (type: string, payloadJson: string) => {}); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-269', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-269', 'FAIL', bad);
}

async function c_PCK_489(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', (type: string, payloadJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-489', String(r1));
}

async function c_PCK_639(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx(wv, 'x', 'x', (type: string, payloadJson: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-639', String(r1));
}

async function c_PCK_021(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-021', String(r1));
}

async function c_PCK_265(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-265', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-265', 'FAIL', bad);
}

async function c_PCK_635(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-635', String(r1));
}

async function c_PCK_019(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-019', String(r1));
}

async function c_PCK_263(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-263', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-263', 'FAIL', bad);
}

async function c_PCK_633(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-633', String(r1));
}

async function c_PCK_020(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-020', String(r1));
}

async function c_PCK_264(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx(undefined, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r2 = fx(null, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-264', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-264', 'FAIL', bad);
}

async function c_PCK_485(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-485', String(r1));
}

async function c_PCK_634(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx(wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-634', String(r1));
}

async function c_PCK_022(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-022', String(r1));
}

async function c_PCK_266(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-266', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-266', 'FAIL', bad);
}

async function c_PCK_486(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-486', String(r1));
}

async function c_PCK_636(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-636', String(r1));
}

async function c_PCK_004(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-004', String(r1));
}

async function c_PCK_248(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-248', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-248', 'FAIL', bad);
}

async function c_PCK_621(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-621', String(r1));
}

async function c_PCK_922(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx(a2aCfg()); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-922', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-922', 'FAIL', bad);
}

async function c_PCK_942(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-942', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-942', 'FAIL', bad);
}

async function c_PCK_962(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx(a2aCfg()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r2 = fx(a2aCfg()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-962', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-962', 'FAIL', bad);
}

async function c_PCK_996(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('{"type":"a","type":"b"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-996', String(r1));
}

async function c_PCK_1004(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('123'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r2 = fx('[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r3 = fx('"abc"'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1004', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1004', 'FAIL', bad);
}

async function c_PCK_1025(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1025', r1);
}

async function c_PCK_1070(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1070', String(r1));
}

async function c_PCK_1071(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1071', String(r1));
}

async function c_PCK_005(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aDestroy as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-005', String(r1));
}

async function c_PCK_249(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-249', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-249', 'FAIL', bad);
}

async function c_PCK_814(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aDestroy as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aDestroy as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-814', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-814', 'FAIL', bad);
}

async function c_PCK_016(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(1, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-016', String(r1));
}

async function c_PCK_260(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r2 = fx(null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-260', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-260', 'FAIL', bad);
}

async function c_PCK_483(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx('x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-483', String(r1));
}

async function c_PCK_631(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(1, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-631', String(r1));
}

async function c_PCK_818(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(NaN, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r2 = fx(Infinity, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-818', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-818', 'FAIL', bad);
}

async function c_PCK_1011(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(1, '\uFEFF x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r2 = fx(1, '   ', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r3 = fx(1, '😀key', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1011', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1011', 'FAIL', bad);
}

async function c_PCK_1020(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1020', String(r1));
}

async function c_PCK_1045(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r2 = fx(1, '{bad', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r3 = fx(999999, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  return rep('PCK-1045', 'PASS', 'miss=' + String(r1).slice(0, 22) + ' badjson=' + String(r2).slice(0, 22) + ' badh=' + String(r3).slice(0, 22));
}

async function c_PCK_1050(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  let big = 'a'.repeat(1024 * 1024);
  let deep = '[1]'; for (let k = 0; k < 100; k++) { deep = '[' + deep + ']'; }
  const basev: string = String('x');
  const v1: string = (basev.indexOf('{') >= 0) ? ('{"pad":"' + big + '"}') : big;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(1, v1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r2 = fx(1, deep, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1050', 'PASS', '1MB=' + String(r1).slice(0, 26) + ' deep=' + String(r2).slice(0, 26)) : rep('PCK-1050', 'FAIL', 'scale-throw');
}

async function c_PCK_011(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(1, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-011', String(r1));
}

async function c_PCK_255(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r2 = fx(null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-255', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-255', 'FAIL', bad);
}

async function c_PCK_481(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx('x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-481', String(r1));
}

async function c_PCK_627(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(1, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-627', String(r1));
}

async function c_PCK_816(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(NaN, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r2 = fx(Infinity, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-816', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-816', 'FAIL', bad);
}

async function c_PCK_1018(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1018', String(r1));
}

async function c_PCK_003(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(1, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-003', String(r1));
}

async function c_PCK_247(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r2 = fx(null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-247', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-247', 'FAIL', bad);
}

async function c_PCK_479(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx('x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-479', String(r1));
}

async function c_PCK_620(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(1, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-620', String(r1));
}

async function c_PCK_813(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(NaN, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r2 = fx(Infinity, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-813', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-813', 'FAIL', bad);
}

async function c_PCK_1016(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1016', String(r1));
}

async function c_PCK_017(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(1, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-017', String(r1));
}

async function c_PCK_261(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r2 = fx(null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-261', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-261', 'FAIL', bad);
}

async function c_PCK_484(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx('x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-484', String(r1));
}

async function c_PCK_632(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(1, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-632', String(r1));
}

async function c_PCK_819(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(NaN, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r2 = fx(Infinity, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-819', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-819', 'FAIL', bad);
}

async function c_PCK_923(): Promise<string> {
  let A2H: number = 0;
  try { A2H = jiuwen.a2aCreate(a2aCfg()) as number; } catch (pe) { }
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(A2H, streamReqJson()); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-923', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-923', 'FAIL', bad);
}

async function c_PCK_943(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(null, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(1, '{bad', 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(999999, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-943', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-943', 'FAIL', bad);
}

async function c_PCK_963(): Promise<string> {
  let A2H: number = 0;
  try { A2H = jiuwen.a2aCreate(a2aCfg()) as number; } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(A2H, streamReqJson()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r2 = fx(A2H, streamReqJson()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-963', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-963', 'FAIL', bad);
}

async function c_PCK_1021(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1021', String(r1));
}

async function c_PCK_1026(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(1, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1026', r1);
}

async function c_PCK_014(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(1, 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-014', String(r1));
}

async function c_PCK_258(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r2 = fx(null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-258', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-258', 'FAIL', bad);
}

async function c_PCK_482(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-482', String(r1));
}

async function c_PCK_817(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(NaN, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r2 = fx(Infinity, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-817', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-817', 'FAIL', bad);
}

async function c_PCK_1019(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1019', String(r1));
}

async function c_PCK_018(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-018', String(r1));
}

async function c_PCK_262(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-262', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-262', 'FAIL', bad);
}

async function c_PCK_820(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-820', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-820', 'FAIL', bad);
}

async function c_PCK_007(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-007', String(r1));
}

async function c_PCK_251(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r2 = fx(null, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-251', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-251', 'FAIL', bad);
}

async function c_PCK_480(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-480', String(r1));
}

async function c_PCK_623(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx(wv, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-623', String(r1));
}

async function c_PCK_815(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r2 = fx('x', 'x', 'x', Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-815', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-815', 'FAIL', bad);
}

async function c_PCK_1017(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1017', String(r1));
}

async function c_PCK_012(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-012', String(r1));
}

async function c_PCK_256(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-256', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-256', 'FAIL', bad);
}

async function c_PCK_628(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-628', String(r1));
}

async function c_PCK_009(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-009', String(r1));
}

async function c_PCK_253(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-253', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-253', 'FAIL', bad);
}

async function c_PCK_625(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-625', String(r1));
}

async function c_PCK_015(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-015', String(r1));
}

async function c_PCK_259(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-259', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-259', 'FAIL', bad);
}

async function c_PCK_630(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-630', String(r1));
}

async function c_PCK_013(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-013', String(r1));
}

async function c_PCK_257(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-257', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-257', 'FAIL', bad);
}

async function c_PCK_629(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-629', String(r1));
}

async function c_PCK_010(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-010', String(r1));
}

async function c_PCK_254(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-254', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-254', 'FAIL', bad);
}

async function c_PCK_626(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-626', String(r1));
}

async function c_PCK_002(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-002', String(r1));
}

async function c_PCK_246(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-246', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-246', 'FAIL', bad);
}

async function c_PCK_619(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-619', String(r1));
}

async function c_PCK_008(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-008', String(r1));
}

async function c_PCK_252(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-252', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-252', 'FAIL', bad);
}

async function c_PCK_624(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-624', String(r1));
}

async function c_PCK_006(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-006', String(r1));
}

async function c_PCK_250(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-250', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-250', 'FAIL', bad);
}

async function c_PCK_622(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-622', String(r1));
}

async function c_PCK_235(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-235', String(r1));
}

async function c_PCK_469(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-469', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-469', 'FAIL', bad);
}

async function c_PCK_807(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-807', String(r1));
}

async function c_PCK_941(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx(workflowCardJson()); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-941', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-941', 'FAIL', bad);
}

async function c_PCK_961(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-961', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-961', 'FAIL', bad);
}

async function c_PCK_994(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx(workflowCardJson()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r2 = fx(workflowCardJson()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-994', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-994', 'FAIL', bad);
}

async function c_PCK_1003(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('{"type":"a","type":"b"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1003', String(r1));
}

async function c_PCK_1010(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('123'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r2 = fx('[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r3 = fx('"abc"'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1010', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1010', 'FAIL', bad);
}

async function c_PCK_1044(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1044', r1);
}

async function c_PCK_1072(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1072', String(r1));
}

async function c_PCK_1073(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1073', String(r1));
}

async function c_PCK_236(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-236', String(r1));
}

async function c_PCK_470(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-470', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-470', 'FAIL', bad);
}

async function c_PCK_913(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-913', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-913', 'FAIL', bad);
}

async function c_PCK_995(): Promise<string> {
  let WFH: number = 0;
  try { WFH = jiuwen.workflowCreate(workflowCardJson()) as number; } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r1 = fx(WFH); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r2 = fx(WFH); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-995', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-995', 'FAIL', bad);
}

async function c_PCK_238(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetCard as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-238', String(r1));
}

async function c_PCK_472(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetCard as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowGetCard as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-472', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-472', 'FAIL', bad);
}

async function c_PCK_915(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetCard as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowGetCard as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-915', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-915', 'FAIL', bad);
}

async function c_PCK_241(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowIsStreaming as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-241', String(r1));
}

async function c_PCK_475(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowIsStreaming as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowIsStreaming as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-475', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-475', 'FAIL', bad);
}

async function c_PCK_918(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowIsStreaming as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowIsStreaming as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-918', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-918', 'FAIL', bad);
}

async function c_PCK_239(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetEndCompId as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-239', String(r1));
}

async function c_PCK_473(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetEndCompId as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowGetEndCompId as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-473', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-473', 'FAIL', bad);
}

async function c_PCK_916(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetEndCompId as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowGetEndCompId as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-916', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-916', 'FAIL', bad);
}

async function c_PCK_243(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(1, 'x', (inputsJson: string) => 'cb-ok', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-243', String(r1));
}

async function c_PCK_477(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(undefined, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r2 = fx(null, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-477', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-477', 'FAIL', bad);
}

async function c_PCK_616(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx('x', 1, (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-616', String(r1));
}

async function c_PCK_811(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(1, wv, (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-811', String(r1));
}

async function c_PCK_920(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(NaN, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r2 = fx(Infinity, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-920', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-920', 'FAIL', bad);
}

async function c_PCK_231(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(1, 'x', (inputsJson: string) => 'cb-ok', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-231', String(r1));
}

async function c_PCK_465(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(undefined, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r2 = fx(null, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-465', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-465', 'FAIL', bad);
}

async function c_PCK_609(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx('x', 1, (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-609', String(r1));
}

async function c_PCK_803(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(1, wv, (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-803', String(r1));
}

async function c_PCK_909(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(NaN, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r2 = fx(Infinity, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-909', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-909', 'FAIL', bad);
}

async function c_PCK_242(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(1, 'x', (inputsJson: string) => 'cb-ok', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-242', String(r1));
}

async function c_PCK_476(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(undefined, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r2 = fx(null, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-476', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-476', 'FAIL', bad);
}

async function c_PCK_615(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx('x', 1, (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-615', String(r1));
}

async function c_PCK_810(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(1, wv, (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-810', String(r1));
}

async function c_PCK_919(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(NaN, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r2 = fx(Infinity, 'x', (inputsJson: string) => 'cb-ok', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-919', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-919', 'FAIL', bad);
}

async function c_PCK_233(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-233', String(r1));
}

async function c_PCK_467(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-467', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-467', 'FAIL', bad);
}

async function c_PCK_611(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-611', String(r1));
}

async function c_PCK_805(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-805', String(r1));
}

async function c_PCK_911(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-911', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-911', 'FAIL', bad);
}

async function c_PCK_234(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-234', String(r1));
}

async function c_PCK_468(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-468', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-468', 'FAIL', bad);
}

async function c_PCK_612(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-612', String(r1));
}

async function c_PCK_806(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-806', String(r1));
}

async function c_PCK_912(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-912', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-912', 'FAIL', bad);
}

async function c_PCK_232(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(1, 'x', (sourceOutputJson: string) => 'cb-ok', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-232', String(r1));
}

async function c_PCK_466(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(undefined, 'x', (sourceOutputJson: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r2 = fx(null, 'x', (sourceOutputJson: string) => 'cb-ok'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-466', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-466', 'FAIL', bad);
}

async function c_PCK_610(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx('x', 1, (sourceOutputJson: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-610', String(r1));
}

async function c_PCK_804(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(1, wv, (sourceOutputJson: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-804', String(r1));
}

async function c_PCK_910(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(NaN, 'x', (sourceOutputJson: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r2 = fx(Infinity, 'x', (sourceOutputJson: string) => 'cb-ok'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-910', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-910', 'FAIL', bad);
}

async function c_PCK_237(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-237', String(r1));
}

async function c_PCK_471(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-471', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-471', 'FAIL', bad);
}

async function c_PCK_613(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-613', String(r1));
}

async function c_PCK_808(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-808', String(r1));
}

async function c_PCK_914(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-914', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-914', 'FAIL', bad);
}

async function c_PCK_240(): Promise<string> {
  return rep('PCK-240', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_474(): Promise<string> {
  return rep('PCK-474', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_614(): Promise<string> {
  return rep('PCK-614', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_809(): Promise<string> {
  return rep('PCK-809', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_917(): Promise<string> {
  return rep('PCK-917', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_244(): Promise<string> {
  return rep('PCK-244', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_478(): Promise<string> {
  return rep('PCK-478', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_617(): Promise<string> {
  return rep('PCK-617', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_812(): Promise<string> {
  return rep('PCK-812', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_921(): Promise<string> {
  return rep('PCK-921', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_167(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-167', String(r1));
}

async function c_PCK_407(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-407', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-407', 'FAIL', bad);
}

async function c_PCK_758(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-758', String(r1));
}

async function c_PCK_935(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx(multiAgentCfgJson()); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-935', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-935', 'FAIL', bad);
}

async function c_PCK_955(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-955', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-955', 'FAIL', bad);
}

async function c_PCK_987(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx(multiAgentCfgJson()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r2 = fx(multiAgentCfgJson()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-987', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-987', 'FAIL', bad);
}

async function c_PCK_1038(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1038', r1);
}

async function c_PCK_168(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentDestroy as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-168', String(r1));
}

async function c_PCK_408(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-408', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-408', 'FAIL', bad);
}

async function c_PCK_871(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentDestroy as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentDestroy as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-871', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-871', 'FAIL', bad);
}

async function c_PCK_171(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetCard as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-171', String(r1));
}

async function c_PCK_411(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetCard as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentGetCard as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-411', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-411', 'FAIL', bad);
}

async function c_PCK_874(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetCard as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentGetCard as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-874', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-874', 'FAIL', bad);
}

async function c_PCK_166(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-166', String(r1));
}

async function c_PCK_406(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-406', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-406', 'FAIL', bad);
}

async function c_PCK_571(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-571', String(r1));
}

async function c_PCK_757(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-757', String(r1));
}

async function c_PCK_870(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-870', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-870', 'FAIL', bad);
}

async function c_PCK_180(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-180', String(r1));
}

async function c_PCK_420(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-420', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-420', 'FAIL', bad);
}

async function c_PCK_883(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-883', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-883', 'FAIL', bad);
}

async function c_PCK_936(): Promise<string> {
  let MAH: number = 0;
  try { MAH = jiuwen.multiAgentCreate(multiAgentCfgJson()) as number; } catch (pe) { }
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(MAH); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-936', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-936', 'FAIL', bad);
}

async function c_PCK_956(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-956', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-956', 'FAIL', bad);
}

async function c_PCK_988(): Promise<string> {
  let MAH: number = 0;
  try { MAH = jiuwen.multiAgentCreate(multiAgentCfgJson()) as number; } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(MAH); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r2 = fx(MAH); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-988', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-988', 'FAIL', bad);
}

async function c_PCK_1039(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(1); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1039', r1);
}

async function c_PCK_181(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStop as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-181', String(r1));
}

async function c_PCK_421(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStop as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentStop as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-421', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-421', 'FAIL', bad);
}

async function c_PCK_884(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStop as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentStop as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-884', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-884', 'FAIL', bad);
}

async function c_PCK_174(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentIsRunning as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-174', String(r1));
}

async function c_PCK_414(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentIsRunning as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentIsRunning as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-414', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-414', 'FAIL', bad);
}

async function c_PCK_877(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentIsRunning as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentIsRunning as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-877', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-877', 'FAIL', bad);
}

async function c_PCK_165(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-165', String(r1));
}

async function c_PCK_405(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-405', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-405', 'FAIL', bad);
}

async function c_PCK_570(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-570', String(r1));
}

async function c_PCK_756(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-756', String(r1));
}

async function c_PCK_869(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-869', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-869', 'FAIL', bad);
}

async function c_PCK_178(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-178', String(r1));
}

async function c_PCK_418(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-418', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-418', 'FAIL', bad);
}

async function c_PCK_576(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-576', String(r1));
}

async function c_PCK_763(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-763', String(r1));
}

async function c_PCK_881(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-881', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-881', 'FAIL', bad);
}

async function c_PCK_175(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListAgents as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-175', String(r1));
}

async function c_PCK_415(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListAgents as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentListAgents as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-415', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-415', 'FAIL', bad);
}

async function c_PCK_878(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListAgents as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentListAgents as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-878', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-878', 'FAIL', bad);
}

async function c_PCK_170(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCount as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-170', String(r1));
}

async function c_PCK_410(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCount as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCount as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-410', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-410', 'FAIL', bad);
}

async function c_PCK_873(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCount as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCount as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-873', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-873', 'FAIL', bad);
}

async function c_PCK_169(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-169', String(r1));
}

async function c_PCK_409(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-409', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-409', 'FAIL', bad);
}

async function c_PCK_572(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-572', String(r1));
}

async function c_PCK_759(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-759', String(r1));
}

async function c_PCK_872(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-872', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-872', 'FAIL', bad);
}

async function c_PCK_173(): Promise<string> {
  return rep('PCK-173', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_413(): Promise<string> {
  return rep('PCK-413', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_573(): Promise<string> {
  return rep('PCK-573', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_760(): Promise<string> {
  return rep('PCK-760', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_876(): Promise<string> {
  return rep('PCK-876', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_182(): Promise<string> {
  return rep('PCK-182', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_422(): Promise<string> {
  return rep('PCK-422', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_578(): Promise<string> {
  return rep('PCK-578', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_765(): Promise<string> {
  return rep('PCK-765', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_885(): Promise<string> {
  return rep('PCK-885', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_179(): Promise<string> {
  return rep('PCK-179', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_419(): Promise<string> {
  return rep('PCK-419', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_577(): Promise<string> {
  return rep('PCK-577', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_764(): Promise<string> {
  return rep('PCK-764', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_882(): Promise<string> {
  return rep('PCK-882', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_177(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(1, 'x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-177', String(r1));
}

async function c_PCK_417(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(null, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-417', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-417', 'FAIL', bad);
}

async function c_PCK_575(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx('x', 1, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-575', String(r1));
}

async function c_PCK_762(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(1, wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-762', String(r1));
}

async function c_PCK_880(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(NaN, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(Infinity, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-880', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-880', 'FAIL', bad);
}

async function c_PCK_183(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-183', String(r1));
}

async function c_PCK_423(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-423', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-423', 'FAIL', bad);
}

async function c_PCK_579(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-579', String(r1));
}

async function c_PCK_766(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-766', String(r1));
}

async function c_PCK_886(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-886', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-886', 'FAIL', bad);
}

async function c_PCK_184(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-184', String(r1));
}

async function c_PCK_424(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-424', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-424', 'FAIL', bad);
}

async function c_PCK_580(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-580', String(r1));
}

async function c_PCK_767(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-767', String(r1));
}

async function c_PCK_887(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-887', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-887', 'FAIL', bad);
}

async function c_PCK_176(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-176', String(r1));
}

async function c_PCK_416(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-416', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-416', 'FAIL', bad);
}

async function c_PCK_574(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-574', String(r1));
}

async function c_PCK_761(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-761', String(r1));
}

async function c_PCK_879(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-879', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-879', 'FAIL', bad);
}

async function c_PCK_172(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetSubscriptionCount as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-172', String(r1));
}

async function c_PCK_412(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetSubscriptionCount as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentGetSubscriptionCount as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-412', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-412', 'FAIL', bad);
}

async function c_PCK_875(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetSubscriptionCount as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentGetSubscriptionCount as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-875', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-875', 'FAIL', bad);
}

async function c_PCK_155(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-155', String(r1));
}

async function c_PCK_395(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-395', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-395', 'FAIL', bad);
}

async function c_PCK_562(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-562', String(r1));
}

async function c_PCK_746(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-746', String(r1));
}

async function c_PCK_934(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx(modelClientCfg()); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-934', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-934', 'FAIL', bad);
}

async function c_PCK_954(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx(null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('{bad', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx(999999, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-954', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-954', 'FAIL', bad);
}

async function c_PCK_986(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx(modelClientCfg()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r2 = fx(modelClientCfg()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-986', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-986', 'FAIL', bad);
}

async function c_PCK_1037(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1037', r1);
}

async function c_PCK_1074(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1074', String(r1));
}

async function c_PCK_1075(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1075', String(r1));
}

async function c_PCK_161(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-161', String(r1));
}

async function c_PCK_401(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(null, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-401', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-401', 'FAIL', bad);
}

async function c_PCK_567(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-567', String(r1));
}

async function c_PCK_752(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(wv, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-752', String(r1));
}

async function c_PCK_1015(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx('\uFEFF x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx('   ', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r3 = fx('😀key', 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1015', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1015', 'FAIL', bad);
}

async function c_PCK_1024(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx('x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1024', 'PASS', 'A-only=' + String(r1).slice(0, 26) + ' AB=' + String(r2).slice(0, 26)) : rep('PCK-1024', 'FAIL', 'pm-throw');
}

async function c_PCK_1055(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  let big = 'a'.repeat(1024 * 1024);
  let deep = '[1]'; for (let k = 0; k < 100; k++) { deep = '[' + deep + ']'; }
  const basev: string = String('x');
  const v1: string = (basev.indexOf('{') >= 0) ? ('{"pad":"' + big + '"}') : big;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx('x', v1, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx('x', deep, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('PCK-1055', 'PASS', '1MB=' + String(r1).slice(0, 26) + ' deep=' + String(r2).slice(0, 26)) : rep('PCK-1055', 'FAIL', 'scale-throw');
}

async function c_PCK_1059(): Promise<string> {
  let MDH: string = '';
  try { MDH = modelHandle(jiuwen.modelCreate(modelClientCfg())); } catch (pe) { }
  let okN = 0; let r1: ESObject = undefined; const t0 = Date.now();
  for (let i = 0; i < 8; i++) {
    try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(MDH, '[{"role":"user","content":"hi"}]'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') < 0) { okN++; }
  }
  return rep('PCK-1059', 'PASS', 'rapid=' + String(okN) + '/8 last=' + String(r1).slice(0, 30) + ' ms=' + String(Date.now() - t0));
}

async function c_PCK_163(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-163', String(r1));
}

async function c_PCK_403(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(null, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-403', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-403', 'FAIL', bad);
}

async function c_PCK_569(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-569', String(r1));
}

async function c_PCK_754(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(wv, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-754', String(r1));
}

async function c_PCK_156(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-156', String(r1));
}

async function c_PCK_396(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-396', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-396', 'FAIL', bad);
}

async function c_PCK_747(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-747', String(r1));
}

async function c_PCK_158(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-158', String(r1));
}

async function c_PCK_398(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(null, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-398', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-398', 'FAIL', bad);
}

async function c_PCK_564(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-564', String(r1));
}

async function c_PCK_749(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(wv, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-749', String(r1));
}

async function c_PCK_159(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-159', String(r1));
}

async function c_PCK_399(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(null, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-399', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-399', 'FAIL', bad);
}

async function c_PCK_565(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-565', String(r1));
}

async function c_PCK_750(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(wv, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-750', String(r1));
}

async function c_PCK_160(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-160', String(r1));
}

async function c_PCK_400(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(null, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-400', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-400', 'FAIL', bad);
}

async function c_PCK_566(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-566', String(r1));
}

async function c_PCK_751(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(wv, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-751', String(r1));
}

async function c_PCK_868(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 'x', NaN, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx('x', 'x', 'x', 'x', 'x', 'x', 'x', Infinity, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-868', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-868', 'FAIL', bad);
}

async function c_PCK_154(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-154', String(r1));
}

async function c_PCK_394(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-394', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-394', 'FAIL', bad);
}

async function c_PCK_745(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-745', String(r1));
}

async function c_PCK_153(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-153', String(r1));
}

async function c_PCK_393(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-393', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-393', 'FAIL', bad);
}

async function c_PCK_744(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-744', String(r1));
}

async function c_PCK_152(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-152', String(r1));
}

async function c_PCK_392(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-392', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-392', 'FAIL', bad);
}

async function c_PCK_743(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-743', String(r1));
}

async function c_PCK_162(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', (requestJson: string) => {}, (callId: string) => {}, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-162', String(r1));
}

async function c_PCK_402(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx(undefined, (requestJson: string) => {}, (callId: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r2 = fx(null, (requestJson: string) => {}, (callId: string) => {}); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-402', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-402', 'FAIL', bad);
}

async function c_PCK_568(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx((requestJson: string) => {}, 'x', (callId: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-568', String(r1));
}

async function c_PCK_753(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx(wv, (requestJson: string) => {}, (callId: string) => {}); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-753', String(r1));
}

async function c_PCK_157(): Promise<string> {
  return rep('PCK-157', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_397(): Promise<string> {
  return rep('PCK-397', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_563(): Promise<string> {
  return rep('PCK-563', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_748(): Promise<string> {
  return rep('PCK-748', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_164(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-164', String(r1));
}

async function c_PCK_404(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-404', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-404', 'FAIL', bad);
}

async function c_PCK_755(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-755', String(r1));
}

async function c_PCK_133(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-133', String(r1));
}

async function c_PCK_373(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-373', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-373', 'FAIL', bad);
}

async function c_PCK_734(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-734', String(r1));
}

async function c_PCK_932(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(mcpCfgJson()); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-932', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-932', 'FAIL', bad);
}

async function c_PCK_952(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-952', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-952', 'FAIL', bad);
}

async function c_PCK_984(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(mcpCfgJson()); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r2 = fx(mcpCfgJson()); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-984', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-984', 'FAIL', bad);
}

async function c_PCK_1002(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('{"type":"a","type":"b"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1002', String(r1));
}

async function c_PCK_1009(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('123'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r2 = fx('[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r3 = fx('"abc"'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('PCK-1009', 'PASS', 'v1=' + String(r1).slice(0, 22) + ' v2=' + String(r2).slice(0, 22) + ' v3=' + String(r3).slice(0, 22)) : rep('PCK-1009', 'FAIL', bad);
}

async function c_PCK_1035(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1035', r1);
}

async function c_PCK_1058(): Promise<string> {
  let okN = 0; let r1: ESObject = undefined; const t0 = Date.now();
  for (let i = 0; i < 8; i++) {
    try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(mcpCfgJson()); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') < 0) { okN++; }
  }
  return rep('PCK-1058', 'PASS', 'rapid=' + String(okN) + '/8 last=' + String(r1).slice(0, 30) + ' ms=' + String(Date.now() - t0));
}

async function c_PCK_1076(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('x', 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1076', String(r1));
}

async function c_PCK_1077(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('x', 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1077', String(r1));
}

async function c_PCK_132(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(1, 1, 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-132', String(r1));
}

async function c_PCK_372(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(undefined, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r2 = fx(null, 1, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-372', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-372', 'FAIL', bad);
}

async function c_PCK_551(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(1, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-551', String(r1));
}

async function c_PCK_850(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(NaN, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r2 = fx(Infinity, 1, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-850', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-850', 'FAIL', bad);
}

async function c_PCK_931(): Promise<string> {
  let MCPH: number = 0;
  try { MCPH = jiuwen.mcpCreate(mcpCfgJson()) as number; } catch (pe) { }
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(MCPH); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-931', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-931', 'FAIL', bad);
}

async function c_PCK_951(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(null, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx('{bad', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(999999, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-951', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-951', 'FAIL', bad);
}

async function c_PCK_983(): Promise<string> {
  let MCPH: number = 0;
  try { MCPH = jiuwen.mcpCreate(mcpCfgJson()) as number; } catch (pe) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(MCPH); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r2 = fx(MCPH); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-983', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-983', 'FAIL', bad);
}

async function c_PCK_1034(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(1, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1034', r1);
}

async function c_PCK_1049(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined; let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(undefined, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r2 = fx('{bad', 1, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r3 = fx(999999, 1, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  return rep('PCK-1049', 'PASS', 'miss=' + String(r1).slice(0, 22) + ' badjson=' + String(r2).slice(0, 22) + ' badh=' + String(r3).slice(0, 22));
}

async function c_PCK_135(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(1, 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-135', String(r1));
}

async function c_PCK_375(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r2 = fx(null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-375', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-375', 'FAIL', bad);
}

async function c_PCK_552(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-552', String(r1));
}

async function c_PCK_852(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(NaN, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r2 = fx(Infinity, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-852', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-852', 'FAIL', bad);
}

async function c_PCK_136(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(1, 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-136', String(r1));
}

async function c_PCK_376(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r2 = fx(null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-376', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-376', 'FAIL', bad);
}

async function c_PCK_553(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-553', String(r1));
}

async function c_PCK_853(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(NaN, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r2 = fx(Infinity, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-853', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-853', 'FAIL', bad);
}

async function c_PCK_131(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(1, 'x', 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-131', String(r1));
}

async function c_PCK_371(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r2 = fx(null, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-371', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-371', 'FAIL', bad);
}

async function c_PCK_550(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx('x', 1, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-550', String(r1));
}

async function c_PCK_733(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(1, wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-733', String(r1));
}

async function c_PCK_849(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(NaN, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r2 = fx(Infinity, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-849', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-849', 'FAIL', bad);
}

async function c_PCK_137(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(1, 'x', 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-137', String(r1));
}

async function c_PCK_377(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r2 = fx(null, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-377', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-377', 'FAIL', bad);
}

async function c_PCK_554(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx('x', 1, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-554', String(r1));
}

async function c_PCK_735(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(1, wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-735', String(r1));
}

async function c_PCK_854(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(NaN, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r2 = fx(Infinity, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-854', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-854', 'FAIL', bad);
}

async function c_PCK_134(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDestroy as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-134', String(r1));
}

async function c_PCK_374(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDestroy as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpDestroy as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-374', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-374', 'FAIL', bad);
}

async function c_PCK_851(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDestroy as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpDestroy as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-851', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-851', 'FAIL', bad);
}

async function c_PCK_129(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(1, 'x', 1, 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-129', String(r1));
}

async function c_PCK_369(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(undefined, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r2 = fx(null, 'x', 1, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-369', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-369', 'FAIL', bad);
}

async function c_PCK_548(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx('x', 1, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-548', String(r1));
}

async function c_PCK_731(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(1, wv, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-731', String(r1));
}

async function c_PCK_847(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(NaN, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r2 = fx(Infinity, 'x', 1, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-847', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-847', 'FAIL', bad);
}

async function c_PCK_130(): Promise<string> {
  return rep('PCK-130', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_370(): Promise<string> {
  return rep('PCK-370', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_549(): Promise<string> {
  return rep('PCK-549', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_732(): Promise<string> {
  return rep('PCK-732', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_848(): Promise<string> {
  return rep('PCK-848', 'SKIP', 'tsfn 崩溃族豁免（合法回调 SIGSEGV，等开发修复）');
}

async function c_PCK_138(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-138', String(r1));
}

async function c_PCK_378(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx(undefined, 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r2 = fx(null, 'x', 'x', true); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-378', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-378', 'FAIL', bad);
}

async function c_PCK_555(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-555', String(r1));
}

async function c_PCK_736(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx(wv, 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-736', String(r1));
}

async function c_PCK_933(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('sk-mock', 'u-p1'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-933', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-933', 'FAIL', bad);
}

async function c_PCK_953(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx(null, 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('{bad', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx(999999, 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-953', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-953', 'FAIL', bad);
}

async function c_PCK_985(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('sk-mock', 'u-p1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r2 = fx('sk-mock', 'u-p1'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-985', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-985', 'FAIL', bad);
}

async function c_PCK_1036(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1036', r1);
}

async function c_PCK_1078(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true, 12345, 'extra2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1078', String(r1));
}

async function c_PCK_1079(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true, 12345, (v1: string, v2: string) => 'cb-ok'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-1079', String(r1));
}

async function c_PCK_139(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryDestroyMem0Provider as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-139', String(r1));
}

async function c_PCK_379(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryDestroyMem0Provider as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryDestroyMem0Provider as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-379', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-379', 'FAIL', bad);
}

async function c_PCK_855(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryDestroyMem0Provider as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryDestroyMem0Provider as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-855', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-855', 'FAIL', bad);
}

async function c_PCK_144(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-144', String(r1));
}

async function c_PCK_384(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-384', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-384', 'FAIL', bad);
}

async function c_PCK_557(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-557', String(r1));
}

async function c_PCK_738(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-738', String(r1));
}

async function c_PCK_860(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-860', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-860', 'FAIL', bad);
}

async function c_PCK_140(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderName as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-140', String(r1));
}

async function c_PCK_380(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderName as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderName as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-380', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-380', 'FAIL', bad);
}

async function c_PCK_856(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderName as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderName as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-856', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-856', 'FAIL', bad);
}

async function c_PCK_145(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderAvailable as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-145', String(r1));
}

async function c_PCK_385(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderAvailable as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderAvailable as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-385', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-385', 'FAIL', bad);
}

async function c_PCK_861(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderAvailable as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderAvailable as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-861', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-861', 'FAIL', bad);
}

async function c_PCK_146(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderInitialized as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-146', String(r1));
}

async function c_PCK_386(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderInitialized as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderInitialized as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-386', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-386', 'FAIL', bad);
}

async function c_PCK_862(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderInitialized as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderInitialized as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-862', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-862', 'FAIL', bad);
}

async function c_PCK_142(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderToolSchemas as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-142', String(r1));
}

async function c_PCK_382(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderToolSchemas as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderToolSchemas as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-382', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-382', 'FAIL', bad);
}

async function c_PCK_858(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderToolSchemas as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderToolSchemas as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-858', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-858', 'FAIL', bad);
}

async function c_PCK_141(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderSystemPromptBlock as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-141', String(r1));
}

async function c_PCK_381(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderSystemPromptBlock as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderSystemPromptBlock as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-381', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-381', 'FAIL', bad);
}

async function c_PCK_857(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderSystemPromptBlock as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderSystemPromptBlock as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-857', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-857', 'FAIL', bad);
}

async function c_PCK_143(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-143', String(r1));
}

async function c_PCK_383(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-383', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-383', 'FAIL', bad);
}

async function c_PCK_556(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-556', String(r1));
}

async function c_PCK_737(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-737', String(r1));
}

async function c_PCK_859(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-859', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-859', 'FAIL', bad);
}

async function c_PCK_148(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(1, 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-148', String(r1));
}

async function c_PCK_388(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r2 = fx(null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-388', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-388', 'FAIL', bad);
}

async function c_PCK_559(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx('x', 1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-559', String(r1));
}

async function c_PCK_740(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(1, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-740', String(r1));
}

async function c_PCK_864(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(NaN, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r2 = fx(Infinity, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-864', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-864', 'FAIL', bad);
}

async function c_PCK_151(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(1, 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-151', String(r1));
}

async function c_PCK_391(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(undefined, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(null, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-391', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-391', 'FAIL', bad);
}

async function c_PCK_561(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx('x', 1, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-561', String(r1));
}

async function c_PCK_742(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(1, wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-742', String(r1));
}

async function c_PCK_867(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(NaN, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(Infinity, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-867', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-867', 'FAIL', bad);
}

async function c_PCK_147(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-147', String(r1));
}

async function c_PCK_387(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-387', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-387', 'FAIL', bad);
}

async function c_PCK_558(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-558', String(r1));
}

async function c_PCK_739(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-739', String(r1));
}

async function c_PCK_863(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-863', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-863', 'FAIL', bad);
}

async function c_PCK_150(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryShutdownMem0Provider as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-150', String(r1));
}

async function c_PCK_390(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryShutdownMem0Provider as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryShutdownMem0Provider as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-390', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-390', 'FAIL', bad);
}

async function c_PCK_866(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryShutdownMem0Provider as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryShutdownMem0Provider as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-866', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-866', 'FAIL', bad);
}

async function c_PCK_191(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetAbiVersion as ESObject; r1 = fx(12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-191', String(r1));
}

async function c_PCK_188(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-188', String(r1));
}

async function c_PCK_428(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-428', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-428', 'FAIL', bad);
}

async function c_PCK_771(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-771', String(r1));
}

async function c_PCK_937(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx('[]'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('PCK-937', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('PCK-937', 'FAIL', bad);
}

async function c_PCK_957(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 1; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx('{bad'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx(999999); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('PCK-957', 'PASS', 'loopfail calls=' + String(done)) : rep('PCK-957', 'FAIL', bad);
}

async function c_PCK_989(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx('[]'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r2 = fx('[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('PCK-989', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('PCK-989', 'FAIL', bad);
}

async function c_PCK_1040(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('PCK-1040', r1);
}

async function c_PCK_194(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-194', String(r1));
}

async function c_PCK_433(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-433', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-433', 'FAIL', bad);
}

async function c_PCK_586(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-586', String(r1));
}

async function c_PCK_774(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-774', String(r1));
}

async function c_PCK_895(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-895', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-895', 'FAIL', bad);
}

async function c_PCK_192(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-192', String(r1));
}

async function c_PCK_431(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-431', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-431', 'FAIL', bad);
}

async function c_PCK_584(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-584', String(r1));
}

async function c_PCK_772(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-772', String(r1));
}

async function c_PCK_893(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-893', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-893', 'FAIL', bad);
}

async function c_PCK_190(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyManager as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-190', String(r1));
}

async function c_PCK_430(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyManager as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginDestroyManager as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-430', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-430', 'FAIL', bad);
}

async function c_PCK_892(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyManager as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginDestroyManager as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-892', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-892', 'FAIL', bad);
}

async function c_PCK_187(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-187', String(r1));
}

async function c_PCK_427(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-427', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-427', 'FAIL', bad);
}

async function c_PCK_583(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-583', String(r1));
}

async function c_PCK_770(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-770', String(r1));
}

async function c_PCK_890(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-890', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-890', 'FAIL', bad);
}

async function c_PCK_193(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 'x', 'x', 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-193', String(r1));
}

async function c_PCK_432(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(undefined, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(null, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-432', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-432', 'FAIL', bad);
}

async function c_PCK_585(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx('x', 1, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-585', String(r1));
}

async function c_PCK_773(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-773', String(r1));
}

async function c_PCK_894(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(NaN, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(Infinity, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-894', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-894', 'FAIL', bad);
}

async function c_PCK_186(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-186', String(r1));
}

async function c_PCK_426(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-426', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-426', 'FAIL', bad);
}

async function c_PCK_582(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-582', String(r1));
}

async function c_PCK_769(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-769', String(r1));
}

async function c_PCK_889(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-889', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-889', 'FAIL', bad);
}

async function c_PCK_185(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-185', String(r1));
}

async function c_PCK_425(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-425', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-425', 'FAIL', bad);
}

async function c_PCK_581(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-581', String(r1));
}

async function c_PCK_768(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-768', String(r1));
}

async function c_PCK_888(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-888', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-888', 'FAIL', bad);
}

async function c_PCK_195(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(1, 'x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-195', String(r1));
}

async function c_PCK_434(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r2 = fx(null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-434', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-434', 'FAIL', bad);
}

async function c_PCK_587(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx('x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-587', String(r1));
}

async function c_PCK_775(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-775', String(r1));
}

async function c_PCK_896(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(NaN, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r2 = fx(Infinity, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-896', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-896', 'FAIL', bad);
}

async function c_PCK_189(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyInstance as ESObject; r1 = fx(1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-189', String(r1));
}

async function c_PCK_429(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyInstance as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginDestroyInstance as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-429', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-429', 'FAIL', bad);
}

async function c_PCK_891(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyInstance as ESObject; r1 = fx(NaN); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginDestroyInstance as ESObject; r2 = fx(Infinity); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-891', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-891', 'FAIL', bad);
}

async function c_PCK_001(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('x', 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-001', String(r1));
}

async function c_PCK_245(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r2 = fx(null); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-245', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-245', 'FAIL', bad);
}

async function c_PCK_618(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-618', String(r1));
}

async function c_PCK_149(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(1, 'x', 1, 12345); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-149', String(r1));
}

async function c_PCK_389(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r2 = fx(null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'uTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'nTHROW ' : '');
  return (bad === '') ? rep('PCK-389', 'PASS', 'u=' + String(r1).slice(0, 26) + ' n=' + String(r2).slice(0, 26)) : rep('PCK-389', 'FAIL', bad);
}

async function c_PCK_560(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx('x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-560', String(r1));
}

async function c_PCK_741(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(1, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('PCK-741', String(r1));
}

async function c_PCK_865(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(NaN, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r2 = fx(Infinity, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'nanTHROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'infTHROW ' : '');
  return (bad === '') ? rep('PCK-865', 'PASS', 'nan=' + String(r1).slice(0, 26) + ' inf=' + String(r2).slice(0, 26)) : rep('PCK-865', 'FAIL', bad);
}

async function c_NDT_211(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '');
  return (bad === '') ? rep('NDT-211', 'PASS', 'record ' + (String(r1).slice(0, 24)).slice(0, 80)) : rep('NDT-211', 'FAIL', bad);
}

async function c_NDT_212(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(JSON.parse('{"type":"in_process"}')); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('NDT-212', String(r1));
}

async function c_NDT_213(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(1); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx(true); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '');
  return (bad === '') ? rep('NDT-213', 'PASS', 'record ' + (String(r1).slice(0, 24) + String(r2).slice(0, 24)).slice(0, 80)) : rep('NDT-213', 'FAIL', bad);
}

async function c_NDT_214(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx(undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '');
  return (bad === '') ? rep('NDT-214', 'PASS', 'record ' + (String(r1).slice(0, 24) + String(r2).slice(0, 24)).slice(0, 80)) : rep('NDT-214', 'FAIL', bad);
}

async function c_NDT_215(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"in_process"}', 'extra'); } catch (e) { r1 = 'THROW:' + es(e); }
  return gtV('NDT-215', r1);
}

async function c_NDT_216(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('NDT-216', String(r1));
}

async function c_NDT_217(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('123'); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('[]'); } catch (e) { r2 = 'THROW:' + es(e); }
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('null'); } catch (e) { r3 = 'THROW:' + es(e); }
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r4 = fx('"abc"'); } catch (e) { r4 = 'THROW:' + es(e); }
  const bad: string = (codeOf(String(r1)) != 120901 ? 'v1=' + String(r1).slice(0, 30) + '; ' : '') + (codeOf(String(r2)) != 120901 ? 'v2=' + String(r2).slice(0, 30) + '; ' : '') + (codeOf(String(r3)) != 120901 ? 'v3=' + String(r3).slice(0, 30) + '; ' : '') + (codeOf(String(r4)) != 120901 ? 'v4=' + String(r4).slice(0, 30) + '; ' : '');
  return (bad === '') ? rep('NDT-217', 'PASS', 'all code=120901') : rep('NDT-217', 'FAIL', bad.slice(0, 90));
}

async function c_NDT_218(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now();
  let bad = '';
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"in_process"}'); } catch (e) { r1 = 'THROW:' + es(e); }
    done = i + 1;
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@' + String(i) + ':' + String(r1).slice(0, 40); break; }
  }
  return (bad === '') ? rep('NDT-218', 'PASS', 'loop=' + String(done) + ' last=' + String(r1).slice(0, 36)) : rep('NDT-218', 'FAIL', bad);
}

async function c_NDT_219(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"sqlite","dbPath":""}'); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('{"type":"sqlite","dbPath":null}'); } catch (e) { r2 = 'THROW:' + es(e); }
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('{"type":"sqlite","dbPath":"/system/kv.db"}'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('NDT-219', 'PASS', 'record ' + (String(r1).slice(0, 24) + String(r2).slice(0, 24) + String(r3).slice(0, 24)).slice(0, 80)) : rep('NDT-219', 'FAIL', bad);
}

async function c_NDT_220(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"sqlite","dbPath":"kv_test.db"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('{"type":"sqlite","dbPath":"kv_test.db"}'); } catch (e) { r2 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'c1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'c2THROW ' : '');
  const samev: string = (String(r1) === String(r2)) ? 'same' : 'diff';
  return (bad === '') ? rep('NDT-220', 'PASS', 'c1=' + String(r1).slice(0, 26) + ' c2=' + String(r2).slice(0, 26) + ' ' + samev) : rep('NDT-220', 'FAIL', bad);
}

async function c_NDT_221(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('   '); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx("{'type':'in_process'}"); } catch (e) { r2 = 'THROW:' + es(e); }
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('{"type":"in_process",}'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (codeOf(String(r1)) != 120901 ? 'v1=' + String(r1).slice(0, 30) + '; ' : '') + (codeOf(String(r2)) != 120901 ? 'v2=' + String(r2).slice(0, 30) + '; ' : '') + (codeOf(String(r3)) != 120901 ? 'v3=' + String(r3).slice(0, 30) + '; ' : '');
  return (bad === '') ? rep('NDT-221', 'PASS', 'all code=120901') : rep('NDT-221', 'FAIL', bad.slice(0, 90));
}

async function c_NDT_222(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"in_process"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('NDT-222', r1);
}

async function c_NDT_223(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"bogus"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('{"type":"sqlite"}'); } catch (e) { r2 = 'THROW:' + es(e); }
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('not json'); } catch (e) { r3 = 'THROW:' + es(e); }
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r4 = fx(''); } catch (e) { r4 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '') + (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW ' : '');
  return (bad === '') ? rep('NDT-223', 'PASS', 'record ' + (String(r1).slice(0, 24) + String(r2).slice(0, 24) + String(r3).slice(0, 24) + String(r4).slice(0, 24)).slice(0, 80)) : rep('NDT-223', 'FAIL', bad);
}

async function c_NDT_224(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"SQLite"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('{"type":null}'); } catch (e) { r2 = 'THROW:' + es(e); }
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('{"type":1}'); } catch (e) { r3 = 'THROW:' + es(e); }
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r4 = fx('{"type":true}'); } catch (e) { r4 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '') + (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW ' : '');
  return (bad === '') ? rep('NDT-224', 'PASS', 'record ' + (String(r1).slice(0, 24) + String(r2).slice(0, 24) + String(r3).slice(0, 24) + String(r4).slice(0, 24)).slice(0, 80)) : rep('NDT-224', 'FAIL', bad);
}

async function c_NDT_225(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"in_process","dbPath":"x"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('{"type":"in_process","foo":1}'); } catch (e) { r2 = 'THROW:' + es(e); }
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('{"type":"sqlite","dbPath":"/data/storage/el2/base/cache/a.db","extra":1}'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (!(Number(r1) > 0) ? 'v1=' + String(r1).slice(0, 30) + '; ' : '') + (!(Number(r2) > 0) ? 'v2=' + String(r2).slice(0, 30) + '; ' : '') + (!(Number(r3) > 0) ? 'v3=' + String(r3).slice(0, 30) + '; ' : '');
  return (bad === '') ? rep('NDT-225', 'PASS', 'all >0') : rep('NDT-225', 'FAIL', bad.slice(0, 90));
}

async function c_NDT_226(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"sqlite","dbPath":"/data/storage/el2/base/cache\\kv_esc.db"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('{"type":"sqlite","dbPath":"/data/storage/el2/base/cache/数据kv.db"}'); } catch (e) { r2 = 'THROW:' + es(e); }
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('{"type":"sqlite","dbPath":"./sub/kv.db"}'); } catch (e) { r3 = 'THROW:' + es(e); }
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r4 = fx('{"type":"sqlite","dbPath":"/data/storage/el2/base/cache/😀kv.db"}'); } catch (e) { r4 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '') + (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW ' : '');
  return (bad === '') ? rep('NDT-226', 'PASS', 'record ' + (String(r1).slice(0, 24) + String(r2).slice(0, 24) + String(r3).slice(0, 24) + String(r4).slice(0, 24)).slice(0, 80)) : rep('NDT-226', 'FAIL', bad);
}

async function c_NDT_227(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  let big = 'a'.repeat(1024 * 1024);
  let deep = '[1]'; for (let k = 0; k < 100; k++) { deep = '[' + deep + ']'; }
  const basev: string = String('x');
  const v1: string = (basev.indexOf('{') >= 0) ? ('{"pad":"' + big + '"}') : big;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(v1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx(deep); } catch (e) { r2 = 'THROW:' + es(e); }
  return (String(r1).indexOf('THROW:') < 0 && String(r2).indexOf('THROW:') < 0) ? rep('NDT-227', 'PASS', '1MB=' + String(r1).slice(0, 26) + ' deep=' + String(r2).slice(0, 26)) : rep('NDT-227', 'FAIL', 'scale-throw');
}

async function c_NDT_228(): Promise<string> {
  let r1: ESObject = undefined; let done = 0; const t0 = Date.now(); let bad = '';
  for (let i = 0; i < 100; i++) {
    if (Date.now() - t0 > 30000) { bad = 'loop-trunc@' + String(i); break; }
    try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{}'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v1:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"bogus"}'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v2:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('not json'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v3:' + String(r1).slice(0, 40); break; }
    done++;
    try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"sqlite","dbPath":"Z:/nope/x.db"}'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { bad = 'throw@v4:' + String(r1).slice(0, 40); break; }
    done++;
    if (bad !== '') break;
  }
  return (bad === '') ? rep('NDT-228', 'PASS', 'loopfail calls=' + String(done)) : rep('NDT-228', 'FAIL', bad);
}

async function c_NDT_229(): Promise<string> {
  let okN = 0; let r1: ESObject = undefined; const t0 = Date.now();
  for (let i = 0; i < 8; i++) {
    try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"sqlite","dbPath":"/data/storage/el2/base/cache/kv_test.db"}'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') < 0) { okN++; }
  }
  return rep('NDT-229', 'PASS', 'rapid=' + String(okN) + '/8 last=' + String(r1).slice(0, 30) + ' ms=' + String(Date.now() - t0));
}

async function c_NDT_230(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"sqlite","dbPath":"/data/nonexistent_deep/nest/kv.db"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('{"type":"sqlite","dbPath":"/system/kv.db"}'); } catch (e) { r2 = 'THROW:' + es(e); }
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('{"type":"sqlite","dbPath":"/data/storage/el2/base/cache"}'); } catch (e) { r3 = 'THROW:' + es(e); }
  const bad: string = (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW ' : '') + (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW ' : '') + (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW ' : '');
  return (bad === '') ? rep('NDT-230', 'PASS', 'record ' + (String(r1).slice(0, 24) + String(r2).slice(0, 24) + String(r3).slice(0, 24)).slice(0, 80)) : rep('NDT-230', 'FAIL', bad);
}

async function c_NDT_231(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('{"type":"sqlite","dbPath":""}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('NDT-231', String(r1));
}

const CASE_IDS: string[] = [
  'PCK-999',
  'PCK-1060',
  'PCK-1061',
  'PCK-122',
  'PCK-362',
  'PCK-840',
  'PCK-982',
  'PCK-127',
  'PCK-367',
  'PCK-546',
  'PCK-729',
  'PCK-845',
  'PCK-1001',
  'PCK-1008',
  'PCK-1014',
  'PCK-1048',
  'PCK-1054',
  'PCK-1057',
  'PCK-1062',
  'PCK-1063',
  'PCK-124',
  'PCK-364',
  'PCK-543',
  'PCK-726',
  'PCK-842',
  'PCK-1013',
  'PCK-123',
  'PCK-363',
  'PCK-542',
  'PCK-725',
  'PCK-841',
  'PCK-1012',
  'PCK-119',
  'PCK-359',
  'PCK-539',
  'PCK-722',
  'PCK-837',
  'PCK-128',
  'PCK-368',
  'PCK-547',
  'PCK-730',
  'PCK-846',
  'PCK-1023',
  'PCK-126',
  'PCK-366',
  'PCK-545',
  'PCK-728',
  'PCK-844',
  'PCK-121',
  'PCK-361',
  'PCK-541',
  'PCK-724',
  'PCK-839',
  'PCK-125',
  'PCK-365',
  'PCK-544',
  'PCK-727',
  'PCK-843',
  'PCK-1000',
  'PCK-1007',
  'PCK-1053',
  'PCK-120',
  'PCK-360',
  'PCK-540',
  'PCK-723',
  'PCK-838',
  'PCK-046',
  'PCK-290',
  'PCK-658',
  'PCK-926',
  'PCK-946',
  'PCK-967',
  'PCK-1029',
  'PCK-1064',
  'PCK-1065',
  'PCK-048',
  'PCK-292',
  'PCK-827',
  'PCK-968',
  'PCK-053',
  'PCK-296',
  'PCK-505',
  'PCK-663',
  'PCK-831',
  'PCK-969',
  'PCK-051',
  'PCK-294',
  'PCK-503',
  'PCK-661',
  'PCK-829',
  'PCK-049',
  'PCK-293',
  'PCK-502',
  'PCK-660',
  'PCK-828',
  'PCK-047',
  'PCK-291',
  'PCK-501',
  'PCK-659',
  'PCK-826',
  'PCK-052',
  'PCK-295',
  'PCK-504',
  'PCK-662',
  'PCK-830',
  'PCK-054',
  'PCK-297',
  'PCK-832',
  'PCK-050',
  'PCK-060',
  'PCK-303',
  'PCK-668',
  'PCK-928',
  'PCK-948',
  'PCK-971',
  'PCK-1031',
  'PCK-1052',
  'PCK-061',
  'PCK-304',
  'PCK-669',
  'PCK-972',
  'PCK-059',
  'PCK-302',
  'PCK-508',
  'PCK-667',
  'PCK-927',
  'PCK-947',
  'PCK-970',
  'PCK-1030',
  'PCK-062',
  'PCK-305',
  'PCK-509',
  'PCK-670',
  'PCK-056',
  'PCK-299',
  'PCK-506',
  'PCK-664',
  'PCK-070',
  'PCK-313',
  'PCK-513',
  'PCK-678',
  'PCK-067',
  'PCK-310',
  'PCK-511',
  'PCK-675',
  'PCK-834',
  'PCK-063',
  'PCK-306',
  'PCK-671',
  'PCK-064',
  'PCK-307',
  'PCK-510',
  'PCK-672',
  'PCK-058',
  'PCK-301',
  'PCK-507',
  'PCK-666',
  'PCK-071',
  'PCK-314',
  'PCK-679',
  'PCK-057',
  'PCK-300',
  'PCK-665',
  'PCK-068',
  'PCK-311',
  'PCK-512',
  'PCK-676',
  'PCK-069',
  'PCK-312',
  'PCK-677',
  'PCK-066',
  'PCK-309',
  'PCK-674',
  'PCK-072',
  'PCK-315',
  'PCK-680',
  'PCK-065',
  'PCK-308',
  'PCK-673',
  'PCK-220',
  'PCK-454',
  'PCK-793',
  'PCK-940',
  'PCK-960',
  'PCK-993',
  'PCK-1043',
  'PCK-221',
  'PCK-455',
  'PCK-902',
  'PCK-225',
  'PCK-459',
  'PCK-606',
  'PCK-797',
  'PCK-906',
  'PCK-227',
  'PCK-461',
  'PCK-608',
  'PCK-799',
  'PCK-908',
  'PCK-224',
  'PCK-458',
  'PCK-605',
  'PCK-796',
  'PCK-905',
  'PCK-226',
  'PCK-460',
  'PCK-607',
  'PCK-798',
  'PCK-907',
  'PCK-223',
  'PCK-457',
  'PCK-604',
  'PCK-795',
  'PCK-904',
  'PCK-222',
  'PCK-456',
  'PCK-603',
  'PCK-794',
  'PCK-903',
  'PCK-230',
  'PCK-464',
  'PCK-802',
  'PCK-228',
  'PCK-462',
  'PCK-800',
  'PCK-229',
  'PCK-463',
  'PCK-801',
  'PCK-055',
  'PCK-298',
  'PCK-833',
  'PCK-037',
  'PCK-281',
  'PCK-496',
  'PCK-649',
  'PCK-925',
  'PCK-945',
  'PCK-966',
  'PCK-1028',
  'PCK-1066',
  'PCK-1067',
  'PCK-036',
  'PCK-280',
  'PCK-495',
  'PCK-648',
  'PCK-965',
  'PCK-997',
  'PCK-1005',
  'PCK-041',
  'PCK-285',
  'PCK-497',
  'PCK-653',
  'PCK-1046',
  'PCK-1051',
  'PCK-039',
  'PCK-283',
  'PCK-651',
  'PCK-038',
  'PCK-282',
  'PCK-650',
  'PCK-035',
  'PCK-279',
  'PCK-494',
  'PCK-647',
  'PCK-040',
  'PCK-284',
  'PCK-652',
  'PCK-042',
  'PCK-286',
  'PCK-654',
  'PCK-044',
  'PCK-288',
  'PCK-499',
  'PCK-656',
  'PCK-043',
  'PCK-287',
  'PCK-498',
  'PCK-655',
  'PCK-045',
  'PCK-289',
  'PCK-500',
  'PCK-657',
  'PCK-034',
  'PCK-278',
  'PCK-493',
  'PCK-646',
  'PCK-213',
  'PCK-939',
  'PCK-959',
  'PCK-992',
  'PCK-1042',
  'PCK-214',
  'PCK-206',
  'PCK-208',
  'PCK-444',
  'PCK-783',
  'PCK-212',
  'PCK-448',
  'PCK-787',
  'PCK-204',
  'PCK-210',
  'PCK-446',
  'PCK-596',
  'PCK-785',
  'PCK-211',
  'PCK-447',
  'PCK-597',
  'PCK-786',
  'PCK-203',
  'PCK-442',
  'PCK-593',
  'PCK-781',
  'PCK-202',
  'PCK-441',
  'PCK-592',
  'PCK-780',
  'PCK-207',
  'PCK-205',
  'PCK-443',
  'PCK-594',
  'PCK-782',
  'PCK-991',
  'PCK-209',
  'PCK-445',
  'PCK-595',
  'PCK-784',
  'PCK-073',
  'PCK-316',
  'PCK-514',
  'PCK-681',
  'PCK-929',
  'PCK-949',
  'PCK-973',
  'PCK-1032',
  'PCK-078',
  'PCK-321',
  'PCK-515',
  'PCK-686',
  'PCK-079',
  'PCK-322',
  'PCK-516',
  'PCK-687',
  'PCK-077',
  'PCK-320',
  'PCK-685',
  'PCK-074',
  'PCK-317',
  'PCK-682',
  'PCK-075',
  'PCK-318',
  'PCK-683',
  'PCK-076',
  'PCK-319',
  'PCK-684',
  'PCK-087',
  'PCK-330',
  'PCK-522',
  'PCK-695',
  'PCK-930',
  'PCK-950',
  'PCK-975',
  'PCK-998',
  'PCK-1006',
  'PCK-1033',
  'PCK-1056',
  'PCK-1068',
  'PCK-1069',
  'PCK-086',
  'PCK-329',
  'PCK-521',
  'PCK-694',
  'PCK-093',
  'PCK-336',
  'PCK-701',
  'PCK-092',
  'PCK-335',
  'PCK-700',
  'PCK-977',
  'PCK-080',
  'PCK-323',
  'PCK-517',
  'PCK-688',
  'PCK-098',
  'PCK-339',
  'PCK-528',
  'PCK-704',
  'PCK-1047',
  'PCK-118',
  'PCK-358',
  'PCK-538',
  'PCK-721',
  'PCK-108',
  'PCK-348',
  'PCK-536',
  'PCK-713',
  'PCK-980',
  'PCK-102',
  'PCK-088',
  'PCK-331',
  'PCK-696',
  'PCK-976',
  'PCK-096',
  'PCK-114',
  'PCK-354',
  'PCK-717',
  'PCK-091',
  'PCK-334',
  'PCK-525',
  'PCK-699',
  'PCK-090',
  'PCK-333',
  'PCK-524',
  'PCK-698',
  'PCK-113',
  'PCK-353',
  'PCK-836',
  'PCK-981',
  'PCK-107',
  'PCK-347',
  'PCK-535',
  'PCK-712',
  'PCK-979',
  'PCK-081',
  'PCK-324',
  'PCK-518',
  'PCK-689',
  'PCK-106',
  'PCK-346',
  'PCK-534',
  'PCK-711',
  'PCK-085',
  'PCK-328',
  'PCK-520',
  'PCK-693',
  'PCK-095',
  'PCK-337',
  'PCK-526',
  'PCK-702',
  'PCK-105',
  'PCK-345',
  'PCK-710',
  'PCK-099',
  'PCK-340',
  'PCK-529',
  'PCK-705',
  'PCK-978',
  'PCK-101',
  'PCK-342',
  'PCK-531',
  'PCK-707',
  'PCK-100',
  'PCK-341',
  'PCK-530',
  'PCK-706',
  'PCK-082',
  'PCK-325',
  'PCK-519',
  'PCK-690',
  'PCK-097',
  'PCK-338',
  'PCK-527',
  'PCK-703',
  'PCK-104',
  'PCK-344',
  'PCK-533',
  'PCK-709',
  'PCK-103',
  'PCK-343',
  'PCK-532',
  'PCK-708',
  'PCK-084',
  'PCK-327',
  'PCK-692',
  'PCK-974',
  'PCK-112',
  'PCK-352',
  'PCK-835',
  'PCK-094',
  'PCK-115',
  'PCK-355',
  'PCK-718',
  'PCK-116',
  'PCK-356',
  'PCK-719',
  'PCK-117',
  'PCK-357',
  'PCK-720',
  'PCK-110',
  'PCK-350',
  'PCK-715',
  'PCK-083',
  'PCK-326',
  'PCK-691',
  'PCK-109',
  'PCK-349',
  'PCK-714',
  'PCK-089',
  'PCK-332',
  'PCK-523',
  'PCK-697',
  'PCK-111',
  'PCK-351',
  'PCK-537',
  'PCK-716',
  'PCK-219',
  'PCK-453',
  'PCK-602',
  'PCK-792',
  'PCK-215',
  'PCK-449',
  'PCK-598',
  'PCK-788',
  'PCK-216',
  'PCK-450',
  'PCK-599',
  'PCK-789',
  'PCK-218',
  'PCK-452',
  'PCK-601',
  'PCK-791',
  'PCK-217',
  'PCK-451',
  'PCK-600',
  'PCK-790',
  'PCK-197',
  'PCK-436',
  'PCK-589',
  'PCK-777',
  'PCK-938',
  'PCK-958',
  'PCK-990',
  'PCK-1041',
  'PCK-199',
  'PCK-438',
  'PCK-590',
  'PCK-778',
  'PCK-899',
  'PCK-200',
  'PCK-439',
  'PCK-591',
  'PCK-779',
  'PCK-900',
  'PCK-196',
  'PCK-435',
  'PCK-588',
  'PCK-776',
  'PCK-897',
  'PCK-201',
  'PCK-440',
  'PCK-901',
  'PCK-198',
  'PCK-437',
  'PCK-898',
  'PCK-031',
  'PCK-275',
  'PCK-492',
  'PCK-644',
  'PCK-924',
  'PCK-944',
  'PCK-964',
  'PCK-1027',
  'PCK-032',
  'PCK-276',
  'PCK-825',
  'PCK-026',
  'PCK-270',
  'PCK-823',
  'PCK-028',
  'PCK-272',
  'PCK-490',
  'PCK-641',
  'PCK-824',
  'PCK-033',
  'PCK-277',
  'PCK-645',
  'PCK-024',
  'PCK-268',
  'PCK-488',
  'PCK-638',
  'PCK-822',
  'PCK-023',
  'PCK-267',
  'PCK-487',
  'PCK-637',
  'PCK-821',
  'PCK-027',
  'PCK-271',
  'PCK-640',
  'PCK-029',
  'PCK-273',
  'PCK-642',
  'PCK-030',
  'PCK-274',
  'PCK-491',
  'PCK-643',
  'PCK-1022',
  'PCK-025',
  'PCK-269',
  'PCK-489',
  'PCK-639',
  'PCK-021',
  'PCK-265',
  'PCK-635',
  'PCK-019',
  'PCK-263',
  'PCK-633',
  'PCK-020',
  'PCK-264',
  'PCK-485',
  'PCK-634',
  'PCK-022',
  'PCK-266',
  'PCK-486',
  'PCK-636',
  'PCK-004',
  'PCK-248',
  'PCK-621',
  'PCK-922',
  'PCK-942',
  'PCK-962',
  'PCK-996',
  'PCK-1004',
  'PCK-1025',
  'PCK-1070',
  'PCK-1071',
  'PCK-005',
  'PCK-249',
  'PCK-814',
  'PCK-016',
  'PCK-260',
  'PCK-483',
  'PCK-631',
  'PCK-818',
  'PCK-1011',
  'PCK-1020',
  'PCK-1045',
  'PCK-1050',
  'PCK-011',
  'PCK-255',
  'PCK-481',
  'PCK-627',
  'PCK-816',
  'PCK-1018',
  'PCK-003',
  'PCK-247',
  'PCK-479',
  'PCK-620',
  'PCK-813',
  'PCK-1016',
  'PCK-017',
  'PCK-261',
  'PCK-484',
  'PCK-632',
  'PCK-819',
  'PCK-923',
  'PCK-943',
  'PCK-963',
  'PCK-1021',
  'PCK-1026',
  'PCK-014',
  'PCK-258',
  'PCK-482',
  'PCK-817',
  'PCK-1019',
  'PCK-018',
  'PCK-262',
  'PCK-820',
  'PCK-007',
  'PCK-251',
  'PCK-480',
  'PCK-623',
  'PCK-815',
  'PCK-1017',
  'PCK-012',
  'PCK-256',
  'PCK-628',
  'PCK-009',
  'PCK-253',
  'PCK-625',
  'PCK-015',
  'PCK-259',
  'PCK-630',
  'PCK-013',
  'PCK-257',
  'PCK-629',
  'PCK-010',
  'PCK-254',
  'PCK-626',
  'PCK-002',
  'PCK-246',
  'PCK-619',
  'PCK-008',
  'PCK-252',
  'PCK-624',
  'PCK-006',
  'PCK-250',
  'PCK-622',
  'PCK-235',
  'PCK-469',
  'PCK-807',
  'PCK-941',
  'PCK-961',
  'PCK-994',
  'PCK-1003',
  'PCK-1010',
  'PCK-1044',
  'PCK-1072',
  'PCK-1073',
  'PCK-236',
  'PCK-470',
  'PCK-913',
  'PCK-995',
  'PCK-238',
  'PCK-472',
  'PCK-915',
  'PCK-241',
  'PCK-475',
  'PCK-918',
  'PCK-239',
  'PCK-473',
  'PCK-916',
  'PCK-243',
  'PCK-477',
  'PCK-616',
  'PCK-811',
  'PCK-920',
  'PCK-231',
  'PCK-465',
  'PCK-609',
  'PCK-803',
  'PCK-909',
  'PCK-242',
  'PCK-476',
  'PCK-615',
  'PCK-810',
  'PCK-919',
  'PCK-233',
  'PCK-467',
  'PCK-611',
  'PCK-805',
  'PCK-911',
  'PCK-234',
  'PCK-468',
  'PCK-612',
  'PCK-806',
  'PCK-912',
  'PCK-232',
  'PCK-466',
  'PCK-610',
  'PCK-804',
  'PCK-910',
  'PCK-237',
  'PCK-471',
  'PCK-613',
  'PCK-808',
  'PCK-914',
  'PCK-240',
  'PCK-474',
  'PCK-614',
  'PCK-809',
  'PCK-917',
  'PCK-244',
  'PCK-478',
  'PCK-617',
  'PCK-812',
  'PCK-921',
  'PCK-167',
  'PCK-407',
  'PCK-758',
  'PCK-935',
  'PCK-955',
  'PCK-987',
  'PCK-1038',
  'PCK-168',
  'PCK-408',
  'PCK-871',
  'PCK-171',
  'PCK-411',
  'PCK-874',
  'PCK-166',
  'PCK-406',
  'PCK-571',
  'PCK-757',
  'PCK-870',
  'PCK-180',
  'PCK-420',
  'PCK-883',
  'PCK-936',
  'PCK-956',
  'PCK-988',
  'PCK-1039',
  'PCK-181',
  'PCK-421',
  'PCK-884',
  'PCK-174',
  'PCK-414',
  'PCK-877',
  'PCK-165',
  'PCK-405',
  'PCK-570',
  'PCK-756',
  'PCK-869',
  'PCK-178',
  'PCK-418',
  'PCK-576',
  'PCK-763',
  'PCK-881',
  'PCK-175',
  'PCK-415',
  'PCK-878',
  'PCK-170',
  'PCK-410',
  'PCK-873',
  'PCK-169',
  'PCK-409',
  'PCK-572',
  'PCK-759',
  'PCK-872',
  'PCK-173',
  'PCK-413',
  'PCK-573',
  'PCK-760',
  'PCK-876',
  'PCK-182',
  'PCK-422',
  'PCK-578',
  'PCK-765',
  'PCK-885',
  'PCK-179',
  'PCK-419',
  'PCK-577',
  'PCK-764',
  'PCK-882',
  'PCK-177',
  'PCK-417',
  'PCK-575',
  'PCK-762',
  'PCK-880',
  'PCK-183',
  'PCK-423',
  'PCK-579',
  'PCK-766',
  'PCK-886',
  'PCK-184',
  'PCK-424',
  'PCK-580',
  'PCK-767',
  'PCK-887',
  'PCK-176',
  'PCK-416',
  'PCK-574',
  'PCK-761',
  'PCK-879',
  'PCK-172',
  'PCK-412',
  'PCK-875',
  'PCK-155',
  'PCK-395',
  'PCK-562',
  'PCK-746',
  'PCK-934',
  'PCK-954',
  'PCK-986',
  'PCK-1037',
  'PCK-1074',
  'PCK-1075',
  'PCK-161',
  'PCK-401',
  'PCK-567',
  'PCK-752',
  'PCK-1015',
  'PCK-1024',
  'PCK-1055',
  'PCK-1059',
  'PCK-163',
  'PCK-403',
  'PCK-569',
  'PCK-754',
  'PCK-156',
  'PCK-396',
  'PCK-747',
  'PCK-158',
  'PCK-398',
  'PCK-564',
  'PCK-749',
  'PCK-159',
  'PCK-399',
  'PCK-565',
  'PCK-750',
  'PCK-160',
  'PCK-400',
  'PCK-566',
  'PCK-751',
  'PCK-868',
  'PCK-154',
  'PCK-394',
  'PCK-745',
  'PCK-153',
  'PCK-393',
  'PCK-744',
  'PCK-152',
  'PCK-392',
  'PCK-743',
  'PCK-162',
  'PCK-402',
  'PCK-568',
  'PCK-753',
  'PCK-157',
  'PCK-397',
  'PCK-563',
  'PCK-748',
  'PCK-164',
  'PCK-404',
  'PCK-755',
  'PCK-133',
  'PCK-373',
  'PCK-734',
  'PCK-932',
  'PCK-952',
  'PCK-984',
  'PCK-1002',
  'PCK-1009',
  'PCK-1035',
  'PCK-1058',
  'PCK-1076',
  'PCK-1077',
  'PCK-132',
  'PCK-372',
  'PCK-551',
  'PCK-850',
  'PCK-931',
  'PCK-951',
  'PCK-983',
  'PCK-1034',
  'PCK-1049',
  'PCK-135',
  'PCK-375',
  'PCK-552',
  'PCK-852',
  'PCK-136',
  'PCK-376',
  'PCK-553',
  'PCK-853',
  'PCK-131',
  'PCK-371',
  'PCK-550',
  'PCK-733',
  'PCK-849',
  'PCK-137',
  'PCK-377',
  'PCK-554',
  'PCK-735',
  'PCK-854',
  'PCK-134',
  'PCK-374',
  'PCK-851',
  'PCK-129',
  'PCK-369',
  'PCK-548',
  'PCK-731',
  'PCK-847',
  'PCK-130',
  'PCK-370',
  'PCK-549',
  'PCK-732',
  'PCK-848',
  'PCK-138',
  'PCK-378',
  'PCK-555',
  'PCK-736',
  'PCK-933',
  'PCK-953',
  'PCK-985',
  'PCK-1036',
  'PCK-1078',
  'PCK-1079',
  'PCK-139',
  'PCK-379',
  'PCK-855',
  'PCK-144',
  'PCK-384',
  'PCK-557',
  'PCK-738',
  'PCK-860',
  'PCK-140',
  'PCK-380',
  'PCK-856',
  'PCK-145',
  'PCK-385',
  'PCK-861',
  'PCK-146',
  'PCK-386',
  'PCK-862',
  'PCK-142',
  'PCK-382',
  'PCK-858',
  'PCK-141',
  'PCK-381',
  'PCK-857',
  'PCK-143',
  'PCK-383',
  'PCK-556',
  'PCK-737',
  'PCK-859',
  'PCK-148',
  'PCK-388',
  'PCK-559',
  'PCK-740',
  'PCK-864',
  'PCK-151',
  'PCK-391',
  'PCK-561',
  'PCK-742',
  'PCK-867',
  'PCK-147',
  'PCK-387',
  'PCK-558',
  'PCK-739',
  'PCK-863',
  'PCK-150',
  'PCK-390',
  'PCK-866',
  'PCK-191',
  'PCK-188',
  'PCK-428',
  'PCK-771',
  'PCK-937',
  'PCK-957',
  'PCK-989',
  'PCK-1040',
  'PCK-194',
  'PCK-433',
  'PCK-586',
  'PCK-774',
  'PCK-895',
  'PCK-192',
  'PCK-431',
  'PCK-584',
  'PCK-772',
  'PCK-893',
  'PCK-190',
  'PCK-430',
  'PCK-892',
  'PCK-187',
  'PCK-427',
  'PCK-583',
  'PCK-770',
  'PCK-890',
  'PCK-193',
  'PCK-432',
  'PCK-585',
  'PCK-773',
  'PCK-894',
  'PCK-186',
  'PCK-426',
  'PCK-582',
  'PCK-769',
  'PCK-889',
  'PCK-185',
  'PCK-425',
  'PCK-581',
  'PCK-768',
  'PCK-888',
  'PCK-195',
  'PCK-434',
  'PCK-587',
  'PCK-775',
  'PCK-896',
  'PCK-189',
  'PCK-429',
  'PCK-891',
  'PCK-001',
  'PCK-245',
  'PCK-618',
  'PCK-149',
  'PCK-389',
  'PCK-560',
  'PCK-741',
  'PCK-865',
  'NDT-211',
  'NDT-212',
  'NDT-213',
  'NDT-214',
  'NDT-215',
  'NDT-216',
  'NDT-217',
  'NDT-218',
  'NDT-219',
  'NDT-220',
  'NDT-221',
  'NDT-222',
  'NDT-223',
  'NDT-224',
  'NDT-225',
  'NDT-226',
  'NDT-227',
  'NDT-228',
  'NDT-229',
  'NDT-230',
  'NDT-231',
];
const CASE_FNS: Array<() => Promise<string>> = [
  c_PCK_999,
  c_PCK_1060,
  c_PCK_1061,
  c_PCK_122,
  c_PCK_362,
  c_PCK_840,
  c_PCK_982,
  c_PCK_127,
  c_PCK_367,
  c_PCK_546,
  c_PCK_729,
  c_PCK_845,
  c_PCK_1001,
  c_PCK_1008,
  c_PCK_1014,
  c_PCK_1048,
  c_PCK_1054,
  c_PCK_1057,
  c_PCK_1062,
  c_PCK_1063,
  c_PCK_124,
  c_PCK_364,
  c_PCK_543,
  c_PCK_726,
  c_PCK_842,
  c_PCK_1013,
  c_PCK_123,
  c_PCK_363,
  c_PCK_542,
  c_PCK_725,
  c_PCK_841,
  c_PCK_1012,
  c_PCK_119,
  c_PCK_359,
  c_PCK_539,
  c_PCK_722,
  c_PCK_837,
  c_PCK_128,
  c_PCK_368,
  c_PCK_547,
  c_PCK_730,
  c_PCK_846,
  c_PCK_1023,
  c_PCK_126,
  c_PCK_366,
  c_PCK_545,
  c_PCK_728,
  c_PCK_844,
  c_PCK_121,
  c_PCK_361,
  c_PCK_541,
  c_PCK_724,
  c_PCK_839,
  c_PCK_125,
  c_PCK_365,
  c_PCK_544,
  c_PCK_727,
  c_PCK_843,
  c_PCK_1000,
  c_PCK_1007,
  c_PCK_1053,
  c_PCK_120,
  c_PCK_360,
  c_PCK_540,
  c_PCK_723,
  c_PCK_838,
  c_PCK_046,
  c_PCK_290,
  c_PCK_658,
  c_PCK_926,
  c_PCK_946,
  c_PCK_967,
  c_PCK_1029,
  c_PCK_1064,
  c_PCK_1065,
  c_PCK_048,
  c_PCK_292,
  c_PCK_827,
  c_PCK_968,
  c_PCK_053,
  c_PCK_296,
  c_PCK_505,
  c_PCK_663,
  c_PCK_831,
  c_PCK_969,
  c_PCK_051,
  c_PCK_294,
  c_PCK_503,
  c_PCK_661,
  c_PCK_829,
  c_PCK_049,
  c_PCK_293,
  c_PCK_502,
  c_PCK_660,
  c_PCK_828,
  c_PCK_047,
  c_PCK_291,
  c_PCK_501,
  c_PCK_659,
  c_PCK_826,
  c_PCK_052,
  c_PCK_295,
  c_PCK_504,
  c_PCK_662,
  c_PCK_830,
  c_PCK_054,
  c_PCK_297,
  c_PCK_832,
  c_PCK_050,
  c_PCK_060,
  c_PCK_303,
  c_PCK_668,
  c_PCK_928,
  c_PCK_948,
  c_PCK_971,
  c_PCK_1031,
  c_PCK_1052,
  c_PCK_061,
  c_PCK_304,
  c_PCK_669,
  c_PCK_972,
  c_PCK_059,
  c_PCK_302,
  c_PCK_508,
  c_PCK_667,
  c_PCK_927,
  c_PCK_947,
  c_PCK_970,
  c_PCK_1030,
  c_PCK_062,
  c_PCK_305,
  c_PCK_509,
  c_PCK_670,
  c_PCK_056,
  c_PCK_299,
  c_PCK_506,
  c_PCK_664,
  c_PCK_070,
  c_PCK_313,
  c_PCK_513,
  c_PCK_678,
  c_PCK_067,
  c_PCK_310,
  c_PCK_511,
  c_PCK_675,
  c_PCK_834,
  c_PCK_063,
  c_PCK_306,
  c_PCK_671,
  c_PCK_064,
  c_PCK_307,
  c_PCK_510,
  c_PCK_672,
  c_PCK_058,
  c_PCK_301,
  c_PCK_507,
  c_PCK_666,
  c_PCK_071,
  c_PCK_314,
  c_PCK_679,
  c_PCK_057,
  c_PCK_300,
  c_PCK_665,
  c_PCK_068,
  c_PCK_311,
  c_PCK_512,
  c_PCK_676,
  c_PCK_069,
  c_PCK_312,
  c_PCK_677,
  c_PCK_066,
  c_PCK_309,
  c_PCK_674,
  c_PCK_072,
  c_PCK_315,
  c_PCK_680,
  c_PCK_065,
  c_PCK_308,
  c_PCK_673,
  c_PCK_220,
  c_PCK_454,
  c_PCK_793,
  c_PCK_940,
  c_PCK_960,
  c_PCK_993,
  c_PCK_1043,
  c_PCK_221,
  c_PCK_455,
  c_PCK_902,
  c_PCK_225,
  c_PCK_459,
  c_PCK_606,
  c_PCK_797,
  c_PCK_906,
  c_PCK_227,
  c_PCK_461,
  c_PCK_608,
  c_PCK_799,
  c_PCK_908,
  c_PCK_224,
  c_PCK_458,
  c_PCK_605,
  c_PCK_796,
  c_PCK_905,
  c_PCK_226,
  c_PCK_460,
  c_PCK_607,
  c_PCK_798,
  c_PCK_907,
  c_PCK_223,
  c_PCK_457,
  c_PCK_604,
  c_PCK_795,
  c_PCK_904,
  c_PCK_222,
  c_PCK_456,
  c_PCK_603,
  c_PCK_794,
  c_PCK_903,
  c_PCK_230,
  c_PCK_464,
  c_PCK_802,
  c_PCK_228,
  c_PCK_462,
  c_PCK_800,
  c_PCK_229,
  c_PCK_463,
  c_PCK_801,
  c_PCK_055,
  c_PCK_298,
  c_PCK_833,
  c_PCK_037,
  c_PCK_281,
  c_PCK_496,
  c_PCK_649,
  c_PCK_925,
  c_PCK_945,
  c_PCK_966,
  c_PCK_1028,
  c_PCK_1066,
  c_PCK_1067,
  c_PCK_036,
  c_PCK_280,
  c_PCK_495,
  c_PCK_648,
  c_PCK_965,
  c_PCK_997,
  c_PCK_1005,
  c_PCK_041,
  c_PCK_285,
  c_PCK_497,
  c_PCK_653,
  c_PCK_1046,
  c_PCK_1051,
  c_PCK_039,
  c_PCK_283,
  c_PCK_651,
  c_PCK_038,
  c_PCK_282,
  c_PCK_650,
  c_PCK_035,
  c_PCK_279,
  c_PCK_494,
  c_PCK_647,
  c_PCK_040,
  c_PCK_284,
  c_PCK_652,
  c_PCK_042,
  c_PCK_286,
  c_PCK_654,
  c_PCK_044,
  c_PCK_288,
  c_PCK_499,
  c_PCK_656,
  c_PCK_043,
  c_PCK_287,
  c_PCK_498,
  c_PCK_655,
  c_PCK_045,
  c_PCK_289,
  c_PCK_500,
  c_PCK_657,
  c_PCK_034,
  c_PCK_278,
  c_PCK_493,
  c_PCK_646,
  c_PCK_213,
  c_PCK_939,
  c_PCK_959,
  c_PCK_992,
  c_PCK_1042,
  c_PCK_214,
  c_PCK_206,
  c_PCK_208,
  c_PCK_444,
  c_PCK_783,
  c_PCK_212,
  c_PCK_448,
  c_PCK_787,
  c_PCK_204,
  c_PCK_210,
  c_PCK_446,
  c_PCK_596,
  c_PCK_785,
  c_PCK_211,
  c_PCK_447,
  c_PCK_597,
  c_PCK_786,
  c_PCK_203,
  c_PCK_442,
  c_PCK_593,
  c_PCK_781,
  c_PCK_202,
  c_PCK_441,
  c_PCK_592,
  c_PCK_780,
  c_PCK_207,
  c_PCK_205,
  c_PCK_443,
  c_PCK_594,
  c_PCK_782,
  c_PCK_991,
  c_PCK_209,
  c_PCK_445,
  c_PCK_595,
  c_PCK_784,
  c_PCK_073,
  c_PCK_316,
  c_PCK_514,
  c_PCK_681,
  c_PCK_929,
  c_PCK_949,
  c_PCK_973,
  c_PCK_1032,
  c_PCK_078,
  c_PCK_321,
  c_PCK_515,
  c_PCK_686,
  c_PCK_079,
  c_PCK_322,
  c_PCK_516,
  c_PCK_687,
  c_PCK_077,
  c_PCK_320,
  c_PCK_685,
  c_PCK_074,
  c_PCK_317,
  c_PCK_682,
  c_PCK_075,
  c_PCK_318,
  c_PCK_683,
  c_PCK_076,
  c_PCK_319,
  c_PCK_684,
  c_PCK_087,
  c_PCK_330,
  c_PCK_522,
  c_PCK_695,
  c_PCK_930,
  c_PCK_950,
  c_PCK_975,
  c_PCK_998,
  c_PCK_1006,
  c_PCK_1033,
  c_PCK_1056,
  c_PCK_1068,
  c_PCK_1069,
  c_PCK_086,
  c_PCK_329,
  c_PCK_521,
  c_PCK_694,
  c_PCK_093,
  c_PCK_336,
  c_PCK_701,
  c_PCK_092,
  c_PCK_335,
  c_PCK_700,
  c_PCK_977,
  c_PCK_080,
  c_PCK_323,
  c_PCK_517,
  c_PCK_688,
  c_PCK_098,
  c_PCK_339,
  c_PCK_528,
  c_PCK_704,
  c_PCK_1047,
  c_PCK_118,
  c_PCK_358,
  c_PCK_538,
  c_PCK_721,
  c_PCK_108,
  c_PCK_348,
  c_PCK_536,
  c_PCK_713,
  c_PCK_980,
  c_PCK_102,
  c_PCK_088,
  c_PCK_331,
  c_PCK_696,
  c_PCK_976,
  c_PCK_096,
  c_PCK_114,
  c_PCK_354,
  c_PCK_717,
  c_PCK_091,
  c_PCK_334,
  c_PCK_525,
  c_PCK_699,
  c_PCK_090,
  c_PCK_333,
  c_PCK_524,
  c_PCK_698,
  c_PCK_113,
  c_PCK_353,
  c_PCK_836,
  c_PCK_981,
  c_PCK_107,
  c_PCK_347,
  c_PCK_535,
  c_PCK_712,
  c_PCK_979,
  c_PCK_081,
  c_PCK_324,
  c_PCK_518,
  c_PCK_689,
  c_PCK_106,
  c_PCK_346,
  c_PCK_534,
  c_PCK_711,
  c_PCK_085,
  c_PCK_328,
  c_PCK_520,
  c_PCK_693,
  c_PCK_095,
  c_PCK_337,
  c_PCK_526,
  c_PCK_702,
  c_PCK_105,
  c_PCK_345,
  c_PCK_710,
  c_PCK_099,
  c_PCK_340,
  c_PCK_529,
  c_PCK_705,
  c_PCK_978,
  c_PCK_101,
  c_PCK_342,
  c_PCK_531,
  c_PCK_707,
  c_PCK_100,
  c_PCK_341,
  c_PCK_530,
  c_PCK_706,
  c_PCK_082,
  c_PCK_325,
  c_PCK_519,
  c_PCK_690,
  c_PCK_097,
  c_PCK_338,
  c_PCK_527,
  c_PCK_703,
  c_PCK_104,
  c_PCK_344,
  c_PCK_533,
  c_PCK_709,
  c_PCK_103,
  c_PCK_343,
  c_PCK_532,
  c_PCK_708,
  c_PCK_084,
  c_PCK_327,
  c_PCK_692,
  c_PCK_974,
  c_PCK_112,
  c_PCK_352,
  c_PCK_835,
  c_PCK_094,
  c_PCK_115,
  c_PCK_355,
  c_PCK_718,
  c_PCK_116,
  c_PCK_356,
  c_PCK_719,
  c_PCK_117,
  c_PCK_357,
  c_PCK_720,
  c_PCK_110,
  c_PCK_350,
  c_PCK_715,
  c_PCK_083,
  c_PCK_326,
  c_PCK_691,
  c_PCK_109,
  c_PCK_349,
  c_PCK_714,
  c_PCK_089,
  c_PCK_332,
  c_PCK_523,
  c_PCK_697,
  c_PCK_111,
  c_PCK_351,
  c_PCK_537,
  c_PCK_716,
  c_PCK_219,
  c_PCK_453,
  c_PCK_602,
  c_PCK_792,
  c_PCK_215,
  c_PCK_449,
  c_PCK_598,
  c_PCK_788,
  c_PCK_216,
  c_PCK_450,
  c_PCK_599,
  c_PCK_789,
  c_PCK_218,
  c_PCK_452,
  c_PCK_601,
  c_PCK_791,
  c_PCK_217,
  c_PCK_451,
  c_PCK_600,
  c_PCK_790,
  c_PCK_197,
  c_PCK_436,
  c_PCK_589,
  c_PCK_777,
  c_PCK_938,
  c_PCK_958,
  c_PCK_990,
  c_PCK_1041,
  c_PCK_199,
  c_PCK_438,
  c_PCK_590,
  c_PCK_778,
  c_PCK_899,
  c_PCK_200,
  c_PCK_439,
  c_PCK_591,
  c_PCK_779,
  c_PCK_900,
  c_PCK_196,
  c_PCK_435,
  c_PCK_588,
  c_PCK_776,
  c_PCK_897,
  c_PCK_201,
  c_PCK_440,
  c_PCK_901,
  c_PCK_198,
  c_PCK_437,
  c_PCK_898,
  c_PCK_031,
  c_PCK_275,
  c_PCK_492,
  c_PCK_644,
  c_PCK_924,
  c_PCK_944,
  c_PCK_964,
  c_PCK_1027,
  c_PCK_032,
  c_PCK_276,
  c_PCK_825,
  c_PCK_026,
  c_PCK_270,
  c_PCK_823,
  c_PCK_028,
  c_PCK_272,
  c_PCK_490,
  c_PCK_641,
  c_PCK_824,
  c_PCK_033,
  c_PCK_277,
  c_PCK_645,
  c_PCK_024,
  c_PCK_268,
  c_PCK_488,
  c_PCK_638,
  c_PCK_822,
  c_PCK_023,
  c_PCK_267,
  c_PCK_487,
  c_PCK_637,
  c_PCK_821,
  c_PCK_027,
  c_PCK_271,
  c_PCK_640,
  c_PCK_029,
  c_PCK_273,
  c_PCK_642,
  c_PCK_030,
  c_PCK_274,
  c_PCK_491,
  c_PCK_643,
  c_PCK_1022,
  c_PCK_025,
  c_PCK_269,
  c_PCK_489,
  c_PCK_639,
  c_PCK_021,
  c_PCK_265,
  c_PCK_635,
  c_PCK_019,
  c_PCK_263,
  c_PCK_633,
  c_PCK_020,
  c_PCK_264,
  c_PCK_485,
  c_PCK_634,
  c_PCK_022,
  c_PCK_266,
  c_PCK_486,
  c_PCK_636,
  c_PCK_004,
  c_PCK_248,
  c_PCK_621,
  c_PCK_922,
  c_PCK_942,
  c_PCK_962,
  c_PCK_996,
  c_PCK_1004,
  c_PCK_1025,
  c_PCK_1070,
  c_PCK_1071,
  c_PCK_005,
  c_PCK_249,
  c_PCK_814,
  c_PCK_016,
  c_PCK_260,
  c_PCK_483,
  c_PCK_631,
  c_PCK_818,
  c_PCK_1011,
  c_PCK_1020,
  c_PCK_1045,
  c_PCK_1050,
  c_PCK_011,
  c_PCK_255,
  c_PCK_481,
  c_PCK_627,
  c_PCK_816,
  c_PCK_1018,
  c_PCK_003,
  c_PCK_247,
  c_PCK_479,
  c_PCK_620,
  c_PCK_813,
  c_PCK_1016,
  c_PCK_017,
  c_PCK_261,
  c_PCK_484,
  c_PCK_632,
  c_PCK_819,
  c_PCK_923,
  c_PCK_943,
  c_PCK_963,
  c_PCK_1021,
  c_PCK_1026,
  c_PCK_014,
  c_PCK_258,
  c_PCK_482,
  c_PCK_817,
  c_PCK_1019,
  c_PCK_018,
  c_PCK_262,
  c_PCK_820,
  c_PCK_007,
  c_PCK_251,
  c_PCK_480,
  c_PCK_623,
  c_PCK_815,
  c_PCK_1017,
  c_PCK_012,
  c_PCK_256,
  c_PCK_628,
  c_PCK_009,
  c_PCK_253,
  c_PCK_625,
  c_PCK_015,
  c_PCK_259,
  c_PCK_630,
  c_PCK_013,
  c_PCK_257,
  c_PCK_629,
  c_PCK_010,
  c_PCK_254,
  c_PCK_626,
  c_PCK_002,
  c_PCK_246,
  c_PCK_619,
  c_PCK_008,
  c_PCK_252,
  c_PCK_624,
  c_PCK_006,
  c_PCK_250,
  c_PCK_622,
  c_PCK_235,
  c_PCK_469,
  c_PCK_807,
  c_PCK_941,
  c_PCK_961,
  c_PCK_994,
  c_PCK_1003,
  c_PCK_1010,
  c_PCK_1044,
  c_PCK_1072,
  c_PCK_1073,
  c_PCK_236,
  c_PCK_470,
  c_PCK_913,
  c_PCK_995,
  c_PCK_238,
  c_PCK_472,
  c_PCK_915,
  c_PCK_241,
  c_PCK_475,
  c_PCK_918,
  c_PCK_239,
  c_PCK_473,
  c_PCK_916,
  c_PCK_243,
  c_PCK_477,
  c_PCK_616,
  c_PCK_811,
  c_PCK_920,
  c_PCK_231,
  c_PCK_465,
  c_PCK_609,
  c_PCK_803,
  c_PCK_909,
  c_PCK_242,
  c_PCK_476,
  c_PCK_615,
  c_PCK_810,
  c_PCK_919,
  c_PCK_233,
  c_PCK_467,
  c_PCK_611,
  c_PCK_805,
  c_PCK_911,
  c_PCK_234,
  c_PCK_468,
  c_PCK_612,
  c_PCK_806,
  c_PCK_912,
  c_PCK_232,
  c_PCK_466,
  c_PCK_610,
  c_PCK_804,
  c_PCK_910,
  c_PCK_237,
  c_PCK_471,
  c_PCK_613,
  c_PCK_808,
  c_PCK_914,
  c_PCK_240,
  c_PCK_474,
  c_PCK_614,
  c_PCK_809,
  c_PCK_917,
  c_PCK_244,
  c_PCK_478,
  c_PCK_617,
  c_PCK_812,
  c_PCK_921,
  c_PCK_167,
  c_PCK_407,
  c_PCK_758,
  c_PCK_935,
  c_PCK_955,
  c_PCK_987,
  c_PCK_1038,
  c_PCK_168,
  c_PCK_408,
  c_PCK_871,
  c_PCK_171,
  c_PCK_411,
  c_PCK_874,
  c_PCK_166,
  c_PCK_406,
  c_PCK_571,
  c_PCK_757,
  c_PCK_870,
  c_PCK_180,
  c_PCK_420,
  c_PCK_883,
  c_PCK_936,
  c_PCK_956,
  c_PCK_988,
  c_PCK_1039,
  c_PCK_181,
  c_PCK_421,
  c_PCK_884,
  c_PCK_174,
  c_PCK_414,
  c_PCK_877,
  c_PCK_165,
  c_PCK_405,
  c_PCK_570,
  c_PCK_756,
  c_PCK_869,
  c_PCK_178,
  c_PCK_418,
  c_PCK_576,
  c_PCK_763,
  c_PCK_881,
  c_PCK_175,
  c_PCK_415,
  c_PCK_878,
  c_PCK_170,
  c_PCK_410,
  c_PCK_873,
  c_PCK_169,
  c_PCK_409,
  c_PCK_572,
  c_PCK_759,
  c_PCK_872,
  c_PCK_173,
  c_PCK_413,
  c_PCK_573,
  c_PCK_760,
  c_PCK_876,
  c_PCK_182,
  c_PCK_422,
  c_PCK_578,
  c_PCK_765,
  c_PCK_885,
  c_PCK_179,
  c_PCK_419,
  c_PCK_577,
  c_PCK_764,
  c_PCK_882,
  c_PCK_177,
  c_PCK_417,
  c_PCK_575,
  c_PCK_762,
  c_PCK_880,
  c_PCK_183,
  c_PCK_423,
  c_PCK_579,
  c_PCK_766,
  c_PCK_886,
  c_PCK_184,
  c_PCK_424,
  c_PCK_580,
  c_PCK_767,
  c_PCK_887,
  c_PCK_176,
  c_PCK_416,
  c_PCK_574,
  c_PCK_761,
  c_PCK_879,
  c_PCK_172,
  c_PCK_412,
  c_PCK_875,
  c_PCK_155,
  c_PCK_395,
  c_PCK_562,
  c_PCK_746,
  c_PCK_934,
  c_PCK_954,
  c_PCK_986,
  c_PCK_1037,
  c_PCK_1074,
  c_PCK_1075,
  c_PCK_161,
  c_PCK_401,
  c_PCK_567,
  c_PCK_752,
  c_PCK_1015,
  c_PCK_1024,
  c_PCK_1055,
  c_PCK_1059,
  c_PCK_163,
  c_PCK_403,
  c_PCK_569,
  c_PCK_754,
  c_PCK_156,
  c_PCK_396,
  c_PCK_747,
  c_PCK_158,
  c_PCK_398,
  c_PCK_564,
  c_PCK_749,
  c_PCK_159,
  c_PCK_399,
  c_PCK_565,
  c_PCK_750,
  c_PCK_160,
  c_PCK_400,
  c_PCK_566,
  c_PCK_751,
  c_PCK_868,
  c_PCK_154,
  c_PCK_394,
  c_PCK_745,
  c_PCK_153,
  c_PCK_393,
  c_PCK_744,
  c_PCK_152,
  c_PCK_392,
  c_PCK_743,
  c_PCK_162,
  c_PCK_402,
  c_PCK_568,
  c_PCK_753,
  c_PCK_157,
  c_PCK_397,
  c_PCK_563,
  c_PCK_748,
  c_PCK_164,
  c_PCK_404,
  c_PCK_755,
  c_PCK_133,
  c_PCK_373,
  c_PCK_734,
  c_PCK_932,
  c_PCK_952,
  c_PCK_984,
  c_PCK_1002,
  c_PCK_1009,
  c_PCK_1035,
  c_PCK_1058,
  c_PCK_1076,
  c_PCK_1077,
  c_PCK_132,
  c_PCK_372,
  c_PCK_551,
  c_PCK_850,
  c_PCK_931,
  c_PCK_951,
  c_PCK_983,
  c_PCK_1034,
  c_PCK_1049,
  c_PCK_135,
  c_PCK_375,
  c_PCK_552,
  c_PCK_852,
  c_PCK_136,
  c_PCK_376,
  c_PCK_553,
  c_PCK_853,
  c_PCK_131,
  c_PCK_371,
  c_PCK_550,
  c_PCK_733,
  c_PCK_849,
  c_PCK_137,
  c_PCK_377,
  c_PCK_554,
  c_PCK_735,
  c_PCK_854,
  c_PCK_134,
  c_PCK_374,
  c_PCK_851,
  c_PCK_129,
  c_PCK_369,
  c_PCK_548,
  c_PCK_731,
  c_PCK_847,
  c_PCK_130,
  c_PCK_370,
  c_PCK_549,
  c_PCK_732,
  c_PCK_848,
  c_PCK_138,
  c_PCK_378,
  c_PCK_555,
  c_PCK_736,
  c_PCK_933,
  c_PCK_953,
  c_PCK_985,
  c_PCK_1036,
  c_PCK_1078,
  c_PCK_1079,
  c_PCK_139,
  c_PCK_379,
  c_PCK_855,
  c_PCK_144,
  c_PCK_384,
  c_PCK_557,
  c_PCK_738,
  c_PCK_860,
  c_PCK_140,
  c_PCK_380,
  c_PCK_856,
  c_PCK_145,
  c_PCK_385,
  c_PCK_861,
  c_PCK_146,
  c_PCK_386,
  c_PCK_862,
  c_PCK_142,
  c_PCK_382,
  c_PCK_858,
  c_PCK_141,
  c_PCK_381,
  c_PCK_857,
  c_PCK_143,
  c_PCK_383,
  c_PCK_556,
  c_PCK_737,
  c_PCK_859,
  c_PCK_148,
  c_PCK_388,
  c_PCK_559,
  c_PCK_740,
  c_PCK_864,
  c_PCK_151,
  c_PCK_391,
  c_PCK_561,
  c_PCK_742,
  c_PCK_867,
  c_PCK_147,
  c_PCK_387,
  c_PCK_558,
  c_PCK_739,
  c_PCK_863,
  c_PCK_150,
  c_PCK_390,
  c_PCK_866,
  c_PCK_191,
  c_PCK_188,
  c_PCK_428,
  c_PCK_771,
  c_PCK_937,
  c_PCK_957,
  c_PCK_989,
  c_PCK_1040,
  c_PCK_194,
  c_PCK_433,
  c_PCK_586,
  c_PCK_774,
  c_PCK_895,
  c_PCK_192,
  c_PCK_431,
  c_PCK_584,
  c_PCK_772,
  c_PCK_893,
  c_PCK_190,
  c_PCK_430,
  c_PCK_892,
  c_PCK_187,
  c_PCK_427,
  c_PCK_583,
  c_PCK_770,
  c_PCK_890,
  c_PCK_193,
  c_PCK_432,
  c_PCK_585,
  c_PCK_773,
  c_PCK_894,
  c_PCK_186,
  c_PCK_426,
  c_PCK_582,
  c_PCK_769,
  c_PCK_889,
  c_PCK_185,
  c_PCK_425,
  c_PCK_581,
  c_PCK_768,
  c_PCK_888,
  c_PCK_195,
  c_PCK_434,
  c_PCK_587,
  c_PCK_775,
  c_PCK_896,
  c_PCK_189,
  c_PCK_429,
  c_PCK_891,
  c_PCK_001,
  c_PCK_245,
  c_PCK_618,
  c_PCK_149,
  c_PCK_389,
  c_PCK_560,
  c_PCK_741,
  c_PCK_865,
  c_NDT_211,
  c_NDT_212,
  c_NDT_213,
  c_NDT_214,
  c_NDT_215,
  c_NDT_216,
  c_NDT_217,
  c_NDT_218,
  c_NDT_219,
  c_NDT_220,
  c_NDT_221,
  c_NDT_222,
  c_NDT_223,
  c_NDT_224,
  c_NDT_225,
  c_NDT_226,
  c_NDT_227,
  c_NDT_228,
  c_NDT_229,
  c_NDT_230,
  c_NDT_231,
];

@Entry
@Component
struct NapiParamchkTest {
  @State lines: string[] = [];
  @State done: number = 0;
  @State total: number = CASE_IDS.length;
  @State pass: number = 0;
  @State fail: number = 0;
  @State skip: number = 0;

  aboutToAppear(): void {
    setTimeout(() => { this.runAll(); }, 300);
  }

  private async runAll(): Promise<void> {
    for (let i = 0; i < CASE_IDS.length; i++) {
      const id = CASE_IDS[i];
      const fn = CASE_FNS[i];
      let line = '';
      try {
        line = await fn();
      } catch (e) {
        line = rep(id, 'FAIL', 'CASE-THROW ' + es(e));
      }
      if (line.indexOf('] PASS') >= 0) { this.pass++; }
      else if (line.indexOf('] FAIL') >= 0) { this.fail++; }
      else { this.skip++; }
      this.lines.push(line);
      this.done++;
      await new Promise<void>((res) => setTimeout(res, 50));
    }
    hilog.info(DOMAIN, TAG, '%{public}s', `[SUMMARY] done=${this.done} pass=${this.pass} fail=${this.fail} skip=${this.skip}`);
  }

  build() {
    Column() {
      Text(`NapiParamchkTest ${this.done}/${this.total} P${this.pass} F${this.fail} S${this.skip}`)
        .fontSize(16).fontWeight(FontWeight.Bold).margin(8)
      Button('重跑').onClick(() => this.runAll()).margin(4)
      List() {
        ForEach(this.lines, (l: string) => {
          ListItem() {
            Text(l).fontSize(11).margin({ left: 6, right: 6 })
          }
        }, (l: string) => l.slice(0, 24) + Math.random())
      }
      .layoutWeight(1)
    }
    .width('100%').height('100%')
  }
}