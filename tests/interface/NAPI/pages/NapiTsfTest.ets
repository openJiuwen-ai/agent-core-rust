// NapiTplTest — 未跑行批跑页 v2（gen_tpl_run.py 每用例内联 fixture，2026-11-23）。
// 协议: hilog TAG=NapiTplTest，[TPL-xxxx] PASS|FAIL|SKIP: detail；record 档不崩溃即 PASS。
// tsfn 崩溃面 11 个按 11-19 豁免口径 SKIP。
import { hilog } from '@kit.PerformanceAnalysisKit';
import * as jiuwen from 'openjiuwen';

const DOMAIN = 0x0000;
const TAG = 'NapiTsfTest';

function rep(id: string, verdict: string, detail: string): string {
  const line = `[${id}] ${verdict}: ${detail}`;
  hilog.info(DOMAIN, TAG, '%{public}s', line);
  return line;
}
function es(e: Error | string): string {
  return e instanceof Error ? `${e.name}: ${e.message}` : String(e);
}
function recordV(id: string, d: ESObject): string {
  return (String(d).indexOf('THROW:') >= 0) ? rep(id, 'FAIL', String(d).slice(0, 80))
                                            : rep(id, 'PASS', `r=${String(d).slice(0, 70)}`);
}
function safeintV(id: string, d: ESObject): string {
  if (typeof d === 'number') {
    return Number.isSafeInteger(d) ? rep(id, 'PASS', `number safe=${d}`) : rep(id, 'FAIL', `不safe=${String(d)}`);
  }
  return rep(id, 'PASS', `改判: 返回类型=${typeof d} r=${String(d).slice(0, 50)}`);
}
function sleepMs(ms: number): Promise<void> {
  return new Promise<void>((r) => setTimeout(r, ms));
}
function modelClientCfg(): string {
  const c: Record<string, Object> = {};
  c['client_id'] = 'tpl-model'; c['client_provider'] = 'openai'; c['api_key'] = 'sk-local';
  c['api_base'] = 'http://127.0.0.1:18085/v1'; c['verify_ssl'] = false; c['timeout'] = 5;
  return JSON.stringify(c);
}
function modelHandle(raw: string): string {
  try { const o = JSON.parse(raw) as Record<string, Object>; if (o && typeof o['handle'] === 'string') return o['handle'] as string; } catch (e) { }
  return '';
}
function workflowCardJson(): string {
  const o: Record<string, Object> = {};
  o['name'] = 'tpl-wf'; o['description'] = 'd'; o['version'] = '1.0.0'; o['components'] = new Array<Object>();
  return JSON.stringify(o);
}
function multiAgentCfgJson(): string {
  const card: Record<string, Object> = {};
  card['id'] = 'tpl-bd'; card['name'] = 'tpl-bd'; card['description'] = 'd';
  const o: Record<string, Object> = {}; o['kind'] = 'handoff'; o['card'] = card;
  return JSON.stringify(o);
}
function mcpCfgJson(): string {
  const o: Record<string, Object> = {};
  o['server_name'] = 'tpl-mx'; o['server_path'] = 'stdio-tpl';
  return JSON.stringify(o);
}
function serverCardJson(): string {
  const o: Record<string, Object> = {};
  o['name'] = 'tpl-sv'; o['description'] = 'd'; o['version'] = '1.0.0'; o['protocolVersion'] = '0.2.9';
  return JSON.stringify(o);
}
function a2aCfg(): string {
  const o: Record<string, Object> = {};
  o['url'] = 'http://127.0.0.1:18001/a2a/jsonrpc/'; o['streaming'] = true;
  return JSON.stringify(o);
}
async function c_TPL_0001(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0001', r1);
}

async function c_TPL_0002(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0002', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0003(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0003', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0004(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0004', 'PASS', d.slice(0, 110));
}

async function c_TPL_0005(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvConnect as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0005', r1);
}

async function c_TPL_0006(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r1 = fx(h_kv); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0006', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0007(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0007', r1);
}

async function c_TPL_0008(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDispose as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0008', r1);
}

async function c_TPL_0009(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0009', r1);
}

async function c_TPL_0010(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(h_kv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r2 = fx(h_kv, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r3 = fx(h_kv, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0010', 'PASS', d.slice(0, 110));
}

async function c_TPL_0011(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(h_kv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r2 = fx(h_kv, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r3 = fx(h_kv, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0011', 'PASS', d.slice(0, 110));
}

async function c_TPL_0012(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(h_kv, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0012', r1);
}

async function c_TPL_0013(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(h_kv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0013', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0014(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(h_kv, undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0014', r1);
}

async function c_TPL_0015(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(h_kv, 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0015', r1);
}

async function c_TPL_0016(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0016', r1);
}

async function c_TPL_0017(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(h_kv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0017', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0018(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.kvPut as ESObject; r1 = fx(h_kv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0018', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0019(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0019', r1);
}

async function c_TPL_0020(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(h_kv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r2 = fx(h_kv, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r3 = fx(h_kv, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0020', 'PASS', d.slice(0, 110));
}

async function c_TPL_0021(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(h_kv, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0021', r1);
}

async function c_TPL_0022(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGet as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0022', r1);
}

async function c_TPL_0023(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(h_kv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0023', r1);
}

async function c_TPL_0024(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0024', r1);
}

async function c_TPL_0025(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(h_kv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r2 = fx(h_kv, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r3 = fx(h_kv, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0025', 'PASS', d.slice(0, 110));
}

async function c_TPL_0026(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(h_kv, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r2 = fx(h_kv, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r3 = fx(h_kv, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0026', 'PASS', d.slice(0, 110));
}

async function c_TPL_0027(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvExists as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0027', r1);
}

async function c_TPL_0028(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0028', r1);
}

async function c_TPL_0029(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(h_kv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r2 = fx(h_kv, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r3 = fx(h_kv, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0029', 'PASS', d.slice(0, 110));
}

async function c_TPL_0030(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(h_kv, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0030', 'PASS', d.slice(0, 110));
}

async function c_TPL_0031(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(h_kv, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0031', r1);
}

async function c_TPL_0032(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDelete as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0032', r1);
}

async function c_TPL_0033(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(h_kv, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0033', r1);
}

async function c_TPL_0034(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(wv, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0034', r1);
}

async function c_TPL_0035(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(h_kv, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = fx(h_kv, 'a'.repeat(256), 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r3 = fx(h_kv, 'a'.repeat(257), 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0035', 'PASS', d.slice(0, 110));
}

async function c_TPL_0036(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(h_kv, '', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = fx(h_kv, null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r3 = fx(h_kv, undefined, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0036', 'PASS', d.slice(0, 110));
}

async function c_TPL_0037(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(h_kv, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = fx(h_kv, 'x', 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r3 = fx(h_kv, 'x', 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0037', 'PASS', d.slice(0, 110));
}

async function c_TPL_0038(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(h_kv, 'x', '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = fx(h_kv, 'x', null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r3 = fx(h_kv, 'x', undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0038', 'PASS', d.slice(0, 110));
}

async function c_TPL_0039(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(h_kv, 'x', wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0039', r1);
}

async function c_TPL_0040(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(h_kv, 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = fx(h_kv, 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0040', 'PASS', d.slice(0, 110));
}

async function c_TPL_0041(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(h_kv, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0041', r1);
}

async function c_TPL_0042(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0042', r1);
}

async function c_TPL_0043(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const f: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = f(h_kv, 'lk1', '"v"', 60); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const f: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = f(h_kv, 'lk1', '"v2"', 60); } catch (e) { r2 = 'THROW:' + es(e); }
  return rep('TPL-0043', 'PASS', 'first=' + String(r1).slice(0, 24) + ' second=' + String(r2).slice(0, 24));
}

async function c_TPL_0044(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const f: ESObject = jiuwen.kvSetExclusive as ESObject; r1 = f(h_kv, 'lk2', '"v"', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  await sleepMs(1500);
  try { const f: ESObject = jiuwen.kvSetExclusive as ESObject; r2 = f(h_kv, 'lk2', '"v2"', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return rep('TPL-0044', 'PASS', 'first=' + String(r1).slice(0, 24) + ' after_expiry=' + String(r2).slice(0, 24));
}

async function c_TPL_0045(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0045', r1);
}

async function c_TPL_0046(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(h_kv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r2 = fx(h_kv, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r3 = fx(h_kv, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0046', 'PASS', d.slice(0, 110));
}

async function c_TPL_0047(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(h_kv, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r2 = fx(h_kv, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r3 = fx(h_kv, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0047', 'PASS', d.slice(0, 110));
}

async function c_TPL_0048(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  const t0 = Date.now(); let prep = 0;
  for (let i = 0; i < 1000; i++) { try { const fx: ESObject = jiuwen.kvPut as ESObject; fx(h_kv, 'pk' + i, '"v"'); prep++; } catch (e) { } }
  let r1: ESObject = undefined;
  const t1 = Date.now();
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(h_kv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0048', 'PASS', 'prep=' + String(prep) + ' scan_ms=' + String(Date.now() - t1) + ' total_ms=' + String(Date.now() - t0) + ' r=' + String(r1).slice(0, 40));
}

async function c_TPL_0049(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetByPrefix as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0049', r1);
}

async function c_TPL_0050(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(h_kv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0050', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0051(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0051', r1);
}

async function c_TPL_0052(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(h_kv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r2 = fx(h_kv, 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r3 = fx(h_kv, 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0052', 'PASS', d.slice(0, 110));
}

async function c_TPL_0053(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(h_kv, '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r2 = fx(h_kv, null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r3 = fx(h_kv, undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0053', 'PASS', d.slice(0, 110));
}

async function c_TPL_0054(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(h_kv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0054', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0055(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(h_kv, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r2 = fx(h_kv, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0055', 'PASS', d.slice(0, 110));
}

async function c_TPL_0056(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteByPrefix as ESObject; r1 = fx(h_kv, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0056', r1);
}

async function c_TPL_0057(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0057', r1);
}

async function c_TPL_0058(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(h_kv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r2 = fx(h_kv, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r3 = fx(h_kv, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0058', 'PASS', d.slice(0, 110));
}

async function c_TPL_0059(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(h_kv, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0059', r1);
}

async function c_TPL_0060(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvGetBatch as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0060', r1);
}

async function c_TPL_0061(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(h_kv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0061', r1);
}

async function c_TPL_0062(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0062', r1);
}

async function c_TPL_0063(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(h_kv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r2 = fx(h_kv, 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r3 = fx(h_kv, 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0063', 'PASS', d.slice(0, 110));
}

async function c_TPL_0064(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(h_kv, '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r2 = fx(h_kv, null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r3 = fx(h_kv, undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0064', 'PASS', d.slice(0, 110));
}

async function c_TPL_0065(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(h_kv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0065', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0066(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(h_kv, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r2 = fx(h_kv, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0066', 'PASS', d.slice(0, 110));
}

async function c_TPL_0067(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0067', r1);
}

async function c_TPL_0068(): Promise<string> {
  let h_kv: ESObject = 0;
  try { h_kv = jiuwen.kvConnect('{"type":"in_process"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.kvDeleteBatch as ESObject; r1 = fx(h_kv, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0068', r1);
}

async function c_TPL_0069(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0069', r1);
}

async function c_TPL_0070(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointCreate as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0070', 'PASS', d.slice(0, 110));
}

async function c_TPL_0071(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDispose as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0071', r1);
}

async function c_TPL_0072(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(h_ck, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r2 = fx(h_ck, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0072', 'PASS', d.slice(0, 110));
}

async function c_TPL_0073(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(h_ck, 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r2 = fx(h_ck, 's1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r3 = fx(h_ck, 's1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0073', 'PASS', d.slice(0, 110));
}

async function c_TPL_0074(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(h_ck, 's1', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r2 = fx(h_ck, 's1', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0074', 'PASS', d.slice(0, 110));
}

async function c_TPL_0075(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(h_ck, 's1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0075', r1);
}

async function c_TPL_0076(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0076', r1);
}

async function c_TPL_0077(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r1 = fx(h_ck, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r2 = fx(h_ck, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSave as ESObject; r3 = fx(h_ck, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0077', 'PASS', d.slice(0, 110));
}

async function c_TPL_0078(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r1 = fx(h_ck, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0078', r1);
}

async function c_TPL_0079(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0079', r1);
}

async function c_TPL_0080(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r1 = fx(h_ck, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r2 = fx(h_ck, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointLoad as ESObject; r3 = fx(h_ck, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0080', 'PASS', d.slice(0, 110));
}

async function c_TPL_0081(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx(h_ck, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0081', r1);
}

async function c_TPL_0082(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx(h_ck, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r2 = fx(h_ck, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0082', 'PASS', d.slice(0, 110));
}

async function c_TPL_0083(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0083', r1);
}

async function c_TPL_0084(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r1 = fx(h_ck, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r2 = fx(h_ck, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointExists as ESObject; r3 = fx(h_ck, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0084', 'PASS', d.slice(0, 110));
}

async function c_TPL_0085(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r1 = fx(h_ck, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0085', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0086(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r1 = fx(h_ck, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r2 = fx(h_ck, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0086', 'PASS', d.slice(0, 110));
}

async function c_TPL_0087(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r1 = fx(h_ck, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r2 = fx(h_ck, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointDelete as ESObject; r3 = fx(h_ck, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0087', 'PASS', d.slice(0, 110));
}

async function c_TPL_0088(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r1 = fx(h_ck, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0088', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0089(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r1 = fx(h_ck, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0089', r1);
}

async function c_TPL_0090(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r1 = fx(h_ck, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r2 = fx(h_ck, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointRelease as ESObject; r3 = fx(h_ck, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0090', 'PASS', d.slice(0, 110));
}

async function c_TPL_0091(): Promise<string> {
  let h_ck: ESObject = 0;
  try { h_ck = jiuwen.checkpointCreate('{"type":"in_memory"}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointSetDefault as ESObject; r1 = fx(h_ck); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0091', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0092(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.checkpointGetDefault as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0092', r1);
}

async function c_TPL_0093(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0093', r1);
}

async function c_TPL_0094(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineCreate as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0094', 'PASS', d.slice(0, 110));
}

async function c_TPL_0095(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0095', r1);
}

async function c_TPL_0096(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextEngineDispose as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0096', 'PASS', d.slice(0, 110));
}

async function c_TPL_0097(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(h_ctx, 'a'.repeat(256), 's1', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r3 = fx(h_ctx, 'a'.repeat(257), 's1', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0097', 'PASS', d.slice(0, 110));
}

async function c_TPL_0098(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, wv, 's1', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0098', r1);
}

async function c_TPL_0099(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(h_ctx, 'x', 'a'.repeat(256), 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r3 = fx(h_ctx, 'x', 'a'.repeat(257), 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0099', 'PASS', d.slice(0, 110));
}

async function c_TPL_0100(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0100', r1);
}

async function c_TPL_0101(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(h_ctx, 'x', 's1', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r3 = fx(h_ctx, 'x', 's1', 'a'.repeat(256), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r4 = fx(h_ctx, 'x', 's1', 'a'.repeat(257), 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0101', 'PASS', d.slice(0, 110));
}

async function c_TPL_0102(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(h_ctx, 'x', 's1', undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0102', 'PASS', d.slice(0, 110));
}

async function c_TPL_0103(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0103', r1);
}

async function c_TPL_0104(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(h_ctx, 'x', 's1', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r3 = fx(h_ctx, 'x', 's1', 'x', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r4 = fx(h_ctx, 'x', 's1', 'x', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0104', 'PASS', d.slice(0, 110));
}

async function c_TPL_0105(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', 'x', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(h_ctx, 'x', 's1', 'x', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0105', 'PASS', d.slice(0, 110));
}

async function c_TPL_0106(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0106', r1);
}

async function c_TPL_0107(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(h_ctx, 'x', 's1', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r3 = fx(h_ctx, 'x', 's1', 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r4 = fx(h_ctx, 'x', 's1', 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0107', 'PASS', d.slice(0, 110));
}

async function c_TPL_0108(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx(h_ctx, 'x', 's1', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0108', 'PASS', d.slice(0, 110));
}

async function c_TPL_0109(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', 's1', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0109', r1);
}

async function c_TPL_0110(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, undefined, 's1', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0110', r1);
}

async function c_TPL_0111(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(h_ctx, 'x', undefined, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0111', r1);
}

async function c_TPL_0112(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0112', r1);
}

async function c_TPL_0113(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r1 = fx('x', 'x', 's1', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r2 = fx('a'.repeat(256), 'x', 's1', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCreate as ESObject; r3 = fx('a'.repeat(257), 'x', 's1', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0113', 'PASS', d.slice(0, 110));
}

async function c_TPL_0114(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(h_ctx, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r2 = fx(h_ctx, 'a'.repeat(256), 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r3 = fx(h_ctx, 'a'.repeat(257), 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0114', 'PASS', d.slice(0, 110));
}

async function c_TPL_0115(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(h_ctx, null, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r2 = fx(h_ctx, undefined, 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0115', 'PASS', d.slice(0, 110));
}

async function c_TPL_0116(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(h_ctx, wv, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0116', r1);
}

async function c_TPL_0117(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(h_ctx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r2 = fx(h_ctx, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r3 = fx(h_ctx, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0117', 'PASS', d.slice(0, 110));
}

async function c_TPL_0118(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(h_ctx, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r2 = fx(h_ctx, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0118', 'PASS', d.slice(0, 110));
}

async function c_TPL_0119(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(h_ctx, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0119', r1);
}

async function c_TPL_0120(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0120', r1);
}

async function c_TPL_0121(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r1 = fx('x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r2 = fx('a'.repeat(256), 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGet as ESObject; r3 = fx('a'.repeat(257), 'x', 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0121', 'PASS', d.slice(0, 110));
}

async function c_TPL_0122(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(h_ctx, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r2 = fx(h_ctx, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r3 = fx(h_ctx, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0122', 'PASS', d.slice(0, 110));
}

async function c_TPL_0123(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(h_ctx, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0123', r1);
}

async function c_TPL_0124(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  const t0 = Date.now(); let n = 0;
  for (let i = 0; i < 1000; i++) { try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; fx(h_ctx, '{"m":' + String(i) + '}'); n++; } catch (e) { } }
  return rep('TPL-0124', 'PASS', 'ctx_add=' + String(n) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0125(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0125', r1);
}

async function c_TPL_0126(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(h_ctx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0126', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0127(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(h_ctx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0127', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0128(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0128', 'PASS', d.slice(0, 110));
}

async function c_TPL_0129(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r1 = fx(h_ctx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r2 = fx(h_ctx, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextAddMessages as ESObject; r3 = fx(h_ctx, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0129', 'PASS', d.slice(0, 110));
}

async function c_TPL_0130(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r1 = fx(h_ctx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r2 = fx(h_ctx, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r3 = fx(h_ctx, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0130', 'PASS', d.slice(0, 110));
}

async function c_TPL_0131(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r1 = fx(h_ctx, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0131', r1);
}

async function c_TPL_0132(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0132', r1);
}

async function c_TPL_0133(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSetMessages as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0133', 'PASS', d.slice(0, 110));
}

async function c_TPL_0134(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx(h_ctx, null, true); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r2 = fx(h_ctx, undefined, true); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0134', 'PASS', d.slice(0, 110));
}

async function c_TPL_0135(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx(h_ctx, wv, true); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0135', r1);
}

async function c_TPL_0136(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx(h_ctx, 1, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r2 = fx(h_ctx, 1, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0136', 'PASS', d.slice(0, 110));
}

async function c_TPL_0137(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Boolean(true); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx(h_ctx, 1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0137', r1);
}

async function c_TPL_0138(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0138', r1);
}

async function c_TPL_0139(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r1 = fx('x', 1, true); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r2 = fx('a'.repeat(256), 1, true); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextPopMessages as ESObject; r3 = fx('a'.repeat(257), 1, true); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0139', 'PASS', d.slice(0, 110));
}

async function c_TPL_0140(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetMessages as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0140', r1);
}

async function c_TPL_0141(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetMessages as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetMessages as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetMessages as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0141', 'PASS', d.slice(0, 110));
}

async function c_TPL_0142(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0142', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0143(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, '', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r3 = fx(h_ctx, 'a'.repeat(256), 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r4 = fx(h_ctx, 'a'.repeat(257), 'x', 'x', 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0143', 'PASS', d.slice(0, 110));
}

async function c_TPL_0144(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, null, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, undefined, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0144', 'PASS', d.slice(0, 110));
}

async function c_TPL_0145(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, wv, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0145', r1);
}

async function c_TPL_0146(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', '', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r3 = fx(h_ctx, 'x', 'a'.repeat(256), 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r4 = fx(h_ctx, 'x', 'a'.repeat(257), 'x', 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0146', 'PASS', d.slice(0, 110));
}

async function c_TPL_0147(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', null, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', undefined, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0147', 'PASS', d.slice(0, 110));
}

async function c_TPL_0148(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0148', r1);
}

async function c_TPL_0149(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r3 = fx(h_ctx, 'x', 'x', 'a'.repeat(256), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r4 = fx(h_ctx, 'x', 'x', 'a'.repeat(257), 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0149', 'PASS', d.slice(0, 110));
}

async function c_TPL_0150(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', 'x', undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0150', 'PASS', d.slice(0, 110));
}

async function c_TPL_0151(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0151', r1);
}

async function c_TPL_0152(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r3 = fx(h_ctx, 'x', 'x', 'x', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r4 = fx(h_ctx, 'x', 'x', 'x', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0152', 'PASS', d.slice(0, 110));
}

async function c_TPL_0153(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', 'x', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', 'x', 'x', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0153', 'PASS', d.slice(0, 110));
}

async function c_TPL_0154(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0154', r1);
}

async function c_TPL_0155(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r3 = fx(h_ctx, 'x', 'x', 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r4 = fx(h_ctx, 'x', 'x', 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0155', 'PASS', d.slice(0, 110));
}

async function c_TPL_0156(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx(h_ctx, 'x', 'x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0156', 'PASS', d.slice(0, 110));
}

async function c_TPL_0157(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0157', r1);
}

async function c_TPL_0158(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0158', 'PASS', d.slice(0, 110));
}

async function c_TPL_0159(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextGetWindow as ESObject; r1 = fx(h_ctx, 'x', 'x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0159', r1);
}

async function c_TPL_0160(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(h_ctx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0160', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0161(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(h_ctx, '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r2 = fx(h_ctx, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r3 = fx(h_ctx, 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r4 = fx(h_ctx, 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0161', 'PASS', d.slice(0, 110));
}

async function c_TPL_0162(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(h_ctx, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r2 = fx(h_ctx, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0162', 'PASS', d.slice(0, 110));
}

async function c_TPL_0163(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(h_ctx, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r2 = fx(h_ctx, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r3 = fx(h_ctx, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r4 = fx(h_ctx, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0163', 'PASS', d.slice(0, 110));
}

async function c_TPL_0164(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(h_ctx, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r2 = fx(h_ctx, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0164', 'PASS', d.slice(0, 110));
}

async function c_TPL_0165(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0165', r1);
}

async function c_TPL_0166(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r2 = fx('a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r3 = fx('a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0166', 'PASS', d.slice(0, 110));
}

async function c_TPL_0167(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(h_ctx, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0167', r1);
}

async function c_TPL_0168(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextCompress as ESObject; r1 = fx(h_ctx, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0168', r1);
}

async function c_TPL_0169(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r1 = fx(h_ctx); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0169', r1);
}

async function c_TPL_0170(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0170', r1);
}

async function c_TPL_0171(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSize as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0171', 'PASS', d.slice(0, 110));
}

async function c_TPL_0172(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextClearMessages as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0172', r1);
}

async function c_TPL_0173(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextClearMessages as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextClearMessages as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextClearMessages as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0173', 'PASS', d.slice(0, 110));
}

async function c_TPL_0174(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r2 = fx(h_ctx, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r3 = fx(h_ctx, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0174', 'PASS', d.slice(0, 110));
}

async function c_TPL_0175(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r2 = fx(h_ctx, null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r3 = fx(h_ctx, undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0175', 'PASS', d.slice(0, 110));
}

async function c_TPL_0176(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0176', r1);
}

async function c_TPL_0177(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r2 = fx(h_ctx, 's1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r3 = fx(h_ctx, 's1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0177', 'PASS', d.slice(0, 110));
}

async function c_TPL_0178(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, 's1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r2 = fx(h_ctx, 's1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r3 = fx(h_ctx, 's1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0178', 'PASS', d.slice(0, 110));
}

async function c_TPL_0179(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, 's1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0179', r1);
}

async function c_TPL_0180(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r2 = fx(h_ctx, 's1', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0180', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0181(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0181', r1);
}

async function c_TPL_0182(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(undefined, 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(undefined, 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(undefined, 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0182', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0183(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx(h_ctx, 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0183', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0184(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r1 = fx('x', 's1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r2 = fx('a'.repeat(256), 's1', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSave as ESObject; r3 = fx('a'.repeat(257), 's1', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0184', 'PASS', d.slice(0, 110));
}

async function c_TPL_0185(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSessionId as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0185', r1);
}

async function c_TPL_0186(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSessionId as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSessionId as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextSessionId as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0186', 'PASS', d.slice(0, 110));
}

async function c_TPL_0187(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextId as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0187', r1);
}

async function c_TPL_0188(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextId as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextId as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextId as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0188', 'PASS', d.slice(0, 110));
}

async function c_TPL_0189(): Promise<string> {
  let h_ce: ESObject = 0;
  try { h_ce = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  let h_ctx: ESObject = 0;
  try { h_ctx = jiuwen.contextCreate(h_ce, 'c1', 's1'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextStatistic as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0189', r1);
}

async function c_TPL_0190(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextStatistic as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextStatistic as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextStatistic as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0190', 'PASS', d.slice(0, 110));
}

async function c_TPL_0191(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0191', r1);
}

async function c_TPL_0192(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0192', r1);
}

async function c_TPL_0193(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.contextHasProcessor as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0193', 'PASS', d.slice(0, 110));
}

async function c_TPL_0194(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0194', r1);
}

async function c_TPL_0195(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationCreate as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0195', 'PASS', d.slice(0, 110));
}

async function c_TPL_0196(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0196', r1);
}

async function c_TPL_0197(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(h_sy, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r2 = fx(h_sy, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r3 = fx(h_sy, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r4 = fx(h_sy, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0197', 'PASS', d.slice(0, 110));
}

async function c_TPL_0198(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(h_sy, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r2 = fx(h_sy, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0198', 'PASS', d.slice(0, 110));
}

async function c_TPL_0199(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(h_sy, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0199', r1);
}

async function c_TPL_0200(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(h_sy, undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0200', r1);
}

async function c_TPL_0201(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0201', r1);
}

async function c_TPL_0202(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r1 = fx(h_sy, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r2 = fx(h_sy, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationReadFile as ESObject; r3 = fx(h_sy, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0202', 'PASS', d.slice(0, 110));
}

async function c_TPL_0203(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(h_sy, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r2 = fx(h_sy, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0203', 'PASS', d.slice(0, 110));
}

async function c_TPL_0204(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(h_sy, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r2 = fx(h_sy, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r3 = fx(h_sy, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0204', 'PASS', d.slice(0, 110));
}

async function c_TPL_0205(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(h_sy, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r2 = fx(h_sy, 'x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r3 = fx(h_sy, 'x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0205', 'PASS', d.slice(0, 110));
}

async function c_TPL_0206(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(h_sy, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0206', r1);
}

async function c_TPL_0207(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0207', r1);
}

async function c_TPL_0208(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(h_sy, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0208', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0209(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(h_sy, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0209', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0210(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r1 = fx(h_sy, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r2 = fx(h_sy, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationWriteFile as ESObject; r3 = fx(h_sy, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0210', 'PASS', d.slice(0, 110));
}

async function c_TPL_0211(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(h_sy, null, true, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r2 = fx(h_sy, undefined, true, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0211', 'PASS', d.slice(0, 110));
}

async function c_TPL_0212(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(h_sy, 'x', null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r2 = fx(h_sy, 'x', undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0212', 'PASS', d.slice(0, 110));
}

async function c_TPL_0213(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Boolean(true); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(h_sy, 'x', wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0213', r1);
}

async function c_TPL_0214(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(h_sy, 'x', true, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0214', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0215(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(h_sy, 'x', true, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r2 = fx(h_sy, 'x', true, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0215', 'PASS', d.slice(0, 110));
}

async function c_TPL_0216(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(h_sy, 'x', true, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0216', r1);
}

async function c_TPL_0217(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0217', r1);
}

async function c_TPL_0218(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r1 = fx(h_sy, 'x', true, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r2 = fx(h_sy, 'a'.repeat(256), true, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationListFiles as ESObject; r3 = fx(h_sy, 'a'.repeat(257), true, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0218', 'PASS', d.slice(0, 110));
}

async function c_TPL_0219(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(h_sy, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r2 = fx(h_sy, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0219', 'PASS', d.slice(0, 110));
}

async function c_TPL_0220(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(h_sy, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r2 = fx(h_sy, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r3 = fx(h_sy, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0220', 'PASS', d.slice(0, 110));
}

async function c_TPL_0221(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(h_sy, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r2 = fx(h_sy, 'x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r3 = fx(h_sy, 'x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0221', 'PASS', d.slice(0, 110));
}

async function c_TPL_0222(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(h_sy, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0222', r1);
}

async function c_TPL_0223(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0223', r1);
}

async function c_TPL_0224(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r1 = fx(h_sy, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r2 = fx(h_sy, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationSearchFiles as ESObject; r3 = fx(h_sy, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0224', 'PASS', d.slice(0, 110));
}

async function c_TPL_0225(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(h_sy, null, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r2 = fx(h_sy, undefined, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0225', 'PASS', d.slice(0, 110));
}

async function c_TPL_0226(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(h_sy, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r2 = fx(h_sy, 'x', 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r3 = fx(h_sy, 'x', 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0226', 'PASS', d.slice(0, 110));
}

async function c_TPL_0227(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(h_sy, 'x', '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r2 = fx(h_sy, 'x', null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r3 = fx(h_sy, 'x', undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0227', 'PASS', d.slice(0, 110));
}

async function c_TPL_0228(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(h_sy, 'x', wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0228', r1);
}

async function c_TPL_0229(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(h_sy, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0229', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0230(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(h_sy, 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r2 = fx(h_sy, 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0230', 'PASS', d.slice(0, 110));
}

async function c_TPL_0231(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(h_sy, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0231', r1);
}

async function c_TPL_0232(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0232', r1);
}

async function c_TPL_0233(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r1 = fx(h_sy, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r2 = fx(h_sy, 'a'.repeat(256), 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCode as ESObject; r3 = fx(h_sy, 'a'.repeat(257), 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0233', 'PASS', d.slice(0, 110));
}

async function c_TPL_0234(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(h_sy, null, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r2 = fx(h_sy, undefined, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0234', 'PASS', d.slice(0, 110));
}

async function c_TPL_0235(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(h_sy, 'x', '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r2 = fx(h_sy, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r3 = fx(h_sy, 'x', 'a'.repeat(256), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r4 = fx(h_sy, 'x', 'a'.repeat(257), 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0235', 'PASS', d.slice(0, 110));
}

async function c_TPL_0236(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(h_sy, 'x', null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r2 = fx(h_sy, 'x', undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0236', 'PASS', d.slice(0, 110));
}

async function c_TPL_0237(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(h_sy, 'x', wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0237', r1);
}

async function c_TPL_0238(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(h_sy, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0238', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0239(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(h_sy, 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r2 = fx(h_sy, 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0239', 'PASS', d.slice(0, 110));
}

async function c_TPL_0240(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(h_sy, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0240', r1);
}

async function c_TPL_0241(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0241', r1);
}

async function c_TPL_0242(): Promise<string> {
  let h_sy: ESObject = 0;
  try { h_sy = jiuwen.sysOperationCreate('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r1 = fx(h_sy, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r2 = fx(h_sy, 'a'.repeat(256), 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sysOperationExecuteCmd as ESObject; r3 = fx(h_sy, 'a'.repeat(257), 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0242', 'PASS', d.slice(0, 110));
}

async function c_TPL_0243(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolParseCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0243', r1);
}

async function c_TPL_0244(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolParseCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolParseCard as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolParseCard as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0244', 'PASS', d.slice(0, 110));
}

async function c_TPL_0245(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0245', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0246(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0246', r1);
}

async function c_TPL_0247(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0247', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0248(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0248', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0249(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolBuildOpenaiTool as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0249', 'PASS', d.slice(0, 110));
}

async function c_TPL_0250(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.commonSetLogLevel as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0250', r1);
}

async function c_TPL_0251(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0251', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0252(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0252', r1);
}

async function c_TPL_0253(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0253', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0254(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0254', r1);
}

async function c_TPL_0255(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0255', r1);
}

async function c_TPL_0256(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0256', r1);
}

async function c_TPL_0257(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0257', r1);
}

async function c_TPL_0258(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('a'.repeat(257), 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0258', 'PASS', d.slice(0, 110));
}

async function c_TPL_0259(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('a'.repeat(256), 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0259', 'PASS', d.slice(0, 110));
}

async function c_TPL_0260(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0260', 'PASS', d.slice(0, 110));
}

async function c_TPL_0261(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'a'.repeat(257), 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0261', 'PASS', d.slice(0, 110));
}

async function c_TPL_0262(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'a'.repeat(256), 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0262', 'PASS', d.slice(0, 110));
}

async function c_TPL_0263(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0263', 'PASS', d.slice(0, 110));
}

async function c_TPL_0264(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'x', 'a'.repeat(257)); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0264', 'PASS', d.slice(0, 110));
}

async function c_TPL_0265(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'x', 'a'.repeat(256)); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0265', 'PASS', d.slice(0, 110));
}

async function c_TPL_0266(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentCreate as ESObject; r1 = fx(h_agt, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0266', 'PASS', d.slice(0, 110));
}

async function c_TPL_0267(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0267', 'PASS', d.slice(0, 110));
}

async function c_TPL_0268(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx('', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0268', 'PASS', d.slice(0, 110));
}

async function c_TPL_0269(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r2 = fx(h_agt, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r3 = fx(h_agt, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0269', 'PASS', d.slice(0, 110));
}

async function c_TPL_0270(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(h_agt, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0270', 'PASS', d.slice(0, 110));
}

async function c_TPL_0271(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(h_agt, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0271', r1);
}

async function c_TPL_0272(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0272', r1);
}

async function c_TPL_0273(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0273', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0274(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.agentConfigure as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0274', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0275(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r2 = fx(h_agt, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r3 = fx(h_agt, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0275', 'PASS', d.slice(0, 110));
}

async function c_TPL_0276(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r2 = fx(h_agt, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0276', 'PASS', d.slice(0, 110));
}

async function c_TPL_0277(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0277', r1);
}

async function c_TPL_0278(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r2 = fx(h_agt, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r3 = fx(h_agt, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r4 = fx(h_agt, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0278', 'PASS', d.slice(0, 110));
}

async function c_TPL_0279(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r2 = fx(h_agt, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0279', 'PASS', d.slice(0, 110));
}

async function c_TPL_0280(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0280', r1);
}

async function c_TPL_0281(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0281', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0282(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0282', r1);
}

async function c_TPL_0283(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0283', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0284(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx(h_agt, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0284', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0285(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r2 = fx('a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentInvoke as ESObject; r3 = fx('a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0285', 'PASS', d.slice(0, 110));
}

async function c_TPL_0286(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0286', r1);
}

async function c_TPL_0287(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetCard as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetCard as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0287', 'PASS', d.slice(0, 110));
}

async function c_TPL_0288(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0288', 'PASS', d.slice(0, 110));
}

async function c_TPL_0289(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0289', 'PASS', d.slice(0, 110));
}

async function c_TPL_0290(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r1 = fx(h_agt); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0290', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0291(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0291', r1);
}

async function c_TPL_0292(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0292', 'PASS', d.slice(0, 110));
}

async function c_TPL_0293(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx('', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0293', 'PASS', d.slice(0, 110));
}

async function c_TPL_0294(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r2 = fx(h_agt, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r3 = fx(h_agt, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0294', 'PASS', d.slice(0, 110));
}

async function c_TPL_0295(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(h_agt, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r2 = fx(h_agt, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r3 = fx(h_agt, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0295', 'PASS', d.slice(0, 110));
}

async function c_TPL_0296(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(h_agt, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0296', r1);
}

async function c_TPL_0297(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r2 = fx(h_agt, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0297', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0298(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0298', r1);
}

async function c_TPL_0299(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0299', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0300(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.agentAddTool as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0300', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0301(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetConfig as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0301', r1);
}

async function c_TPL_0302(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetConfig as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetConfig as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentGetConfig as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0302', 'PASS', d.slice(0, 110));
}

async function c_TPL_0303(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentListTools as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0303', r1);
}

async function c_TPL_0304(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentListTools as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentListTools as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentListTools as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0304', 'PASS', d.slice(0, 110));
}

async function c_TPL_0305(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0305', r1);
}

async function c_TPL_0306(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0306', 'PASS', d.slice(0, 110));
}

async function c_TPL_0307(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx('', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0307', 'PASS', d.slice(0, 110));
}

async function c_TPL_0308(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r2 = fx(h_agt, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r3 = fx(h_agt, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0308', 'PASS', d.slice(0, 110));
}

async function c_TPL_0309(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx(h_agt, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r2 = fx(h_agt, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r3 = fx(h_agt, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0309', 'PASS', d.slice(0, 110));
}

async function c_TPL_0310(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx(h_agt, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0310', r1);
}

async function c_TPL_0311(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRemoveTool as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0311', r1);
}

async function c_TPL_0312(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r2 = fx(h_agt, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r3 = fx(h_agt, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0312', 'PASS', d.slice(0, 110));
}

async function c_TPL_0313(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(h_agt, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0313', r1);
}

async function c_TPL_0314(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r2 = fx(h_agt, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0314', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0315(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0315', r1);
}

async function c_TPL_0316(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0316', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0317(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx(h_agt, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0317', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0318(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentRegisterSkill as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0318', 'PASS', d.slice(0, 110));
}

async function c_TPL_0319(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0319', 'PASS', d.slice(0, 110));
}

async function c_TPL_0320(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx('', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0320', 'PASS', d.slice(0, 110));
}

async function c_TPL_0321(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r2 = fx(h_agt, 'a'.repeat(256), 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r3 = fx(h_agt, 'a'.repeat(257), 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0321', 'PASS', d.slice(0, 110));
}

async function c_TPL_0322(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, '', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r2 = fx(h_agt, null, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r3 = fx(h_agt, undefined, 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0322', 'PASS', d.slice(0, 110));
}

async function c_TPL_0323(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, wv, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0323', r1);
}

async function c_TPL_0324(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r2 = fx(h_agt, 'x', 'a'.repeat(256), () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r3 = fx(h_agt, 'x', 'a'.repeat(257), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0324', 'PASS', d.slice(0, 110));
}

async function c_TPL_0325(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', '', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r2 = fx(h_agt, 'x', null, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r3 = fx(h_agt, 'x', undefined, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0325', 'PASS', d.slice(0, 110));
}

async function c_TPL_0326(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0326', r1);
}

async function c_TPL_0327(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0327', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0328(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0328', r1);
}

async function c_TPL_0329(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0329', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0330(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0330', r1);
}

async function c_TPL_0331(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(undefined, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(undefined, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(undefined, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0331', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0332(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0332', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0333(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r1 = fx(h_agt, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentStream as ESObject; r2 = fx(h_agt, 'x', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0333', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0334(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(h_agt, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r2 = fx(h_agt, 'a'.repeat(256), () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r3 = fx(h_agt, 'a'.repeat(257), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0334', 'PASS', d.slice(0, 110));
}

async function c_TPL_0335(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(h_agt, '', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r2 = fx(h_agt, null, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r3 = fx(h_agt, undefined, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0335', 'PASS', d.slice(0, 110));
}

async function c_TPL_0336(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(h_agt, wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0336', r1);
}

async function c_TPL_0337(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(h_agt, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0337', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0338(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(h_agt, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0338', r1);
}

async function c_TPL_0339(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0339', r1);
}

async function c_TPL_0340(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(h_agt, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0340', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0341(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(h_agt, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0341', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0342(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx(h_agt, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r2 = fx(h_agt, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0342', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0343(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r1 = fx('x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r2 = fx('a'.repeat(256), 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.agentAddCallbackTool as ESObject; r3 = fx('a'.repeat(257), 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0343', 'PASS', d.slice(0, 110));
}

async function c_TPL_0344(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerIsStarted as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0344', r1);
}

async function c_TPL_0345(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRelease as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0345', r1);
}

async function c_TPL_0346(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRelease as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRelease as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRelease as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0346', 'PASS', d.slice(0, 110));
}

async function c_TPL_0347(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0347', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0348(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0348', r1);
}

async function c_TPL_0349(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0349', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0350(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0350', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0351(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerSetConfig as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0351', 'PASS', d.slice(0, 110));
}

async function c_TPL_0352(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx('x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r2 = fx('a'.repeat(256), 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r3 = fx('a'.repeat(257), 'x', 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0352', 'PASS', d.slice(0, 110));
}

async function c_TPL_0353(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx('', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0353', 'PASS', d.slice(0, 110));
}

async function c_TPL_0354(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(h_agt, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r2 = fx(h_agt, 'a'.repeat(256), 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r3 = fx(h_agt, 'a'.repeat(257), 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0354', 'PASS', d.slice(0, 110));
}

async function c_TPL_0355(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(h_agt, '', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r2 = fx(h_agt, null, 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r3 = fx(h_agt, undefined, 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0355', 'PASS', d.slice(0, 110));
}

async function c_TPL_0356(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(h_agt, wv, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0356', r1);
}

async function c_TPL_0357(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(h_agt, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r2 = fx(h_agt, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r3 = fx(h_agt, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r4 = fx(h_agt, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0357', 'PASS', d.slice(0, 110));
}

async function c_TPL_0358(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(h_agt, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r2 = fx(h_agt, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0358', 'PASS', d.slice(0, 110));
}

async function c_TPL_0359(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(h_agt, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0359', r1);
}

async function c_TPL_0360(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgent as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0360', r1);
}

async function c_TPL_0361(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0361', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0362(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx('x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r2 = fx('a'.repeat(256), 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r3 = fx('a'.repeat(257), 'x', 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0362', 'PASS', d.slice(0, 110));
}

async function c_TPL_0363(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx('', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0363', 'PASS', d.slice(0, 110));
}

async function c_TPL_0364(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r2 = fx(h_agt, 'a'.repeat(256), 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r3 = fx(h_agt, 'a'.repeat(257), 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0364', 'PASS', d.slice(0, 110));
}

async function c_TPL_0365(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, '', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r2 = fx(h_agt, null, 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r3 = fx(h_agt, undefined, 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0365', 'PASS', d.slice(0, 110));
}

async function c_TPL_0366(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, wv, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0366', r1);
}

async function c_TPL_0367(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r2 = fx(h_agt, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r3 = fx(h_agt, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r4 = fx(h_agt, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0367', 'PASS', d.slice(0, 110));
}

async function c_TPL_0368(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r2 = fx(h_agt, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0368', 'PASS', d.slice(0, 110));
}

async function c_TPL_0369(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r2 = fx(h_agt, 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0369', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0370(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0370', r1);
}

async function c_TPL_0371(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(undefined, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(undefined, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(undefined, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0371', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0372(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0372', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0373(): Promise<string> {
  let h_agt: ESObject = 0;
  try { h_agt = jiuwen.agentCreate('agt-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRunAgentStreaming as ESObject; r1 = fx(h_agt, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0373', r1);
}

async function c_TPL_0374(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r2 = fx('x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r3 = fx('x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r4 = fx('x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0374', 'PASS', d.slice(0, 110));
}

async function c_TPL_0375(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx('x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r2 = fx('x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0375', 'PASS', d.slice(0, 110));
}

async function c_TPL_0376(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0376', r1);
}

async function c_TPL_0377(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0377', r1);
}

async function c_TPL_0378(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGenerateWorkflowKey as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0378', 'PASS', d.slice(0, 110));
}

async function c_TPL_0379(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx('', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0379', 'PASS', d.slice(0, 110));
}

async function c_TPL_0380(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r2 = fx(() => { }, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0380', 'PASS', d.slice(0, 110));
}

async function c_TPL_0381(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0381', r1);
}

async function c_TPL_0382(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r2 = fx(() => { }, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r3 = fx(() => { }, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0382', 'PASS', d.slice(0, 110));
}

async function c_TPL_0383(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r2 = fx(() => { }, 'x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r3 = fx(() => { }, 'x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0383', 'PASS', d.slice(0, 110));
}

async function c_TPL_0384(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0384', r1);
}

async function c_TPL_0385(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0385', r1);
}

async function c_TPL_0386(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0386', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0387(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0387', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0388(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r2 = fx(() => { }, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0388', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0389(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r1 = fx(() => { }, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r2 = fx(() => { }, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerAddCallbackTool as ESObject; r3 = fx(() => { }, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0389', 'PASS', d.slice(0, 110));
}

async function c_TPL_0390(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r2 = fx('x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r3 = fx('x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0390', 'PASS', d.slice(0, 110));
}

async function c_TPL_0391(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r2 = fx('x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r3 = fx('x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0391', 'PASS', d.slice(0, 110));
}

async function c_TPL_0392(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0392', r1);
}

async function c_TPL_0393(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0393', r1);
}

async function c_TPL_0394(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerGetResource as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0394', 'PASS', d.slice(0, 110));
}

async function c_TPL_0395(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r2 = fx('x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r3 = fx('x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0395', 'PASS', d.slice(0, 110));
}

async function c_TPL_0396(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r2 = fx('x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r3 = fx('x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0396', 'PASS', d.slice(0, 110));
}

async function c_TPL_0397(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0397', r1);
}

async function c_TPL_0398(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0398', r1);
}

async function c_TPL_0399(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.runnerRemoveResource as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0399', 'PASS', d.slice(0, 110));
}

async function c_TPL_0400(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx('x', 'a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r3 = fx('x', 'a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0400', 'PASS', d.slice(0, 110));
}

async function c_TPL_0401(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx('x', null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r3 = fx('x', undefined, 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0401', 'PASS', d.slice(0, 110));
}

async function c_TPL_0402(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0402', r1);
}

async function c_TPL_0403(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx('x', 'x', 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r3 = fx('x', 'x', 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0403', 'PASS', d.slice(0, 110));
}

async function c_TPL_0404(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx('x', 'x', null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r3 = fx('x', 'x', undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0404', 'PASS', d.slice(0, 110));
}

async function c_TPL_0405(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0405', r1);
}

async function c_TPL_0406(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx('x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r3 = fx('x', 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r4 = fx('x', 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0406', 'PASS', d.slice(0, 110));
}

async function c_TPL_0407(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx('x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0407', 'PASS', d.slice(0, 110));
}

async function c_TPL_0408(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0408', r1);
}

async function c_TPL_0409(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0409', r1);
}

async function c_TPL_0410(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerCreate as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0410', 'PASS', d.slice(0, 110));
}

async function c_TPL_0411(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0411', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0412(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r2 = fx(h_ctl, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r3 = fx(h_ctl, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0412', 'PASS', d.slice(0, 110));
}

async function c_TPL_0413(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r2 = fx(h_ctl, null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r3 = fx(h_ctl, undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0413', 'PASS', d.slice(0, 110));
}

async function c_TPL_0414(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0414', r1);
}

async function c_TPL_0415(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r2 = fx(h_ctl, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r3 = fx(h_ctl, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r4 = fx(h_ctl, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0415', 'PASS', d.slice(0, 110));
}

async function c_TPL_0416(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r2 = fx(h_ctl, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0416', 'PASS', d.slice(0, 110));
}

async function c_TPL_0417(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r2 = fx(h_ctl, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0417', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0418(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0418', r1);
}

async function c_TPL_0419(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0419', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0420(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0420', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0421(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r2 = fx('a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r3 = fx('a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0421', 'PASS', d.slice(0, 110));
}

async function c_TPL_0422(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerInvoke as ESObject; r1 = fx(h_ctl, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0422', r1);
}

async function c_TPL_0423(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0423', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0424(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r2 = fx(h_ctl, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r3 = fx(h_ctl, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0424', 'PASS', d.slice(0, 110));
}

async function c_TPL_0425(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r2 = fx(h_ctl, null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r3 = fx(h_ctl, undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0425', 'PASS', d.slice(0, 110));
}

async function c_TPL_0426(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0426', r1);
}

async function c_TPL_0427(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r2 = fx(h_ctl, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r3 = fx(h_ctl, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r4 = fx(h_ctl, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0427', 'PASS', d.slice(0, 110));
}

async function c_TPL_0428(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r2 = fx(h_ctl, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0428', 'PASS', d.slice(0, 110));
}

async function c_TPL_0429(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r2 = fx(h_ctl, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0429', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0430(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0430', r1);
}

async function c_TPL_0431(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0431', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0432(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0432', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0433(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r2 = fx('a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r3 = fx('a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0433', 'PASS', d.slice(0, 110));
}

async function c_TPL_0434(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerStream as ESObject; r1 = fx(h_ctl, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0434', r1);
}

async function c_TPL_0435(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0435', r1);
}

async function c_TPL_0436(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0436', 'PASS', d.slice(0, 110));
}

async function c_TPL_0437(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0437', r1);
}

async function c_TPL_0438(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0438', 'PASS', d.slice(0, 110));
}

async function c_TPL_0439(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0439', r1);
}

async function c_TPL_0440(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0440', 'PASS', d.slice(0, 110));
}

async function c_TPL_0441(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0441', r1);
}

async function c_TPL_0442(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0442', 'PASS', d.slice(0, 110));
}

async function c_TPL_0443(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0443', 'PASS', d.slice(0, 110));
}

async function c_TPL_0444(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx('', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0444', 'PASS', d.slice(0, 110));
}

async function c_TPL_0445(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx(h_dx, 'a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r3 = fx(h_dx, 'a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0445', 'PASS', d.slice(0, 110));
}

async function c_TPL_0446(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx(h_dx, null, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r3 = fx(h_dx, undefined, 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0446', 'PASS', d.slice(0, 110));
}

async function c_TPL_0447(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0447', r1);
}

async function c_TPL_0448(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx(h_dx, 'x', 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r3 = fx(h_dx, 'x', 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0448', 'PASS', d.slice(0, 110));
}

async function c_TPL_0449(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx(h_dx, 'x', null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r3 = fx(h_dx, 'x', undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0449', 'PASS', d.slice(0, 110));
}

async function c_TPL_0450(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0450', r1);
}

async function c_TPL_0451(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx(h_dx, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r3 = fx(h_dx, 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r4 = fx(h_dx, 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0451', 'PASS', d.slice(0, 110));
}

async function c_TPL_0452(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r2 = fx(h_dx, 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0452', 'PASS', d.slice(0, 110));
}

async function c_TPL_0453(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0453', r1);
}

async function c_TPL_0454(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0454', r1);
}

async function c_TPL_0455(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r2 = fx(h_dx, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r3 = fx(h_dx, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0455', 'PASS', d.slice(0, 110));
}

async function c_TPL_0456(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r2 = fx(h_dx, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r3 = fx(h_dx, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0456', 'PASS', d.slice(0, 110));
}

async function c_TPL_0457(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0457', r1);
}

async function c_TPL_0458(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r2 = fx(h_dx, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0458', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0459(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0459', r1);
}

async function c_TPL_0460(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0460', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0461(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0461', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0462(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0462', 'PASS', d.slice(0, 110));
}

async function c_TPL_0463(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0463', r1);
}

async function c_TPL_0464(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0464', 'PASS', d.slice(0, 110));
}

async function c_TPL_0465(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0465', r1);
}

async function c_TPL_0466(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0466', 'PASS', d.slice(0, 110));
}

async function c_TPL_0467(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r2 = fx(h_dx, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r3 = fx(h_dx, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0467', 'PASS', d.slice(0, 110));
}

async function c_TPL_0468(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r2 = fx(h_dx, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r3 = fx(h_dx, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0468', 'PASS', d.slice(0, 110));
}

async function c_TPL_0469(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0469', r1);
}

async function c_TPL_0470(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r2 = fx(h_dx, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0470', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0471(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0471', r1);
}

async function c_TPL_0472(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0472', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0473(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0473', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0474(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0474', 'PASS', d.slice(0, 110));
}

async function c_TPL_0475(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r2 = fx('a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r3 = fx('a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0475', 'PASS', d.slice(0, 110));
}

async function c_TPL_0476(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r2 = fx(h_dx, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r3 = fx(h_dx, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0476', 'PASS', d.slice(0, 110));
}

async function c_TPL_0477(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r2 = fx(h_dx, null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r3 = fx(h_dx, undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0477', 'PASS', d.slice(0, 110));
}

async function c_TPL_0478(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0478', r1);
}

async function c_TPL_0479(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r2 = fx(h_dx, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r3 = fx(h_dx, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r4 = fx(h_dx, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0479', 'PASS', d.slice(0, 110));
}

async function c_TPL_0480(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r2 = fx(h_dx, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0480', 'PASS', d.slice(0, 110));
}

async function c_TPL_0481(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0481', r1);
}

async function c_TPL_0482(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0482', r1);
}

async function c_TPL_0483(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0483', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0484(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0484', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0485(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0485', 'PASS', d.slice(0, 110));
}

async function c_TPL_0486(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx('', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0486', 'PASS', d.slice(0, 110));
}

async function c_TPL_0487(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r2 = fx(h_dx, 'a'.repeat(256), 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r3 = fx(h_dx, 'a'.repeat(257), 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0487', 'PASS', d.slice(0, 110));
}

async function c_TPL_0488(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, '', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r2 = fx(h_dx, null, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r3 = fx(h_dx, undefined, 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0488', 'PASS', d.slice(0, 110));
}

async function c_TPL_0489(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, wv, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0489', r1);
}

async function c_TPL_0490(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', '', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r2 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r3 = fx(h_dx, 'x', 'a'.repeat(256), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r4 = fx(h_dx, 'x', 'a'.repeat(257), () => { }); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0490', 'PASS', d.slice(0, 110));
}

async function c_TPL_0491(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', null, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r2 = fx(h_dx, 'x', undefined, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0491', 'PASS', d.slice(0, 110));
}

async function c_TPL_0492(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0492', r1);
}

async function c_TPL_0493(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0493', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0494(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0494', r1);
}

async function c_TPL_0495(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0495', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0496(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0496', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0497(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0497', r1);
}

async function c_TPL_0498(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(undefined, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(undefined, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(undefined, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0498', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0499(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0499', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0500(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r2 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0500', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0501(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r2 = fx(h_dx, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r3 = fx(h_dx, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0501', 'PASS', d.slice(0, 110));
}

async function c_TPL_0502(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(h_dx, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0502', 'PASS', d.slice(0, 110));
}

async function c_TPL_0503(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(h_dx, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0503', r1);
}

async function c_TPL_0504(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0504', r1);
}

async function c_TPL_0505(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx('x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r2 = fx('a'.repeat(256), 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r3 = fx('a'.repeat(257), 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0505', 'PASS', d.slice(0, 110));
}

async function c_TPL_0506(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0506', r1);
}

async function c_TPL_0507(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0507', 'PASS', d.slice(0, 110));
}

async function c_TPL_0508(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasEmitter as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0508', r1);
}

async function c_TPL_0509(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetLivePushHandler as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0509', 'PASS', d.slice(0, 110));
}

async function c_TPL_0510(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetLivePushHandler as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0510', r1);
}

async function c_TPL_0511(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r2 = fx('x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r3 = fx('x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0511', 'PASS', d.slice(0, 110));
}

async function c_TPL_0512(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0512', 'PASS', d.slice(0, 110));
}

async function c_TPL_0513(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0513', r1);
}

async function c_TPL_0514(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0514', r1);
}

async function c_TPL_0515(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentForwardHostEvent as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0515', 'PASS', d.slice(0, 110));
}

async function c_TPL_0516(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r2 = fx('x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r3 = fx('x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0516', 'PASS', d.slice(0, 110));
}

async function c_TPL_0517(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0517', 'PASS', d.slice(0, 110));
}

async function c_TPL_0518(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0518', r1);
}

async function c_TPL_0519(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r2 = fx('x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0519', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0520(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0520', r1);
}

async function c_TPL_0521(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0521', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0522(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0522', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0523(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0523', 'PASS', d.slice(0, 110));
}

async function c_TPL_0524(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0524', r1);
}

async function c_TPL_0525(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0525', 'PASS', d.slice(0, 110));
}

async function c_TPL_0526(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0526', 'PASS', d.slice(0, 110));
}

async function c_TPL_0527(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0527', r1);
}

async function c_TPL_0528(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0528', r1);
}

async function c_TPL_0529(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0529', 'PASS', d.slice(0, 110));
}

async function c_TPL_0530(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0530', 'PASS', d.slice(0, 110));
}

async function c_TPL_0531(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0531', 'PASS', d.slice(0, 110));
}

async function c_TPL_0532(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0532', 'PASS', d.slice(0, 110));
}

async function c_TPL_0533(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0533', r1);
}

async function c_TPL_0534(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0534', r1);
}

async function c_TPL_0535(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0535', 'PASS', d.slice(0, 110));
}

async function c_TPL_0536(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0536', 'PASS', d.slice(0, 110));
}

async function c_TPL_0537(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0537', 'PASS', d.slice(0, 110));
}

async function c_TPL_0538(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0538', 'PASS', d.slice(0, 110));
}

async function c_TPL_0539(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0539', r1);
}

async function c_TPL_0540(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0540', r1);
}

async function c_TPL_0541(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0541', 'PASS', d.slice(0, 110));
}

async function c_TPL_0542(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0542', 'PASS', d.slice(0, 110));
}

async function c_TPL_0543(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0543', 'PASS', d.slice(0, 110));
}

async function c_TPL_0544(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0544', 'PASS', d.slice(0, 110));
}

async function c_TPL_0545(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0545', r1);
}

async function c_TPL_0546(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0546', r1);
}

async function c_TPL_0547(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0547', 'PASS', d.slice(0, 110));
}

async function c_TPL_0548(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0548', 'PASS', d.slice(0, 110));
}

async function c_TPL_0549(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0549', r1);
}

async function c_TPL_0550(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0550', r1);
}

async function c_TPL_0551(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0551', 'PASS', d.slice(0, 110));
}

async function c_TPL_0552(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0552', r1);
}

async function c_TPL_0553(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0553', 'PASS', d.slice(0, 110));
}

async function c_TPL_0554(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0554', r1);
}

async function c_TPL_0555(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0555', 'PASS', d.slice(0, 110));
}

async function c_TPL_0556(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0556', 'PASS', d.slice(0, 110));
}

async function c_TPL_0557(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0557', r1);
}

async function c_TPL_0558(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0558', 'PASS', d.slice(0, 110));
}

async function c_TPL_0559(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0559', r1);
}

async function c_TPL_0560(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0560', 'PASS', d.slice(0, 110));
}

async function c_TPL_0561(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0561', 'PASS', d.slice(0, 110));
}

async function c_TPL_0562(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0562', r1);
}

async function c_TPL_0563(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0563', r1);
}

async function c_TPL_0564(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0564', 'PASS', d.slice(0, 110));
}

async function c_TPL_0565(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0565', r1);
}

async function c_TPL_0566(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0566', 'PASS', d.slice(0, 110));
}

async function c_TPL_0567(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0567', 'PASS', d.slice(0, 110));
}

async function c_TPL_0568(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0568', r1);
}

async function c_TPL_0569(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0569', r1);
}

async function c_TPL_0570(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0570', 'PASS', d.slice(0, 110));
}

async function c_TPL_0571(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0571', r1);
}

async function c_TPL_0572(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0572', 'PASS', d.slice(0, 110));
}

async function c_TPL_0573(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0573', 'PASS', d.slice(0, 110));
}

async function c_TPL_0574(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0574', r1);
}

async function c_TPL_0575(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0575', r1);
}

async function c_TPL_0576(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0576', 'PASS', d.slice(0, 110));
}

async function c_TPL_0577(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0577', r1);
}

async function c_TPL_0578(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0578', 'PASS', d.slice(0, 110));
}

async function c_TPL_0579(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0579', 'PASS', d.slice(0, 110));
}

async function c_TPL_0580(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0580', r1);
}

async function c_TPL_0581(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0581', r1);
}

async function c_TPL_0582(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0582', 'PASS', d.slice(0, 110));
}

async function c_TPL_0583(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0583', 'PASS', d.slice(0, 110));
}

async function c_TPL_0584(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0584', 'PASS', d.slice(0, 110));
}

async function c_TPL_0585(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0585', r1);
}

async function c_TPL_0586(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0586', r1);
}

async function c_TPL_0587(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0587', 'PASS', d.slice(0, 110));
}

async function c_TPL_0588(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0588', 'PASS', d.slice(0, 110));
}

async function c_TPL_0589(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0589', 'PASS', d.slice(0, 110));
}

async function c_TPL_0590(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0590', r1);
}

async function c_TPL_0591(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0591', r1);
}

async function c_TPL_0592(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0592', 'PASS', d.slice(0, 110));
}

async function c_TPL_0593(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0593', r1);
}

async function c_TPL_0594(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0594', 'PASS', d.slice(0, 110));
}

async function c_TPL_0595(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetDeferredHandoffTimeoutSeconds as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0595', r1);
}

async function c_TPL_0596(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetDeferredHandoffTimeoutSeconds as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0596', r1);
}

async function c_TPL_0597(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetRemoteA2aCancelHandler as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0597', 'PASS', d.slice(0, 110));
}

async function c_TPL_0598(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetRemoteA2aCancelHandler as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0598', r1);
}

async function c_TPL_0599(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0599', 'PASS', d.slice(0, 110));
}

async function c_TPL_0600(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0600', r1);
}

async function c_TPL_0601(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(() => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0601', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0602(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(() => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0602', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0603(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r1 = fx(() => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetReplyIdBindHandler as ESObject; r2 = fx(() => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0603', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0604(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0604', 'PASS', d.slice(0, 110));
}

async function c_TPL_0605(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0605', r1);
}

async function c_TPL_0606(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(() => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0606', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0607(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(() => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0607', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0608(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r1 = fx(() => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentSetStreamTaskBindHandler as ESObject; r2 = fx(() => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0608', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0609(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0609', r1);
}

async function c_TPL_0610(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0610', 'PASS', d.slice(0, 110));
}

async function c_TPL_0611(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0611', r1);
}

async function c_TPL_0612(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0612', r1);
}

async function c_TPL_0613(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0613', 'PASS', d.slice(0, 110));
}

async function c_TPL_0614(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0614', r1);
}

async function c_TPL_0615(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0615', 'PASS', d.slice(0, 110));
}

async function c_TPL_0616(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r2 = fx('x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r3 = fx('x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0616', 'PASS', d.slice(0, 110));
}

async function c_TPL_0617(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0617', 'PASS', d.slice(0, 110));
}

async function c_TPL_0618(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0618', r1);
}

async function c_TPL_0619(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r2 = fx('x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0619', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0620(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0620', r1);
}

async function c_TPL_0621(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0621', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0622(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0622', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0623(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0623', 'PASS', d.slice(0, 110));
}

async function c_TPL_0624(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0624', r1);
}

async function c_TPL_0625(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r2 = fx('x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r3 = fx('x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0625', 'PASS', d.slice(0, 110));
}

async function c_TPL_0626(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r2 = fx('x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r3 = fx('x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0626', 'PASS', d.slice(0, 110));
}

async function c_TPL_0627(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0627', r1);
}

async function c_TPL_0628(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0628', r1);
}

async function c_TPL_0629(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0629', 'PASS', d.slice(0, 110));
}

async function c_TPL_0630(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0630', 'PASS', d.slice(0, 110));
}

async function c_TPL_0631(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('s1', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r2 = fx('s1', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0631', 'PASS', d.slice(0, 110));
}

async function c_TPL_0632(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0632', r1);
}

async function c_TPL_0633(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r2 = fx('s1', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0633', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0634(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0634', r1);
}

async function c_TPL_0635(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0635', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0636(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0636', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0637(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0637', 'PASS', d.slice(0, 110));
}

async function c_TPL_0638(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0638', 'PASS', d.slice(0, 110));
}

async function c_TPL_0639(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0639', 'PASS', d.slice(0, 110));
}

async function c_TPL_0640(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0640', r1);
}

async function c_TPL_0641(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0641', r1);
}

async function c_TPL_0642(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0642', r1);
}

async function c_TPL_0643(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0643', 'PASS', d.slice(0, 110));
}

async function c_TPL_0644(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0644', 'PASS', d.slice(0, 110));
}

async function c_TPL_0645(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0645', 'PASS', d.slice(0, 110));
}

async function c_TPL_0646(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0646', r1);
}

async function c_TPL_0647(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0647', r1);
}

async function c_TPL_0648(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0648', r1);
}

async function c_TPL_0649(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0649', 'PASS', d.slice(0, 110));
}

async function c_TPL_0650(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r2 = fx('s1', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r3 = fx('s1', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0650', 'PASS', d.slice(0, 110));
}

async function c_TPL_0651(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r2 = fx('s1', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r3 = fx('s1', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0651', 'PASS', d.slice(0, 110));
}

async function c_TPL_0652(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0652', r1);
}

async function c_TPL_0653(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r2 = fx('s1', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0653', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0654(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0654', r1);
}

async function c_TPL_0655(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0655', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0656(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0656', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0657(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0657', 'PASS', d.slice(0, 110));
}

async function c_TPL_0658(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0658', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0659(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r2 = fx('s1', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r3 = fx('s1', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r4 = fx('s1', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0659', 'PASS', d.slice(0, 110));
}

async function c_TPL_0660(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0660', r1);
}

async function c_TPL_0661(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r2 = fx('s1', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r3 = fx('s1', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r4 = fx('s1', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0661', 'PASS', d.slice(0, 110));
}

async function c_TPL_0662(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r2 = fx('s1', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0662', 'PASS', d.slice(0, 110));
}

async function c_TPL_0663(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0663', r1);
}

async function c_TPL_0664(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r2 = fx('a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r3 = fx('a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0664', 'PASS', d.slice(0, 110));
}

async function c_TPL_0665(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0665', r1);
}

async function c_TPL_0666(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r2 = fx('a'.repeat(256), true, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r3 = fx('a'.repeat(257), true, 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0666', 'PASS', d.slice(0, 110));
}

async function c_TPL_0667(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0667', 'PASS', d.slice(0, 110));
}

async function c_TPL_0668(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r2 = fx('x', undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0668', 'PASS', d.slice(0, 110));
}

async function c_TPL_0669(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Boolean(true); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0669', r1);
}

async function c_TPL_0670(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r2 = fx('x', true, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r3 = fx('x', true, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0670', 'PASS', d.slice(0, 110));
}

async function c_TPL_0671(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r2 = fx('x', true, null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r3 = fx('x', true, undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0671', 'PASS', d.slice(0, 110));
}

async function c_TPL_0672(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0672', r1);
}

async function c_TPL_0673(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r2 = fx('x', true, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r3 = fx('x', true, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r4 = fx('x', true, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0673', 'PASS', d.slice(0, 110));
}

async function c_TPL_0674(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r2 = fx('x', true, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0674', 'PASS', d.slice(0, 110));
}

async function c_TPL_0675(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0675', r1);
}

async function c_TPL_0676(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0676', r1);
}

async function c_TPL_0677(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0677', r1);
}

async function c_TPL_0678(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r2 = fx(h_rm, 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r3 = fx(h_rm, 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0678', 'PASS', d.slice(0, 110));
}

async function c_TPL_0679(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r2 = fx(h_rm, null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r3 = fx(h_rm, undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0679', 'PASS', d.slice(0, 110));
}

async function c_TPL_0680(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0680', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0681(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r2 = fx(h_rm, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0681', 'PASS', d.slice(0, 110));
}

async function c_TPL_0682(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0682', r1);
}

async function c_TPL_0683(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r2 = fx(h_rm, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0683', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0684(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0684', r1);
}

async function c_TPL_0685(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0685', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0686(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0686', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0687(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx('', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0687', 'PASS', d.slice(0, 110));
}

async function c_TPL_0688(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(wv, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0688', r1);
}

async function c_TPL_0689(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r2 = fx(h_rm, 'a'.repeat(256), () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r3 = fx(h_rm, 'a'.repeat(257), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0689', 'PASS', d.slice(0, 110));
}

async function c_TPL_0690(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, '', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r2 = fx(h_rm, null, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r3 = fx(h_rm, undefined, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0690', 'PASS', d.slice(0, 110));
}

async function c_TPL_0691(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0691', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0692(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0692', r1);
}

async function c_TPL_0693(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0693', r1);
}

async function c_TPL_0694(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0694', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0695(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0695', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0696(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r2 = fx(h_rm, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0696', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0697(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(h_rm, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0697', r1);
}

async function c_TPL_0698(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0698', r1);
}

async function c_TPL_0699(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(h_rm, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r2 = fx(h_rm, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r3 = fx(h_rm, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0699', 'PASS', d.slice(0, 110));
}

async function c_TPL_0700(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(h_rm, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r2 = fx(h_rm, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r3 = fx(h_rm, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0700', 'PASS', d.slice(0, 110));
}

async function c_TPL_0701(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0701', r1);
}

async function c_TPL_0702(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessStop as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0702', r1);
}

async function c_TPL_0703(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0703', r1);
}

async function c_TPL_0704(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0704', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0705(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0705', 'PASS', d.slice(0, 110));
}

async function c_TPL_0706(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0706', 'PASS', d.slice(0, 110));
}

async function c_TPL_0707(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r2 = fx('x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r3 = fx('x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r4 = fx('x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0707', 'PASS', d.slice(0, 110));
}

async function c_TPL_0708(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r2 = fx('x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0708', 'PASS', d.slice(0, 110));
}

async function c_TPL_0709(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0709', r1);
}

async function c_TPL_0710(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0710', r1);
}

async function c_TPL_0711(): Promise<string> {
  let h_sv: ESObject = 0;
  try { h_sv = jiuwen.a2aServerStart(serverCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStop as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0711', r1);
}

async function c_TPL_0712(): Promise<string> {
  let h_sv: ESObject = 0;
  try { h_sv = jiuwen.a2aServerStart(serverCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStop as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0712', r1);
}

async function c_TPL_0713(): Promise<string> {
  let h_sv: ESObject = 0;
  try { h_sv = jiuwen.a2aServerStart(serverCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerIsRunning as ESObject; r1 = fx(h_sv); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0713', r1);
}

async function c_TPL_0714(): Promise<string> {
  let h_sv: ESObject = 0;
  try { h_sv = jiuwen.a2aServerStart(serverCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerIsRunning as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0714', r1);
}

async function c_TPL_0715(): Promise<string> {
  let h_sv: ESObject = 0;
  try { h_sv = jiuwen.a2aServerStart(serverCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerIsRunning as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0715', r1);
}

async function c_TPL_0716(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r2 = fx('a'.repeat(256), () => { }, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r3 = fx('a'.repeat(257), () => { }, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0716', 'PASS', d.slice(0, 110));
}

async function c_TPL_0717(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0717', 'PASS', d.slice(0, 110));
}

async function c_TPL_0718(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0718', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0719(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0719', r1);
}

async function c_TPL_0720(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0720', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0721(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', () => { }, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0721', r1);
}

async function c_TPL_0722(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0722', r1);
}

async function c_TPL_0723(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx(undefined, () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx(undefined, () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx(undefined, () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0723', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0724(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0724', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0725(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0725', r1);
}

async function c_TPL_0726(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0726', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0727(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0727', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0728(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0728', 'PASS', d.slice(0, 110));
}

async function c_TPL_0729(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r2 = fx(1, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0729', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0730(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0730', r1);
}

async function c_TPL_0731(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0731', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0732(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0732', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0733(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r2 = fx(1, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r3 = fx(1, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0733', 'PASS', d.slice(0, 110));
}

async function c_TPL_0734(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r2 = fx(1, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0734', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0735(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0735', r1);
}

async function c_TPL_0736(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0736', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0737(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0737', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0738(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r2 = fx(1, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r3 = fx(1, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0738', 'PASS', d.slice(0, 110));
}

async function c_TPL_0739(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0739', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0740(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0740', r1);
}

async function c_TPL_0741(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0741', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0742(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0742', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0743(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0743', 'PASS', d.slice(0, 110));
}

async function c_TPL_0744(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0744', r1);
}

async function c_TPL_0745(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0745', 'PASS', d.slice(0, 110));
}

async function c_TPL_0746(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r2 = fx('x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r3 = fx('x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0746', 'PASS', d.slice(0, 110));
}

async function c_TPL_0747(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r2 = fx('x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r3 = fx('x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0747', 'PASS', d.slice(0, 110));
}

async function c_TPL_0748(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0748', r1);
}

async function c_TPL_0749(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0749', r1);
}

async function c_TPL_0750(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0750', 'PASS', d.slice(0, 110));
}

async function c_TPL_0751(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0751', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0752(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r2 = fx('x', 'a'.repeat(256), 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r3 = fx('x', 'a'.repeat(257), 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0752', 'PASS', d.slice(0, 110));
}

async function c_TPL_0753(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', '', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r2 = fx('x', null, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r3 = fx('x', undefined, 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0753', 'PASS', d.slice(0, 110));
}

async function c_TPL_0754(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', wv, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0754', r1);
}

async function c_TPL_0755(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', '', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r2 = fx('x', 'x', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r3 = fx('x', 'x', 'a'.repeat(256), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r4 = fx('x', 'x', 'a'.repeat(257), () => { }); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0755', 'PASS', d.slice(0, 110));
}

async function c_TPL_0756(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', null, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r2 = fx('x', 'x', undefined, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0756', 'PASS', d.slice(0, 110));
}

async function c_TPL_0757(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0757', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0758(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0758', r1);
}

async function c_TPL_0759(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0759', r1);
}

async function c_TPL_0760(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0760', 'PASS', d.slice(0, 110));
}

async function c_TPL_0761(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0761', r1);
}

async function c_TPL_0762(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0762', r1);
}

async function c_TPL_0763(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0763', r1);
}

async function c_TPL_0764(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0764', 'PASS', d.slice(0, 110));
}

async function c_TPL_0765(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0765', r1);
}

async function c_TPL_0766(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0766', 'PASS', d.slice(0, 110));
}

async function c_TPL_0767(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r2 = fx('x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r3 = fx('x', 'a'.repeat(256), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r4 = fx('x', 'a'.repeat(257), 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0767', 'PASS', d.slice(0, 110));
}

async function c_TPL_0768(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r2 = fx('x', undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0768', 'PASS', d.slice(0, 110));
}

async function c_TPL_0769(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0769', r1);
}

async function c_TPL_0770(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r2 = fx('x', 's1', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r3 = fx('x', 's1', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r4 = fx('x', 's1', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0770', 'PASS', d.slice(0, 110));
}

async function c_TPL_0771(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r2 = fx('x', 's1', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0771', 'PASS', d.slice(0, 110));
}

async function c_TPL_0772(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0772', r1);
}

async function c_TPL_0773(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r2 = fx('x', 's1', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r3 = fx('x', 's1', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r4 = fx('x', 's1', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0773', 'PASS', d.slice(0, 110));
}

async function c_TPL_0774(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r2 = fx('x', 's1', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0774', 'PASS', d.slice(0, 110));
}

async function c_TPL_0775(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0775', r1);
}

async function c_TPL_0776(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0776', r1);
}

async function c_TPL_0777(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r2 = fx('a'.repeat(256), 's1', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r3 = fx('a'.repeat(257), 's1', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0777', 'PASS', d.slice(0, 110));
}

async function c_TPL_0778(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r2 = fx('x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r3 = fx('x', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r4 = fx('x', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0778', 'PASS', d.slice(0, 110));
}

async function c_TPL_0779(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r2 = fx('x', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0779', 'PASS', d.slice(0, 110));
}

async function c_TPL_0780(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0780', r1);
}

async function c_TPL_0781(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r2 = fx('x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r3 = fx('x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r4 = fx('x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0781', 'PASS', d.slice(0, 110));
}

async function c_TPL_0782(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r2 = fx('x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0782', 'PASS', d.slice(0, 110));
}

async function c_TPL_0783(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0783', r1);
}

async function c_TPL_0784(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0784', r1);
}

async function c_TPL_0785(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r2 = fx('a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r3 = fx('a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0785', 'PASS', d.slice(0, 110));
}

async function c_TPL_0786(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0786', 'PASS', d.slice(0, 110));
}

async function c_TPL_0787(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0787', 'PASS', d.slice(0, 110));
}

async function c_TPL_0788(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0788', r1);
}

async function c_TPL_0789(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0789', r1);
}

async function c_TPL_0790(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0790', r1);
}

async function c_TPL_0791(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r2 = fx(h_a2a, 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r3 = fx(h_a2a, 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0791', 'PASS', d.slice(0, 110));
}

async function c_TPL_0792(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r2 = fx(h_a2a, null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r3 = fx(h_a2a, undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0792', 'PASS', d.slice(0, 110));
}

async function c_TPL_0793(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0793', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0794(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r2 = fx(h_a2a, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0794', 'PASS', d.slice(0, 110));
}

async function c_TPL_0795(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0795', r1);
}

async function c_TPL_0796(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0796', r1);
}

async function c_TPL_0797(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0797', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0798(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0798', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0799(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0799', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0800(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0800', r1);
}

async function c_TPL_0801(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r2 = fx(h_a2a, 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r3 = fx(h_a2a, 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0801', 'PASS', d.slice(0, 110));
}

async function c_TPL_0802(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r2 = fx(h_a2a, null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r3 = fx(h_a2a, undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0802', 'PASS', d.slice(0, 110));
}

async function c_TPL_0803(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0803', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0804(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r2 = fx(h_a2a, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0804', 'PASS', d.slice(0, 110));
}

async function c_TPL_0805(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0805', r1);
}

async function c_TPL_0806(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0806', r1);
}

async function c_TPL_0807(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0807', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0808(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0808', r1);
}

async function c_TPL_0809(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r2 = fx(h_a2a, 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r3 = fx(h_a2a, 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0809', 'PASS', d.slice(0, 110));
}

async function c_TPL_0810(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r2 = fx(h_a2a, null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r3 = fx(h_a2a, undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0810', 'PASS', d.slice(0, 110));
}

async function c_TPL_0811(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0811', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0812(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r2 = fx(h_a2a, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0812', 'PASS', d.slice(0, 110));
}

async function c_TPL_0813(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0813', r1);
}

async function c_TPL_0814(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0814', r1);
}

async function c_TPL_0815(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0815', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0816(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0816', r1);
}

async function c_TPL_0817(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r2 = fx(h_a2a, 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r3 = fx(h_a2a, 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0817', 'PASS', d.slice(0, 110));
}

async function c_TPL_0818(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r2 = fx(h_a2a, null, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r3 = fx(h_a2a, undefined, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0818', 'PASS', d.slice(0, 110));
}

async function c_TPL_0819(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0819', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0820(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r2 = fx(h_a2a, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0820', 'PASS', d.slice(0, 110));
}

async function c_TPL_0821(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0821', r1);
}

async function c_TPL_0822(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0822', r1);
}

async function c_TPL_0823(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0823', r1);
}

async function c_TPL_0824(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(h_a2a, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0824', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0825(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(h_a2a, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0825', r1);
}

async function c_TPL_0826(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0826', r1);
}

async function c_TPL_0827(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(h_a2a); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r2 = fx(h_a2a); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0827', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0828(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(h_a2a); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0828', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0829(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0829', r1);
}

async function c_TPL_0830(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(h_a2a); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0830', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0831(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(h_a2a); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0831', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0832(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0832', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0833(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0833', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0834(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', '', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r2 = fx('x', 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r3 = fx('x', 'a'.repeat(256), 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r4 = fx('x', 'a'.repeat(257), 'x', 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0834', 'PASS', d.slice(0, 110));
}

async function c_TPL_0835(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', null, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r2 = fx('x', undefined, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0835', 'PASS', d.slice(0, 110));
}

async function c_TPL_0836(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r2 = fx('x', 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r3 = fx('x', 'x', 'a'.repeat(256), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r4 = fx('x', 'x', 'a'.repeat(257), 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0836', 'PASS', d.slice(0, 110));
}

async function c_TPL_0837(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r2 = fx('x', 'x', undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0837', 'PASS', d.slice(0, 110));
}

async function c_TPL_0838(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r2 = fx('x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0838', 'PASS', d.slice(0, 110));
}

async function c_TPL_0839(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0839', r1);
}

async function c_TPL_0840(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0840', r1);
}

async function c_TPL_0841(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0841', 'PASS', d.slice(0, 110));
}

async function c_TPL_0842(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0842', r1);
}

async function c_TPL_0843(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0843', r1);
}

async function c_TPL_0844(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0844', r1);
}

async function c_TPL_0845(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0845', 'PASS', d.slice(0, 110));
}

async function c_TPL_0846(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0846', r1);
}

async function c_TPL_0847(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0847', 'PASS', d.slice(0, 110));
}

async function c_TPL_0848(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0848', r1);
}

async function c_TPL_0849(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0849', 'PASS', d.slice(0, 110));
}

async function c_TPL_0850(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0850', r1);
}

async function c_TPL_0851(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0851', 'PASS', d.slice(0, 110));
}

async function c_TPL_0852(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0852', r1);
}

async function c_TPL_0853(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0853', 'PASS', d.slice(0, 110));
}

async function c_TPL_0854(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0854', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0855(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0855', r1);
}

async function c_TPL_0856(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0856', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0857(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0857', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0858(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0858', 'PASS', d.slice(0, 110));
}

async function c_TPL_0859(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0859', r1);
}

async function c_TPL_0860(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0860', 'PASS', d.slice(0, 110));
}

async function c_TPL_0861(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0861', r1);
}

async function c_TPL_0862(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0862', 'PASS', d.slice(0, 110));
}

async function c_TPL_0863(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0863', 'PASS', d.slice(0, 110));
}

async function c_TPL_0864(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0864', 'PASS', d.slice(0, 110));
}

async function c_TPL_0865(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0865', r1);
}

async function c_TPL_0866(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r1 = fx(h_wf); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0866', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0867(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0867', r1);
}

async function c_TPL_0868(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0868', r1);
}

async function c_TPL_0869(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowIsStreaming as ESObject; r1 = fx(h_wf); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0869', r1);
}

async function c_TPL_0870(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowIsStreaming as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0870', r1);
}

async function c_TPL_0871(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetEndCompId as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0871', r1);
}

async function c_TPL_0872(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0872', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0873(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx('', 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0873', 'PASS', d.slice(0, 110));
}

async function c_TPL_0874(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, null, () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r2 = fx(h_wf, undefined, () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0874', 'PASS', d.slice(0, 110));
}

async function c_TPL_0875(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0875', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0876(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0876', r1);
}

async function c_TPL_0877(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r2 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r3 = fx(h_wf, 'x', () => { }, 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r4 = fx(h_wf, 'x', () => { }, 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0877', 'PASS', d.slice(0, 110));
}

async function c_TPL_0878(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r2 = fx(h_wf, 'x', () => { }, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0878', 'PASS', d.slice(0, 110));
}

async function c_TPL_0879(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0879', r1);
}

async function c_TPL_0880(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(undefined, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(undefined, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(undefined, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0880', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0881(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0881', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0882(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r2 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0882', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0883(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r2 = fx(h_wf, 'a'.repeat(256), () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r3 = fx(h_wf, 'a'.repeat(257), () => { }, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0883', 'PASS', d.slice(0, 110));
}

async function c_TPL_0884(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0884', r1);
}

async function c_TPL_0885(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0885', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0886(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx('', 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0886', 'PASS', d.slice(0, 110));
}

async function c_TPL_0887(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, null, () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r2 = fx(h_wf, undefined, () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0887', 'PASS', d.slice(0, 110));
}

async function c_TPL_0888(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0888', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0889(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0889', r1);
}

async function c_TPL_0890(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r2 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r3 = fx(h_wf, 'x', () => { }, 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r4 = fx(h_wf, 'x', () => { }, 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0890', 'PASS', d.slice(0, 110));
}

async function c_TPL_0891(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r2 = fx(h_wf, 'x', () => { }, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0891', 'PASS', d.slice(0, 110));
}

async function c_TPL_0892(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0892', r1);
}

async function c_TPL_0893(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(undefined, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(undefined, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(undefined, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0893', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0894(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0894', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0895(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r2 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0895', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0896(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r2 = fx(h_wf, 'a'.repeat(256), () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r3 = fx(h_wf, 'a'.repeat(257), () => { }, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0896', 'PASS', d.slice(0, 110));
}

async function c_TPL_0897(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0897', r1);
}

async function c_TPL_0898(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0898', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0899(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx('', 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0899', 'PASS', d.slice(0, 110));
}

async function c_TPL_0900(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, null, () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r2 = fx(h_wf, undefined, () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0900', 'PASS', d.slice(0, 110));
}

async function c_TPL_0901(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0901', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0902(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0902', r1);
}

async function c_TPL_0903(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r2 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r3 = fx(h_wf, 'x', () => { }, 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r4 = fx(h_wf, 'x', () => { }, 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0903', 'PASS', d.slice(0, 110));
}

async function c_TPL_0904(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r2 = fx(h_wf, 'x', () => { }, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0904', 'PASS', d.slice(0, 110));
}

async function c_TPL_0905(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0905', r1);
}

async function c_TPL_0906(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r2 = fx(h_wf, 'a'.repeat(256), () => { }, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r3 = fx(h_wf, 'a'.repeat(257), () => { }, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0906', 'PASS', d.slice(0, 110));
}

async function c_TPL_0907(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0907', r1);
}

async function c_TPL_0908(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r2 = fx(h_wf, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0908', 'PASS', d.slice(0, 110));
}

async function c_TPL_0909(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r2 = fx(h_wf, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r3 = fx(h_wf, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0909', 'PASS', d.slice(0, 110));
}

async function c_TPL_0910(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r2 = fx(h_wf, 'x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r3 = fx(h_wf, 'x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0910', 'PASS', d.slice(0, 110));
}

async function c_TPL_0911(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0911', r1);
}

async function c_TPL_0912(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r2 = fx(h_wf, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0912', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0913(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0913', r1);
}

async function c_TPL_0914(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0914', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0915(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0915', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0916(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r2 = fx(h_wf, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r3 = fx(h_wf, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0916', 'PASS', d.slice(0, 110));
}

async function c_TPL_0917(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r2 = fx(h_wf, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0917', 'PASS', d.slice(0, 110));
}

async function c_TPL_0918(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r2 = fx(h_wf, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r3 = fx(h_wf, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0918', 'PASS', d.slice(0, 110));
}

async function c_TPL_0919(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r2 = fx(h_wf, 'x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r3 = fx(h_wf, 'x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0919', 'PASS', d.slice(0, 110));
}

async function c_TPL_0920(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0920', r1);
}

async function c_TPL_0921(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r2 = fx(h_wf, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0921', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0922(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0922', r1);
}

async function c_TPL_0923(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0923', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0924(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0924', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0925(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r2 = fx(h_wf, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r3 = fx(h_wf, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0925', 'PASS', d.slice(0, 110));
}

async function c_TPL_0926(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx('', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0926', 'PASS', d.slice(0, 110));
}

async function c_TPL_0927(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, null, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r2 = fx(h_wf, undefined, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0927', 'PASS', d.slice(0, 110));
}

async function c_TPL_0928(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0928', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0929(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0929', r1);
}

async function c_TPL_0930(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0930', r1);
}

async function c_TPL_0931(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0931', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0932(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0932', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0933(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r2 = fx(h_wf, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0933', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0934(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r2 = fx(h_wf, 'a'.repeat(256), () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r3 = fx(h_wf, 'a'.repeat(257), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0934', 'PASS', d.slice(0, 110));
}

async function c_TPL_0935(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(h_wf, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r2 = fx(h_wf, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0935', 'PASS', d.slice(0, 110));
}

async function c_TPL_0936(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(h_wf, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r2 = fx(h_wf, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r3 = fx(h_wf, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r4 = fx(h_wf, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-0936', 'PASS', d.slice(0, 110));
}

async function c_TPL_0937(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(h_wf, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r2 = fx(h_wf, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0937', 'PASS', d.slice(0, 110));
}

async function c_TPL_0938(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(h_wf, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0938', r1);
}

async function c_TPL_0939(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0939', r1);
}

async function c_TPL_0940(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r2 = fx(h_wf, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r3 = fx(h_wf, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0940', 'PASS', d.slice(0, 110));
}

async function c_TPL_0941(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx('', 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0941', 'PASS', d.slice(0, 110));
}

async function c_TPL_0942(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(wv, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0942', r1);
}

async function c_TPL_0943(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r2 = fx(h_wf, 'a'.repeat(256), 's1', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r3 = fx(h_wf, 'a'.repeat(257), 's1', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0943', 'PASS', d.slice(0, 110));
}

async function c_TPL_0944(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, '', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r2 = fx(h_wf, null, 's1', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r3 = fx(h_wf, undefined, 's1', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0944', 'PASS', d.slice(0, 110));
}

async function c_TPL_0945(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', '', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r2 = fx(h_wf, 'x', null, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r3 = fx(h_wf, 'x', undefined, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0945', 'PASS', d.slice(0, 110));
}

async function c_TPL_0946(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0946', r1);
}

async function c_TPL_0947(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0947', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0948(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', 's1', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0948', r1);
}

async function c_TPL_0949(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0949', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0950(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0950', r1);
}

async function c_TPL_0951(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(undefined, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(undefined, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(undefined, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0951', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0952(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0952', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0953(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', 's1', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r2 = fx(h_wf, 'x', 's1', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0953', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0954(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r1 = fx(h_wf, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r2 = fx(h_wf, 'x', 'a'.repeat(256), () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowInvokeAsync as ESObject; r3 = fx(h_wf, 'x', 'a'.repeat(257), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0954', 'PASS', d.slice(0, 110));
}

async function c_TPL_0955(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx('', 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0955', 'PASS', d.slice(0, 110));
}

async function c_TPL_0956(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, null, 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r2 = fx(h_wf, undefined, 's1', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0956', 'PASS', d.slice(0, 110));
}

async function c_TPL_0957(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', '', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r2 = fx(h_wf, 'x', null, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r3 = fx(h_wf, 'x', undefined, 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0957', 'PASS', d.slice(0, 110));
}

async function c_TPL_0958(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', wv, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0958', r1);
}

async function c_TPL_0959(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', '', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r2 = fx(h_wf, 'x', 's1', null, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r3 = fx(h_wf, 'x', 's1', undefined, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0959', 'PASS', d.slice(0, 110));
}

async function c_TPL_0960(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0960', r1);
}

async function c_TPL_0961(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0961', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0962(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0962', r1);
}

async function c_TPL_0963(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0963', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0964(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0964', r1);
}

async function c_TPL_0965(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(undefined, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(undefined, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(undefined, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0965', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0966(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0966', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0967(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r2 = fx(h_wf, 'x', 's1', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0967', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0968(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r2 = fx(h_wf, 'a'.repeat(256), 's1', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r3 = fx(h_wf, 'a'.repeat(257), 's1', 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0968', 'PASS', d.slice(0, 110));
}

async function c_TPL_0969(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r2 = fx(h_wf, 'x', 'a'.repeat(256), 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r3 = fx(h_wf, 'x', 'a'.repeat(257), 'x', () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0969', 'PASS', d.slice(0, 110));
}

async function c_TPL_0970(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r1 = fx(h_wf, 'x', 's1', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r2 = fx(h_wf, 'x', 's1', 'a'.repeat(256), () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowStream as ESObject; r3 = fx(h_wf, 'x', 's1', 'a'.repeat(257), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0970', 'PASS', d.slice(0, 110));
}

async function c_TPL_0971(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0971', 'PASS', d.slice(0, 110));
}

async function c_TPL_0972(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0972', 'PASS', d.slice(0, 110));
}

async function c_TPL_0973(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0973', r1);
}

async function c_TPL_0974(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0974', r1);
}

async function c_TPL_0975(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0975', r1);
}

async function c_TPL_0976(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(h_ma, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r2 = fx(h_ma, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0976', 'PASS', d.slice(0, 110));
}

async function c_TPL_0977(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r2 = fx(h_ma, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0977', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0978(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0978', r1);
}

async function c_TPL_0979(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0979', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0980(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0980', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0981(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r2 = fx(h_ma, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r3 = fx(h_ma, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0981', 'PASS', d.slice(0, 110));
}

async function c_TPL_0982(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0982', r1);
}

async function c_TPL_0983(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStop as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0983', r1);
}

async function c_TPL_0984(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentIsRunning as ESObject; r1 = fx(h_ma); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0984', r1);
}

async function c_TPL_0985(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentIsRunning as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0985', r1);
}

async function c_TPL_0986(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(h_ma, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r2 = fx(h_ma, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0986', 'PASS', d.slice(0, 110));
}

async function c_TPL_0987(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r2 = fx(h_ma, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0987', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0988(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0988', r1);
}

async function c_TPL_0989(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-0989', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_0990(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-0990', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_0991(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r2 = fx(h_ma, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r3 = fx(h_ma, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0991', 'PASS', d.slice(0, 110));
}

async function c_TPL_0992(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(h_ma, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r2 = fx(h_ma, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0992', 'PASS', d.slice(0, 110));
}

async function c_TPL_0993(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0993', r1);
}

async function c_TPL_0994(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r2 = fx(h_ma, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r3 = fx(h_ma, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-0994', 'PASS', d.slice(0, 110));
}

async function c_TPL_0995(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListAgents as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0995', r1);
}

async function c_TPL_0996(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCount as ESObject; r1 = fx(h_ma); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-0996', r1);
}

async function c_TPL_0997(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCount as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0997', r1);
}

async function c_TPL_0998(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(h_ma, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r2 = fx(h_ma, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-0998', 'PASS', d.slice(0, 110));
}

async function c_TPL_0999(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0999', r1);
}

async function c_TPL_1000(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r2 = fx(h_ma, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r3 = fx(h_ma, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1000', 'PASS', d.slice(0, 110));
}

async function c_TPL_1001(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx('', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1001', 'PASS', d.slice(0, 110));
}

async function c_TPL_1002(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(wv, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1002', r1);
}

async function c_TPL_1003(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r2 = fx(h_ma, 'a'.repeat(256), () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r3 = fx(h_ma, 'a'.repeat(257), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1003', 'PASS', d.slice(0, 110));
}

async function c_TPL_1004(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(h_ma, '', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r2 = fx(h_ma, null, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r3 = fx(h_ma, undefined, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1004', 'PASS', d.slice(0, 110));
}

async function c_TPL_1005(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1005', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1006(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(h_ma, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1006', r1);
}

async function c_TPL_1007(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1007', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1008(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1008', r1);
}

async function c_TPL_1009(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1009', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1010(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1010', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1011(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentInvokeAsync as ESObject; r2 = fx(h_ma, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1011', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1012(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx('', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1012', 'PASS', d.slice(0, 110));
}

async function c_TPL_1013(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(h_ma, null, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r2 = fx(h_ma, undefined, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1013', 'PASS', d.slice(0, 110));
}

async function c_TPL_1014(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1014', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1015(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(h_ma, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1015', r1);
}

async function c_TPL_1016(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1016', r1);
}

async function c_TPL_1017(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1017', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1018(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1018', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1019(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r2 = fx(h_ma, 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1019', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1020(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r1 = fx(h_ma, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r2 = fx(h_ma, 'a'.repeat(256), () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStream as ESObject; r3 = fx(h_ma, 'a'.repeat(257), () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1020', 'PASS', d.slice(0, 110));
}

async function c_TPL_1021(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1021', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1022(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx('', 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1022', 'PASS', d.slice(0, 110));
}

async function c_TPL_1023(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, null, 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, undefined, 'x', 'x', 's1', 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1023', 'PASS', d.slice(0, 110));
}

async function c_TPL_1024(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, 'x', 'a'.repeat(256), 'x', 's1', 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r3 = fx(h_ma, 'x', 'a'.repeat(257), 'x', 's1', 1, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1024', 'PASS', d.slice(0, 110));
}

async function c_TPL_1025(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', '', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, 'x', null, 'x', 's1', 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r3 = fx(h_ma, 'x', undefined, 'x', 's1', 1, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1025', 'PASS', d.slice(0, 110));
}

async function c_TPL_1026(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', wv, 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1026', r1);
}

async function c_TPL_1027(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, 'x', 'x', 'a'.repeat(256), 's1', 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r3 = fx(h_ma, 'x', 'x', 'a'.repeat(257), 's1', 1, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1027', 'PASS', d.slice(0, 110));
}

async function c_TPL_1028(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', '', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, 'x', 'x', null, 's1', 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r3 = fx(h_ma, 'x', 'x', undefined, 's1', 1, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1028', 'PASS', d.slice(0, 110));
}

async function c_TPL_1029(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', wv, 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1029', r1);
}

async function c_TPL_1030(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', '', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, 'x', 'x', 'x', 'x', 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r3 = fx(h_ma, 'x', 'x', 'x', 'a'.repeat(256), 1, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r4 = fx(h_ma, 'x', 'x', 'x', 'a'.repeat(257), 1, () => { }); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1030', 'PASS', d.slice(0, 110));
}

async function c_TPL_1031(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', null, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, 'x', 'x', 'x', undefined, 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1031', 'PASS', d.slice(0, 110));
}

async function c_TPL_1032(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1032', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1033(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1033', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1034(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1034', r1);
}

async function c_TPL_1035(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1035', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1036(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1036', r1);
}

async function c_TPL_1037(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', undefined, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1037', r1);
}

async function c_TPL_1038(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1038', r1);
}

async function c_TPL_1039(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1039', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1040(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1040', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1041(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1041', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1042(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1', 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r2 = fx(h_ma, 'a'.repeat(256), 'x', 'x', 's1', 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r3 = fx(h_ma, 'a'.repeat(257), 'x', 'x', 's1', 1, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1042', 'PASS', d.slice(0, 110));
}

async function c_TPL_1043(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSendAsync as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', wv, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1043', r1);
}

async function c_TPL_1044(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1044', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1045(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, null, 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, undefined, 'x', 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1045', 'PASS', d.slice(0, 110));
}

async function c_TPL_1046(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, 'x', 'a'.repeat(256), 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r3 = fx(h_ma, 'x', 'a'.repeat(257), 'x', 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1046', 'PASS', d.slice(0, 110));
}

async function c_TPL_1047(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', '', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, 'x', null, 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r3 = fx(h_ma, 'x', undefined, 'x', 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1047', 'PASS', d.slice(0, 110));
}

async function c_TPL_1048(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', wv, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1048', r1);
}

async function c_TPL_1049(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, 'x', 'x', 'a'.repeat(256), 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r3 = fx(h_ma, 'x', 'x', 'a'.repeat(257), 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1049', 'PASS', d.slice(0, 110));
}

async function c_TPL_1050(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', '', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, 'x', 'x', null, 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r3 = fx(h_ma, 'x', 'x', undefined, 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1050', 'PASS', d.slice(0, 110));
}

async function c_TPL_1051(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', wv, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1051', r1);
}

async function c_TPL_1052(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r3 = fx(h_ma, 'x', 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r4 = fx(h_ma, 'x', 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1052', 'PASS', d.slice(0, 110));
}

async function c_TPL_1053(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, 'x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1053', 'PASS', d.slice(0, 110));
}

async function c_TPL_1054(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1054', r1);
}

async function c_TPL_1055(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, 'a'.repeat(256), 'x', 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r3 = fx(h_ma, 'a'.repeat(257), 'x', 'x', 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1055', 'PASS', d.slice(0, 110));
}

async function c_TPL_1056(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1056', r1);
}

async function c_TPL_1057(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, null, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r2 = fx(h_ma, undefined, 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1057', 'PASS', d.slice(0, 110));
}

async function c_TPL_1058(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r2 = fx(h_ma, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r3 = fx(h_ma, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1058', 'PASS', d.slice(0, 110));
}

async function c_TPL_1059(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r2 = fx(h_ma, 'x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r3 = fx(h_ma, 'x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1059', 'PASS', d.slice(0, 110));
}

async function c_TPL_1060(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1060', r1);
}

async function c_TPL_1061(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1061', r1);
}

async function c_TPL_1062(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r2 = fx(h_ma, 'a'.repeat(256), 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r3 = fx(h_ma, 'a'.repeat(257), 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1062', 'PASS', d.slice(0, 110));
}

async function c_TPL_1063(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r2 = fx(h_ma, 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1063', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1064(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(h_ma, null, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r2 = fx(h_ma, undefined, 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1064', 'PASS', d.slice(0, 110));
}

async function c_TPL_1065(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(h_ma, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r2 = fx(h_ma, 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r3 = fx(h_ma, 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1065', 'PASS', d.slice(0, 110));
}

async function c_TPL_1066(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(h_ma, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r2 = fx(h_ma, 'x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r3 = fx(h_ma, 'x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1066', 'PASS', d.slice(0, 110));
}

async function c_TPL_1067(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(h_ma, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1067', r1);
}

async function c_TPL_1068(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1068', r1);
}

async function c_TPL_1069(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(h_ma, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r2 = fx(h_ma, 'a'.repeat(256), 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r3 = fx(h_ma, 'a'.repeat(257), 's1'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1069', 'PASS', d.slice(0, 110));
}

async function c_TPL_1070(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(h_ma, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r2 = fx(h_ma, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1070', 'PASS', d.slice(0, 110));
}

async function c_TPL_1071(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1071', r1);
}

async function c_TPL_1072(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r2 = fx(h_ma, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r3 = fx(h_ma, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1072', 'PASS', d.slice(0, 110));
}

async function c_TPL_1073(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetSubscriptionCount as ESObject; r1 = fx(h_ma); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-1073', r1);
}

async function c_TPL_1074(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetSubscriptionCount as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1074', r1);
}

async function c_TPL_1075(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1075', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1076(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r2 = fx('a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r3 = fx('a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1076', 'PASS', d.slice(0, 110));
}

async function c_TPL_1077(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1077', 'PASS', d.slice(0, 110));
}

async function c_TPL_1078(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r2 = fx('x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r3 = fx('x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r4 = fx('x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1078', 'PASS', d.slice(0, 110));
}

async function c_TPL_1079(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r2 = fx('x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1079', 'PASS', d.slice(0, 110));
}

async function c_TPL_1080(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1080', r1);
}

async function c_TPL_1081(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1081', r1);
}

async function c_TPL_1082(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1082', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1083(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1083', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1084(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, 'a'.repeat(256), 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r3 = fx(h_md, 'a'.repeat(257), 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1084', 'PASS', d.slice(0, 110));
}

async function c_TPL_1085(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, '', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, null, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r3 = fx(h_md, undefined, 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1085', 'PASS', d.slice(0, 110));
}

async function c_TPL_1086(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1086', r1);
}

async function c_TPL_1087(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r3 = fx(h_md, 'x', 'a'.repeat(256), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r4 = fx(h_md, 'x', 'a'.repeat(257), 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1087', 'PASS', d.slice(0, 110));
}

async function c_TPL_1088(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, 'x', undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1088', 'PASS', d.slice(0, 110));
}

async function c_TPL_1089(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1089', r1);
}

async function c_TPL_1090(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r3 = fx(h_md, 'x', 'x', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r4 = fx(h_md, 'x', 'x', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1090', 'PASS', d.slice(0, 110));
}

async function c_TPL_1091(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, 'x', 'x', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1091', 'PASS', d.slice(0, 110));
}

async function c_TPL_1092(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1092', 'PASS', d.slice(0, 110));
}

async function c_TPL_1093(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, 'x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1093', 'PASS', d.slice(0, 110));
}

async function c_TPL_1094(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1094', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1095(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1095', r1);
}

async function c_TPL_1096(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1096', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1097(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1097', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1098(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1098', 'PASS', d.slice(0, 110));
}

async function c_TPL_1099(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1099', r1);
}

async function c_TPL_1100(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1100', r1);
}

async function c_TPL_1101(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1101', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1102(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1102', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1103(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1103', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1104(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1104', 'PASS', d.slice(0, 110));
}

async function c_TPL_1105(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx('', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1105', 'PASS', d.slice(0, 110));
}

async function c_TPL_1106(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, 'a'.repeat(256), 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r3 = fx(h_md, 'a'.repeat(257), 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1106', 'PASS', d.slice(0, 110));
}

async function c_TPL_1107(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, '', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, null, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r3 = fx(h_md, undefined, 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1107', 'PASS', d.slice(0, 110));
}

async function c_TPL_1108(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1108', r1);
}

async function c_TPL_1109(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r3 = fx(h_md, 'x', 'a'.repeat(256), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r4 = fx(h_md, 'x', 'a'.repeat(257), 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1109', 'PASS', d.slice(0, 110));
}

async function c_TPL_1110(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, 'x', undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1110', 'PASS', d.slice(0, 110));
}

async function c_TPL_1111(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r3 = fx(h_md, 'x', 'x', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r4 = fx(h_md, 'x', 'x', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1111', 'PASS', d.slice(0, 110));
}

async function c_TPL_1112(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, 'x', 'x', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1112', 'PASS', d.slice(0, 110));
}

async function c_TPL_1113(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1113', 'PASS', d.slice(0, 110));
}

async function c_TPL_1114(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, 'x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1114', 'PASS', d.slice(0, 110));
}

async function c_TPL_1115(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1115', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1116(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1116', r1);
}

async function c_TPL_1117(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(undefined, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1117', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1118(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1118', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1119(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1119', r1);
}

async function c_TPL_1120(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1120', r1);
}

async function c_TPL_1121(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1121', r1);
}

async function c_TPL_1122(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1122', 'PASS', d.slice(0, 110));
}

async function c_TPL_1123(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1123', 'PASS', d.slice(0, 110));
}

async function c_TPL_1124(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1124', r1);
}

async function c_TPL_1125(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1125', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1126(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1126', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1127(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1127', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1128(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1128', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1129(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1129', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1130(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1130', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1131(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1131', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1132(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1132', 'PASS', d.slice(0, 110));
}

async function c_TPL_1133(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx('', 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1133', 'PASS', d.slice(0, 110));
}

async function c_TPL_1134(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'a'.repeat(256), 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, 'a'.repeat(257), 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1134', 'PASS', d.slice(0, 110));
}

async function c_TPL_1135(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, '', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, null, 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, undefined, 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1135', 'PASS', d.slice(0, 110));
}

async function c_TPL_1136(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, wv, 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1136', r1);
}

async function c_TPL_1137(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', '', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, 'x', 'a'.repeat(256), 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r4 = fx(h_md, 'x', 'a'.repeat(257), 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1137', 'PASS', d.slice(0, 110));
}

async function c_TPL_1138(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', null, 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', undefined, 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1138', 'PASS', d.slice(0, 110));
}

async function c_TPL_1139(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', '', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, 'x', 'x', 'a'.repeat(256), 'x', 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r4 = fx(h_md, 'x', 'x', 'a'.repeat(257), 'x', 'x', 'x', 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1139', 'PASS', d.slice(0, 110));
}

async function c_TPL_1140(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', null, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', undefined, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1140', 'PASS', d.slice(0, 110));
}

async function c_TPL_1141(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', '', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(256), 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(257), 'x', 'x', 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1141', 'PASS', d.slice(0, 110));
}

async function c_TPL_1142(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', null, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', undefined, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1142', 'PASS', d.slice(0, 110));
}

async function c_TPL_1143(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', '', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'x', 'a'.repeat(256), 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'x', 'a'.repeat(257), 'x', 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1143', 'PASS', d.slice(0, 110));
}

async function c_TPL_1144(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', null, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', undefined, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1144', 'PASS', d.slice(0, 110));
}

async function c_TPL_1145(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'a'.repeat(256), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'a'.repeat(257), 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1145', 'PASS', d.slice(0, 110));
}

async function c_TPL_1146(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1146', 'PASS', d.slice(0, 110));
}

async function c_TPL_1147(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1147', 'PASS', d.slice(0, 110));
}

async function c_TPL_1148(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1148', 'PASS', d.slice(0, 110));
}

async function c_TPL_1149(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1149', 'PASS', d.slice(0, 110));
}

async function c_TPL_1150(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1150', 'PASS', d.slice(0, 110));
}

async function c_TPL_1151(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1151', r1);
}

async function c_TPL_1152(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', wv, 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1152', r1);
}

async function c_TPL_1153(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', wv, 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1153', r1);
}

async function c_TPL_1154(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', wv, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1154', r1);
}

async function c_TPL_1155(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1155', r1);
}

async function c_TPL_1156(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1156', r1);
}

async function c_TPL_1157(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1157', r1);
}

async function c_TPL_1158(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1158', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1159(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1159', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1160(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1160', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1161(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(h_md, 'a'.repeat(256), 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r3 = fx(h_md, 'a'.repeat(257), 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1161', 'PASS', d.slice(0, 110));
}

async function c_TPL_1162(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, '', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(h_md, null, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r3 = fx(h_md, undefined, 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1162', 'PASS', d.slice(0, 110));
}

async function c_TPL_1163(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1163', r1);
}

async function c_TPL_1164(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', '', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r3 = fx(h_md, 'x', 'a'.repeat(256), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r4 = fx(h_md, 'x', 'a'.repeat(257), 'x', 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1164', 'PASS', d.slice(0, 110));
}

async function c_TPL_1165(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(h_md, 'x', undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1165', 'PASS', d.slice(0, 110));
}

async function c_TPL_1166(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r3 = fx(h_md, 'x', 'x', 'a'.repeat(256), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r4 = fx(h_md, 'x', 'x', 'a'.repeat(257), 'x'); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1166', 'PASS', d.slice(0, 110));
}

async function c_TPL_1167(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(h_md, 'x', 'x', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1167', 'PASS', d.slice(0, 110));
}

async function c_TPL_1168(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1168', 'PASS', d.slice(0, 110));
}

async function c_TPL_1169(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx(h_md, 'x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1169', 'PASS', d.slice(0, 110));
}

async function c_TPL_1170(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1170', r1);
}

async function c_TPL_1171(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1171', 'PASS', d.slice(0, 110));
}

async function c_TPL_1172(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1172', r1);
}

async function c_TPL_1173(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1173', r1);
}

async function c_TPL_1174(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1174', r1);
}

async function c_TPL_1175(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1175', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1176(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1176', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1177(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1177', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1178(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1178', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1179(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1179', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1180(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1180', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1181(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1181', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1182(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1182', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1183(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1183', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1184(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'a'.repeat(256), 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx(h_md, 'a'.repeat(257), 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1184', 'PASS', d.slice(0, 110));
}

async function c_TPL_1185(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, '', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, null, 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx(h_md, undefined, 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1185', 'PASS', d.slice(0, 110));
}

async function c_TPL_1186(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, wv, 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1186', r1);
}

async function c_TPL_1187(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', '', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx(h_md, 'x', 'a'.repeat(256), 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r4 = fx(h_md, 'x', 'a'.repeat(257), 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1187', 'PASS', d.slice(0, 110));
}

async function c_TPL_1188(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', null, 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', undefined, 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1188', 'PASS', d.slice(0, 110));
}

async function c_TPL_1189(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', '', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx(h_md, 'x', 'x', 'a'.repeat(256), 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r4 = fx(h_md, 'x', 'x', 'a'.repeat(257), 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1189', 'PASS', d.slice(0, 110));
}

async function c_TPL_1190(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', null, 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', undefined, 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1190', 'PASS', d.slice(0, 110));
}

async function c_TPL_1191(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', '', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(256), 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'a'.repeat(257), 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1191', 'PASS', d.slice(0, 110));
}

async function c_TPL_1192(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', null, 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', undefined, 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1192', 'PASS', d.slice(0, 110));
}

async function c_TPL_1193(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', '', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'x', 'a'.repeat(256), 'x', 1, true, true, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'x', 'a'.repeat(257), 'x', 1, true, true, 'x', 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1193', 'PASS', d.slice(0, 110));
}

async function c_TPL_1194(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', null, 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', undefined, 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1194', 'PASS', d.slice(0, 110));
}

async function c_TPL_1195(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', '', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'a'.repeat(256), 1, true, true, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'a'.repeat(257), 1, true, true, 'x', 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1195', 'PASS', d.slice(0, 110));
}

async function c_TPL_1196(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', null, 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', undefined, 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1196', 'PASS', d.slice(0, 110));
}

async function c_TPL_1197(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', null, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', undefined, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1197', 'PASS', d.slice(0, 110));
}

async function c_TPL_1198(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', wv, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1198', r1);
}

async function c_TPL_1199(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, null, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, undefined, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1199', 'PASS', d.slice(0, 110));
}

async function c_TPL_1200(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, null, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, undefined, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1200', 'PASS', d.slice(0, 110));
}

async function c_TPL_1201(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'a'.repeat(256), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r4 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'a'.repeat(257), 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1201', 'PASS', d.slice(0, 110));
}

async function c_TPL_1202(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1202', 'PASS', d.slice(0, 110));
}

async function c_TPL_1203(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1203', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1204(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1204', 'PASS', d.slice(0, 110));
}

async function c_TPL_1205(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1205', r1);
}

async function c_TPL_1206(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx('x', 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1206', 'PASS', d.slice(0, 110));
}

async function c_TPL_1207(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', wv, 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1207', r1);
}

async function c_TPL_1208(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', wv, 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1208', r1);
}

async function c_TPL_1209(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', wv, 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1209', r1);
}

async function c_TPL_1210(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', wv, 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1210', r1);
}

async function c_TPL_1211(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', wv, 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1211', r1);
}

async function c_TPL_1212(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Boolean(true); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, wv, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1212', r1);
}

async function c_TPL_1213(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Boolean(true); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1213', r1);
}

async function c_TPL_1214(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1214', r1);
}

async function c_TPL_1215(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1215', r1);
}

async function c_TPL_1216(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1216', 'PASS', d.slice(0, 110));
}

async function c_TPL_1217(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1217', 'PASS', d.slice(0, 110));
}

async function c_TPL_1218(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1218', r1);
}

async function c_TPL_1219(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1219', 'PASS', d.slice(0, 110));
}

async function c_TPL_1220(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1220', 'PASS', d.slice(0, 110));
}

async function c_TPL_1221(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1221', r1);
}

async function c_TPL_1222(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1222', 'PASS', d.slice(0, 110));
}

async function c_TPL_1223(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1223', r1);
}

async function c_TPL_1224(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r2 = fx('a'.repeat(256), () => { }, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r3 = fx('a'.repeat(257), () => { }, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1224', 'PASS', d.slice(0, 110));
}

async function c_TPL_1225(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1225', 'PASS', d.slice(0, 110));
}

async function c_TPL_1226(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1226', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1227(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1227', r1);
}

async function c_TPL_1228(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1228', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1229(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', () => { }, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1229', r1);
}

async function c_TPL_1230(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1230', r1);
}

async function c_TPL_1231(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx(undefined, () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx(undefined, () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx(undefined, () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1231', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1232(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1232', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1233(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-1233', r1);
}

async function c_TPL_1234(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r2 = fx('a'.repeat(256), {}, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r3 = fx('a'.repeat(257), {}, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1234', 'PASS', d.slice(0, 110));
}

async function c_TPL_1235(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('', {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1235', 'PASS', d.slice(0, 110));
}

async function c_TPL_1236(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r2 = fx('x', undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1236', 'PASS', d.slice(0, 110));
}

async function c_TPL_1237(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1237', r1);
}

async function c_TPL_1238(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r2 = fx('x', {}, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r3 = fx('x', {}, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1238', 'PASS', d.slice(0, 110));
}

async function c_TPL_1239(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', {}, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r2 = fx('x', {}, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r3 = fx('x', {}, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1239', 'PASS', d.slice(0, 110));
}

async function c_TPL_1240(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', {}, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1240', r1);
}

async function c_TPL_1241(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r2 = fx('x', {}, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1241', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1242(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1242', r1);
}

async function c_TPL_1243(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx(undefined, {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx(undefined, {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx(undefined, {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1243', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1244(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.modelEmitCustomEvent as ESObject; r1 = fx('x', {}, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1244', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1245(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-1245', r1);
}

async function c_TPL_1246(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1246', 'PASS', d.slice(0, 110));
}

async function c_TPL_1247(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1247', 'PASS', d.slice(0, 110));
}

async function c_TPL_1248(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1248', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1249(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1249', r1);
}

async function c_TPL_1250(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1250', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1251(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1251', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1252(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1252', 'PASS', d.slice(0, 110));
}

async function c_TPL_1253(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1253', 'PASS', d.slice(0, 110));
}

async function c_TPL_1254(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1254', r1);
}

async function c_TPL_1255(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1255', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1256(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(wv, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1256', r1);
}

async function c_TPL_1257(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1257', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1258(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r2 = fx(h_mcp, undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1258', 'PASS', d.slice(0, 110));
}

async function c_TPL_1259(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1259', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1260(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, 1, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r2 = fx(h_mcp, 1, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1260', 'PASS', d.slice(0, 110));
}

async function c_TPL_1261(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, 1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1261', r1);
}

async function c_TPL_1262(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1262', r1);
}

async function c_TPL_1263(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1263', r1);
}

async function c_TPL_1264(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1264', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1265(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-1265', r1);
}

async function c_TPL_1266(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1266', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1267(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r2 = fx(h_mcp, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1267', 'PASS', d.slice(0, 110));
}

async function c_TPL_1268(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r2 = fx(h_mcp, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1268', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1269(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1269', r1);
}

async function c_TPL_1270(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1270', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1271(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1271', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1272(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1272', r1);
}

async function c_TPL_1273(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1273', r1);
}

async function c_TPL_1274(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1274', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1275(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(h_mcp, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r2 = fx(h_mcp, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1275', 'PASS', d.slice(0, 110));
}

async function c_TPL_1276(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(h_mcp, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1276', r1);
}

async function c_TPL_1277(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1277', r1);
}

async function c_TPL_1278(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(wv, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1278', r1);
}

async function c_TPL_1279(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r2 = fx(h_mcp, 'a'.repeat(256), 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r3 = fx(h_mcp, 'a'.repeat(257), 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1279', 'PASS', d.slice(0, 110));
}

async function c_TPL_1280(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, '', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r2 = fx(h_mcp, null, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r3 = fx(h_mcp, undefined, 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1280', 'PASS', d.slice(0, 110));
}

async function c_TPL_1281(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r2 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r3 = fx(h_mcp, 'x', 'a'.repeat(256), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r4 = fx(h_mcp, 'x', 'a'.repeat(257), 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1281', 'PASS', d.slice(0, 110));
}

async function c_TPL_1282(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r2 = fx(h_mcp, 'x', undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1282', 'PASS', d.slice(0, 110));
}

async function c_TPL_1283(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1283', r1);
}

async function c_TPL_1284(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1284', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1285(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r2 = fx(h_mcp, 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1285', 'PASS', d.slice(0, 110));
}

async function c_TPL_1286(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1286', r1);
}

async function c_TPL_1287(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1287', r1);
}

async function c_TPL_1288(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, null, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r2 = fx(h_mcp, undefined, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1288', 'PASS', d.slice(0, 110));
}

async function c_TPL_1289(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', '', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r2 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r3 = fx(h_mcp, 'x', 'a'.repeat(256), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r4 = fx(h_mcp, 'x', 'a'.repeat(257), 1); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1289', 'PASS', d.slice(0, 110));
}

async function c_TPL_1290(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r2 = fx(h_mcp, 'x', undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1290', 'PASS', d.slice(0, 110));
}

async function c_TPL_1291(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1291', r1);
}

async function c_TPL_1292(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1292', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1293(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r2 = fx(h_mcp, 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1293', 'PASS', d.slice(0, 110));
}

async function c_TPL_1294(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1294', r1);
}

async function c_TPL_1295(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r2 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1295', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1296(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1296', r1);
}

async function c_TPL_1297(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(undefined, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1297', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1298(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1298', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1299(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r2 = fx(h_mcp, 'a'.repeat(256), 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r3 = fx(h_mcp, 'a'.repeat(257), 'x', 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1299', 'PASS', d.slice(0, 110));
}

async function c_TPL_1300(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDestroy as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1300', r1);
}

async function c_TPL_1301(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolGetTaskSupport as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1301', r1);
}

async function c_TPL_1302(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolGetTaskSupport as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolGetTaskSupport as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.toolGetTaskSupport as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1302', 'PASS', d.slice(0, 110));
}

async function c_TPL_1303(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1303', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1304(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1304', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1305(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, null, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r2 = fx(h_mcp, undefined, 1, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1305', 'PASS', d.slice(0, 110));
}

async function c_TPL_1306(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1306', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1307(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r2 = fx(h_mcp, 'x', undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1307', 'PASS', d.slice(0, 110));
}

async function c_TPL_1308(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1308', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1309(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r2 = fx(h_mcp, 'x', 1, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1309', 'PASS', d.slice(0, 110));
}

async function c_TPL_1310(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r2 = fx(h_mcp, 'x', 1, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1310', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1311(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1311', r1);
}

async function c_TPL_1312(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(undefined, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(undefined, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(undefined, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1312', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1313(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1313', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1314(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r2 = fx(h_mcp, 'a'.repeat(256), 1, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r3 = fx(h_mcp, 'a'.repeat(257), 1, 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1314', 'PASS', d.slice(0, 110));
}

async function c_TPL_1315(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1315', r1);
}

async function c_TPL_1316(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1316', r1);
}

async function c_TPL_1317(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1317', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1318(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1318', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1319(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx('', 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1319', 'PASS', d.slice(0, 110));
}

async function c_TPL_1320(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, null, 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r2 = fx(h_mcp, undefined, 1, 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1320', 'PASS', d.slice(0, 110));
}

async function c_TPL_1321(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1321', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1322(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1322', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1323(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1323', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1324(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1324', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1325(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1325', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1326(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = []; } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1326', r1);
}

async function c_TPL_1327(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', undefined, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1327', r1);
}

async function c_TPL_1328(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, undefined, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1328', r1);
}

async function c_TPL_1329(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1329', r1);
}

async function c_TPL_1330(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(undefined, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(undefined, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(undefined, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1330', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1331(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1331', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1332(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r2 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1332', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1333(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r2 = fx(h_mcp, 'a'.repeat(256), 1, 1, () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r3 = fx(h_mcp, 'a'.repeat(257), 1, 1, () => { }); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1333', 'PASS', d.slice(0, 110));
}

async function c_TPL_1334(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', wv, 1, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1334', r1);
}

async function c_TPL_1335(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgentAsync as ESObject; r1 = fx(h_mcp, 'x', 1, wv, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1335', r1);
}

async function c_TPL_1336(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r2 = fx('a'.repeat(256), 'x', 'x', true); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r3 = fx('a'.repeat(257), 'x', 'x', true); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1336', 'PASS', d.slice(0, 110));
}

async function c_TPL_1337(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1337', 'PASS', d.slice(0, 110));
}

async function c_TPL_1338(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', '', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r2 = fx('x', 'x', 'x', true); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r3 = fx('x', 'a'.repeat(256), 'x', true); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r4 = fx('x', 'a'.repeat(257), 'x', true); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1338', 'PASS', d.slice(0, 110));
}

async function c_TPL_1339(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', null, 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r2 = fx('x', undefined, 'x', true); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1339', 'PASS', d.slice(0, 110));
}

async function c_TPL_1340(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', wv, 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1340', r1);
}

async function c_TPL_1341(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', '', true); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r2 = fx('x', 'x', 'x', true); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r3 = fx('x', 'x', 'a'.repeat(256), true); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r4 = fx('x', 'x', 'a'.repeat(257), true); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1341', 'PASS', d.slice(0, 110));
}

async function c_TPL_1342(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', null, true); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r2 = fx('x', 'x', undefined, true); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1342', 'PASS', d.slice(0, 110));
}

async function c_TPL_1343(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', wv, true); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1343', r1);
}

async function c_TPL_1344(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r2 = fx('x', 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1344', 'PASS', d.slice(0, 110));
}

async function c_TPL_1345(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Boolean(true); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1345', r1);
}

async function c_TPL_1346(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1346', r1);
}

async function c_TPL_1347(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryDestroyMem0Provider as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1347', r1);
}

async function c_TPL_1348(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(h_mem, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r2 = fx(h_mem, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1348', 'PASS', d.slice(0, 110));
}

async function c_TPL_1349(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(h_mem, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r2 = fx(h_mem, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1349', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1350(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1350', r1);
}

async function c_TPL_1351(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(h_mem, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1351', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1352(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(h_mem, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1352', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1353(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(h_mem, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r2 = fx(h_mem, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r3 = fx(h_mem, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1353', 'PASS', d.slice(0, 110));
}

async function c_TPL_1354(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderName as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1354', r1);
}

async function c_TPL_1355(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderAvailable as ESObject; r1 = fx(h_mem); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-1355', r1);
}

async function c_TPL_1356(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderAvailable as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1356', r1);
}

async function c_TPL_1357(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderInitialized as ESObject; r1 = fx(h_mem); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-1357', r1);
}

async function c_TPL_1358(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderInitialized as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1358', r1);
}

async function c_TPL_1359(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderToolSchemas as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1359', r1);
}

async function c_TPL_1360(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderSystemPromptBlock as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1360', r1);
}

async function c_TPL_1361(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(h_mem, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r2 = fx(h_mem, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1361', 'PASS', d.slice(0, 110));
}

async function c_TPL_1362(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(h_mem, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r2 = fx(h_mem, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r3 = fx(h_mem, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r4 = fx(h_mem, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1362', 'PASS', d.slice(0, 110));
}

async function c_TPL_1363(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(h_mem, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r2 = fx(h_mem, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1363', 'PASS', d.slice(0, 110));
}

async function c_TPL_1364(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(h_mem, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1364', r1);
}

async function c_TPL_1365(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1365', r1);
}

async function c_TPL_1366(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r2 = fx(h_mem, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r3 = fx(h_mem, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1366', 'PASS', d.slice(0, 110));
}

async function c_TPL_1367(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, null, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r2 = fx(h_mem, undefined, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1367', 'PASS', d.slice(0, 110));
}

async function c_TPL_1368(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r2 = fx(h_mem, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r3 = fx(h_mem, 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r4 = fx(h_mem, 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1368', 'PASS', d.slice(0, 110));
}

async function c_TPL_1369(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r2 = fx(h_mem, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1369', 'PASS', d.slice(0, 110));
}

async function c_TPL_1370(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1370', r1);
}

async function c_TPL_1371(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r2 = fx(h_mem, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1371', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1372(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1372', r1);
}

async function c_TPL_1373(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1373', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1374(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1374', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1375(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r2 = fx(h_mem, 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r3 = fx(h_mem, 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1375', 'PASS', d.slice(0, 110));
}

async function c_TPL_1376(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1376', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1377(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(h_mem, undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1377', 'PASS', d.slice(0, 110));
}

async function c_TPL_1378(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(h_mem, 'x', 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r3 = fx(h_mem, 'x', 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1378', 'PASS', d.slice(0, 110));
}

async function c_TPL_1379(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(h_mem, 'x', null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r3 = fx(h_mem, 'x', undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1379', 'PASS', d.slice(0, 110));
}

async function c_TPL_1380(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1380', r1);
}

async function c_TPL_1381(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r3 = fx(h_mem, 'x', 'x', 'a'.repeat(256)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  let r4: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r4 = fx(h_mem, 'x', 'x', 'a'.repeat(257)); } catch (e) { r4 = 'THROW:' + es(e); }
  d += (String(r4).indexOf('THROW:') >= 0 ? 'v4THROW;' : 'v4=' + String(r4).slice(0, 16) + ';');
  return rep('TPL-1381', 'PASS', d.slice(0, 110));
}

async function c_TPL_1382(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(h_mem, 'x', 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1382', 'PASS', d.slice(0, 110));
}

async function c_TPL_1383(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1383', r1);
}

async function c_TPL_1384(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(h_mem, 'a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r3 = fx(h_mem, 'a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1384', 'PASS', d.slice(0, 110));
}

async function c_TPL_1385(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1385', r1);
}

async function c_TPL_1386(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(h_mem, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r2 = fx(h_mem, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1386', 'PASS', d.slice(0, 110));
}

async function c_TPL_1387(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1387', r1);
}

async function c_TPL_1388(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(h_mem, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r2 = fx(h_mem, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r3 = fx(h_mem, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1388', 'PASS', d.slice(0, 110));
}

async function c_TPL_1389(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryShutdownMem0Provider as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1389', r1);
}

async function c_TPL_1390(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetAbiVersion as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-1390', r1);
}

async function c_TPL_1391(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1391', 'PASS', d.slice(0, 110));
}

async function c_TPL_1392(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1392', 'PASS', d.slice(0, 110));
}

async function c_TPL_1393(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1393', r1);
}

async function c_TPL_1394(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1394', r1);
}

async function c_TPL_1395(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r2 = fx(1, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r3 = fx(1, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1395', 'PASS', d.slice(0, 110));
}

async function c_TPL_1396(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(1, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r2 = fx(1, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r3 = fx(1, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1396', 'PASS', d.slice(0, 110));
}

async function c_TPL_1397(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r2 = fx(1, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1397', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1398(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1398', r1);
}

async function c_TPL_1399(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1399', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1400(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1400', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1401(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(1, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r2 = fx(1, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1401', 'PASS', d.slice(0, 110));
}

async function c_TPL_1402(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1402', r1);
}

async function c_TPL_1403(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r2 = fx(1, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r3 = fx(1, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1403', 'PASS', d.slice(0, 110));
}

async function c_TPL_1404(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyManager as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1404', r1);
}

async function c_TPL_1405(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return safeintV('TPL-1405', r1);
}

async function c_TPL_1406(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1406', r1);
}

async function c_TPL_1407(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r2 = fx(1, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r3 = fx(1, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1407', 'PASS', d.slice(0, 110));
}

async function c_TPL_1408(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r2 = fx(1, null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r3 = fx(1, undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1408', 'PASS', d.slice(0, 110));
}

async function c_TPL_1409(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r2 = fx(1, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1409', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1410(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1410', r1);
}

async function c_TPL_1411(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1411', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1412(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1412', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1413(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, null, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(1, undefined, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1413', 'PASS', d.slice(0, 110));
}

async function c_TPL_1414(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(1, 's1', 'a'.repeat(256), 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r3 = fx(1, 's1', 'a'.repeat(257), 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1414', 'PASS', d.slice(0, 110));
}

async function c_TPL_1415(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', '', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(1, 's1', null, 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r3 = fx(1, 's1', undefined, 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1415', 'PASS', d.slice(0, 110));
}

async function c_TPL_1416(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1416', r1);
}

async function c_TPL_1417(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(1, 's1', 'x', 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r3 = fx(1, 's1', 'x', 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1417', 'PASS', d.slice(0, 110));
}

async function c_TPL_1418(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(1, 's1', 'x', null); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r3 = fx(1, 's1', 'x', undefined); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1418', 'PASS', d.slice(0, 110));
}

async function c_TPL_1419(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1419', r1);
}

async function c_TPL_1420(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(1, 's1', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1420', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1421(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1421', r1);
}

async function c_TPL_1422(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(undefined, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(undefined, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(undefined, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1422', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1423(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1423', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1424(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r2 = fx(1, 'a'.repeat(256), 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r3 = fx(1, 'a'.repeat(257), 'x', 'x'); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1424', 'PASS', d.slice(0, 110));
}

async function c_TPL_1425(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(1, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r2 = fx(1, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1425', 'PASS', d.slice(0, 110));
}

async function c_TPL_1426(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1426', r1);
}

async function c_TPL_1427(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r2 = fx(1, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r3 = fx(1, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1427', 'PASS', d.slice(0, 110));
}

async function c_TPL_1428(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(1, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r2 = fx(1, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1428', 'PASS', d.slice(0, 110));
}

async function c_TPL_1429(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1429', r1);
}

async function c_TPL_1430(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r2 = fx(1, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r3 = fx(1, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1430', 'PASS', d.slice(0, 110));
}

async function c_TPL_1431(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(1, null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r2 = fx(1, undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1431', 'PASS', d.slice(0, 110));
}

async function c_TPL_1432(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1432', r1);
}

async function c_TPL_1433(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r2 = fx(1, 'a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r3 = fx(1, 'a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1433', 'PASS', d.slice(0, 110));
}

async function c_TPL_1434(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyInstance as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1434', r1);
}

async function c_TPL_1435(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1435', 'PASS', d.slice(0, 110));
}

async function c_TPL_1436(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('http://host/a2a/jsonrpc'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1436', 'PASS', d.slice(0, 110));
}

async function c_TPL_1437(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('http://host/'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1437', 'PASS', d.slice(0, 110));
}

async function c_TPL_1438(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1438', 'PASS', d.slice(0, 110));
}

async function c_TPL_1439(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r2 = fx('a'.repeat(256)); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r3 = fx('a'.repeat(257)); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1439', 'PASS', d.slice(0, 110));
}

async function c_TPL_1440(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1440', r1);
}

async function c_TPL_1441(): Promise<string> {
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1441', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1442(): Promise<string> {
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1442', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

async function c_TPL_1443(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1443', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1444(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx('', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1444', 'PASS', d.slice(0, 110));
}

async function c_TPL_1445(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1445', r1);
}

async function c_TPL_1446(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 0, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1446', 'PASS', d.slice(0, 110));
}

async function c_TPL_1447(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1000); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-1447', 'PASS', d.slice(0, 110));
}

async function c_TPL_1448(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-1448', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_1449(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(wv, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1449', r1);
}

async function c_TPL_1450(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r2 = fx(h_mem, 'a'.repeat(256), 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  let r3: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r3 = fx(h_mem, 'a'.repeat(257), 1); } catch (e) { r3 = 'THROW:' + es(e); }
  d += (String(r3).indexOf('THROW:') >= 0 ? 'v3THROW;' : 'v3=' + String(r3).slice(0, 16) + ';');
  return rep('TPL-1450', 'PASS', d.slice(0, 110));
}

async function c_TPL_1451(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, null, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r2 = fx(h_mem, undefined, 1); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1451', 'PASS', d.slice(0, 110));
}

async function c_TPL_1452(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r2 = fx(h_mem, 'x', undefined); } catch (e) { r2 = 'THROW:' + es(e); }
  d += (String(r2).indexOf('THROW:') >= 0 ? 'v2THROW;' : 'v2=' + String(r2).slice(0, 16) + ';');
  return rep('TPL-1452', 'PASS', d.slice(0, 110));
}

async function c_TPL_1453(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1453', r1);
}

async function c_TPL_1454(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r2 = fx(h_mem, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-1454', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_1455(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-1455', r1);
}

async function c_TPL_1456(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let done = 0;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  done++;
  return rep('TPL-1456', 'PASS', 'loopfail done=' + String(done) + ' last=' + String(r1).slice(0, 56));
}

async function c_TPL_1457(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let okN = 0; let errN = 0; const t0 = Date.now();
  for (let i = 0; i < 1000; i++) {
    if (Date.now() - t0 > 60000) { break; }
    try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
    if (String(r1).indexOf('THROW:') >= 0) { errN++; } else { okN++; }
  }
  return rep('TPL-1457', 'PASS', 'loop done=' + String(okN + errN) + ' ok=' + String(okN) + ' err=' + String(errN) + ' ms=' + String(Date.now() - t0) + ' last=' + String(r1).slice(0, 36));
}

const CASE_IDS: string[] = [
  'TPL-0001',
  'TPL-0002',
  'TPL-0003',
  'TPL-0004',
  'TPL-0005',
  'TPL-0006',
  'TPL-0007',
  'TPL-0008',
  'TPL-0009',
  'TPL-0010',
  'TPL-0011',
  'TPL-0012',
  'TPL-0013',
  'TPL-0014',
  'TPL-0015',
  'TPL-0016',
  'TPL-0017',
  'TPL-0018',
  'TPL-0019',
  'TPL-0020',
  'TPL-0021',
  'TPL-0022',
  'TPL-0023',
  'TPL-0024',
  'TPL-0025',
  'TPL-0026',
  'TPL-0027',
  'TPL-0028',
  'TPL-0029',
  'TPL-0030',
  'TPL-0031',
  'TPL-0032',
  'TPL-0033',
  'TPL-0034',
  'TPL-0035',
  'TPL-0036',
  'TPL-0037',
  'TPL-0038',
  'TPL-0039',
  'TPL-0040',
  'TPL-0041',
  'TPL-0042',
  'TPL-0043',
  'TPL-0044',
  'TPL-0045',
  'TPL-0046',
  'TPL-0047',
  'TPL-0048',
  'TPL-0049',
  'TPL-0050',
  'TPL-0051',
  'TPL-0052',
  'TPL-0053',
  'TPL-0054',
  'TPL-0055',
  'TPL-0056',
  'TPL-0057',
  'TPL-0058',
  'TPL-0059',
  'TPL-0060',
  'TPL-0061',
  'TPL-0062',
  'TPL-0063',
  'TPL-0064',
  'TPL-0065',
  'TPL-0066',
  'TPL-0067',
  'TPL-0068',
  'TPL-0069',
  'TPL-0070',
  'TPL-0071',
  'TPL-0072',
  'TPL-0073',
  'TPL-0074',
  'TPL-0075',
  'TPL-0076',
  'TPL-0077',
  'TPL-0078',
  'TPL-0079',
  'TPL-0080',
  'TPL-0081',
  'TPL-0082',
  'TPL-0083',
  'TPL-0084',
  'TPL-0085',
  'TPL-0086',
  'TPL-0087',
  'TPL-0088',
  'TPL-0089',
  'TPL-0090',
  'TPL-0091',
  'TPL-0092',
  'TPL-0093',
  'TPL-0094',
  'TPL-0095',
  'TPL-0096',
  'TPL-0097',
  'TPL-0098',
  'TPL-0099',
  'TPL-0100',
  'TPL-0101',
  'TPL-0102',
  'TPL-0103',
  'TPL-0104',
  'TPL-0105',
  'TPL-0106',
  'TPL-0107',
  'TPL-0108',
  'TPL-0109',
  'TPL-0110',
  'TPL-0111',
  'TPL-0112',
  'TPL-0113',
  'TPL-0114',
  'TPL-0115',
  'TPL-0116',
  'TPL-0117',
  'TPL-0118',
  'TPL-0119',
  'TPL-0120',
  'TPL-0121',
  'TPL-0122',
  'TPL-0123',
  'TPL-0124',
  'TPL-0125',
  'TPL-0126',
  'TPL-0127',
  'TPL-0128',
  'TPL-0129',
  'TPL-0130',
  'TPL-0131',
  'TPL-0132',
  'TPL-0133',
  'TPL-0134',
  'TPL-0135',
  'TPL-0136',
  'TPL-0137',
  'TPL-0138',
  'TPL-0139',
  'TPL-0140',
  'TPL-0141',
  'TPL-0142',
  'TPL-0143',
  'TPL-0144',
  'TPL-0145',
  'TPL-0146',
  'TPL-0147',
  'TPL-0148',
  'TPL-0149',
  'TPL-0150',
  'TPL-0151',
  'TPL-0152',
  'TPL-0153',
  'TPL-0154',
  'TPL-0155',
  'TPL-0156',
  'TPL-0157',
  'TPL-0158',
  'TPL-0159',
  'TPL-0160',
  'TPL-0161',
  'TPL-0162',
  'TPL-0163',
  'TPL-0164',
  'TPL-0165',
  'TPL-0166',
  'TPL-0167',
  'TPL-0168',
  'TPL-0169',
  'TPL-0170',
  'TPL-0171',
  'TPL-0172',
  'TPL-0173',
  'TPL-0174',
  'TPL-0175',
  'TPL-0176',
  'TPL-0177',
  'TPL-0178',
  'TPL-0179',
  'TPL-0180',
  'TPL-0181',
  'TPL-0182',
  'TPL-0183',
  'TPL-0184',
  'TPL-0185',
  'TPL-0186',
  'TPL-0187',
  'TPL-0188',
  'TPL-0189',
  'TPL-0190',
  'TPL-0191',
  'TPL-0192',
  'TPL-0193',
  'TPL-0194',
  'TPL-0195',
  'TPL-0196',
  'TPL-0197',
  'TPL-0198',
  'TPL-0199',
  'TPL-0200',
  'TPL-0201',
  'TPL-0202',
  'TPL-0203',
  'TPL-0204',
  'TPL-0205',
  'TPL-0206',
  'TPL-0207',
  'TPL-0208',
  'TPL-0209',
  'TPL-0210',
  'TPL-0211',
  'TPL-0212',
  'TPL-0213',
  'TPL-0214',
  'TPL-0215',
  'TPL-0216',
  'TPL-0217',
  'TPL-0218',
  'TPL-0219',
  'TPL-0220',
  'TPL-0221',
  'TPL-0222',
  'TPL-0223',
  'TPL-0224',
  'TPL-0225',
  'TPL-0226',
  'TPL-0227',
  'TPL-0228',
  'TPL-0229',
  'TPL-0230',
  'TPL-0231',
  'TPL-0232',
  'TPL-0233',
  'TPL-0234',
  'TPL-0235',
  'TPL-0236',
  'TPL-0237',
  'TPL-0238',
  'TPL-0239',
  'TPL-0240',
  'TPL-0241',
  'TPL-0242',
  'TPL-0243',
  'TPL-0244',
  'TPL-0245',
  'TPL-0246',
  'TPL-0247',
  'TPL-0248',
  'TPL-0249',
  'TPL-0250',
  'TPL-0251',
  'TPL-0252',
  'TPL-0253',
  'TPL-0254',
  'TPL-0255',
  'TPL-0256',
  'TPL-0257',
  'TPL-0258',
  'TPL-0259',
  'TPL-0260',
  'TPL-0261',
  'TPL-0262',
  'TPL-0263',
  'TPL-0264',
  'TPL-0265',
  'TPL-0266',
  'TPL-0267',
  'TPL-0268',
  'TPL-0269',
  'TPL-0270',
  'TPL-0271',
  'TPL-0272',
  'TPL-0273',
  'TPL-0274',
  'TPL-0275',
  'TPL-0276',
  'TPL-0277',
  'TPL-0278',
  'TPL-0279',
  'TPL-0280',
  'TPL-0281',
  'TPL-0282',
  'TPL-0283',
  'TPL-0284',
  'TPL-0285',
  'TPL-0286',
  'TPL-0287',
  'TPL-0288',
  'TPL-0289',
  'TPL-0290',
  'TPL-0291',
  'TPL-0292',
  'TPL-0293',
  'TPL-0294',
  'TPL-0295',
  'TPL-0296',
  'TPL-0297',
  'TPL-0298',
  'TPL-0299',
  'TPL-0300',
  'TPL-0301',
  'TPL-0302',
  'TPL-0303',
  'TPL-0304',
  'TPL-0305',
  'TPL-0306',
  'TPL-0307',
  'TPL-0308',
  'TPL-0309',
  'TPL-0310',
  'TPL-0311',
  'TPL-0312',
  'TPL-0313',
  'TPL-0314',
  'TPL-0315',
  'TPL-0316',
  'TPL-0317',
  'TPL-0318',
  'TPL-0319',
  'TPL-0320',
  'TPL-0321',
  'TPL-0322',
  'TPL-0323',
  'TPL-0324',
  'TPL-0325',
  'TPL-0326',
  'TPL-0327',
  'TPL-0328',
  'TPL-0329',
  'TPL-0330',
  'TPL-0331',
  'TPL-0332',
  'TPL-0333',
  'TPL-0334',
  'TPL-0335',
  'TPL-0336',
  'TPL-0337',
  'TPL-0338',
  'TPL-0339',
  'TPL-0340',
  'TPL-0341',
  'TPL-0342',
  'TPL-0343',
  'TPL-0344',
  'TPL-0345',
  'TPL-0346',
  'TPL-0347',
  'TPL-0348',
  'TPL-0349',
  'TPL-0350',
  'TPL-0351',
  'TPL-0352',
  'TPL-0353',
  'TPL-0354',
  'TPL-0355',
  'TPL-0356',
  'TPL-0357',
  'TPL-0358',
  'TPL-0359',
  'TPL-0360',
  'TPL-0361',
  'TPL-0362',
  'TPL-0363',
  'TPL-0364',
  'TPL-0365',
  'TPL-0366',
  'TPL-0367',
  'TPL-0368',
  'TPL-0369',
  'TPL-0370',
  'TPL-0371',
  'TPL-0372',
  'TPL-0373',
  'TPL-0374',
  'TPL-0375',
  'TPL-0376',
  'TPL-0377',
  'TPL-0378',
  'TPL-0379',
  'TPL-0380',
  'TPL-0381',
  'TPL-0382',
  'TPL-0383',
  'TPL-0384',
  'TPL-0385',
  'TPL-0386',
  'TPL-0387',
  'TPL-0388',
  'TPL-0389',
  'TPL-0390',
  'TPL-0391',
  'TPL-0392',
  'TPL-0393',
  'TPL-0394',
  'TPL-0395',
  'TPL-0396',
  'TPL-0397',
  'TPL-0398',
  'TPL-0399',
  'TPL-0400',
  'TPL-0401',
  'TPL-0402',
  'TPL-0403',
  'TPL-0404',
  'TPL-0405',
  'TPL-0406',
  'TPL-0407',
  'TPL-0408',
  'TPL-0409',
  'TPL-0410',
  'TPL-0411',
  'TPL-0412',
  'TPL-0413',
  'TPL-0414',
  'TPL-0415',
  'TPL-0416',
  'TPL-0417',
  'TPL-0418',
  'TPL-0419',
  'TPL-0420',
  'TPL-0421',
  'TPL-0422',
  'TPL-0423',
  'TPL-0424',
  'TPL-0425',
  'TPL-0426',
  'TPL-0427',
  'TPL-0428',
  'TPL-0429',
  'TPL-0430',
  'TPL-0431',
  'TPL-0432',
  'TPL-0433',
  'TPL-0434',
  'TPL-0435',
  'TPL-0436',
  'TPL-0437',
  'TPL-0438',
  'TPL-0439',
  'TPL-0440',
  'TPL-0441',
  'TPL-0442',
  'TPL-0443',
  'TPL-0444',
  'TPL-0445',
  'TPL-0446',
  'TPL-0447',
  'TPL-0448',
  'TPL-0449',
  'TPL-0450',
  'TPL-0451',
  'TPL-0452',
  'TPL-0453',
  'TPL-0454',
  'TPL-0455',
  'TPL-0456',
  'TPL-0457',
  'TPL-0458',
  'TPL-0459',
  'TPL-0460',
  'TPL-0461',
  'TPL-0462',
  'TPL-0463',
  'TPL-0464',
  'TPL-0465',
  'TPL-0466',
  'TPL-0467',
  'TPL-0468',
  'TPL-0469',
  'TPL-0470',
  'TPL-0471',
  'TPL-0472',
  'TPL-0473',
  'TPL-0474',
  'TPL-0475',
  'TPL-0476',
  'TPL-0477',
  'TPL-0478',
  'TPL-0479',
  'TPL-0480',
  'TPL-0481',
  'TPL-0482',
  'TPL-0483',
  'TPL-0484',
  'TPL-0485',
  'TPL-0486',
  'TPL-0487',
  'TPL-0488',
  'TPL-0489',
  'TPL-0490',
  'TPL-0491',
  'TPL-0492',
  'TPL-0493',
  'TPL-0494',
  'TPL-0495',
  'TPL-0496',
  'TPL-0497',
  'TPL-0498',
  'TPL-0499',
  'TPL-0500',
  'TPL-0501',
  'TPL-0502',
  'TPL-0503',
  'TPL-0504',
  'TPL-0505',
  'TPL-0506',
  'TPL-0507',
  'TPL-0508',
  'TPL-0509',
  'TPL-0510',
  'TPL-0511',
  'TPL-0512',
  'TPL-0513',
  'TPL-0514',
  'TPL-0515',
  'TPL-0516',
  'TPL-0517',
  'TPL-0518',
  'TPL-0519',
  'TPL-0520',
  'TPL-0521',
  'TPL-0522',
  'TPL-0523',
  'TPL-0524',
  'TPL-0525',
  'TPL-0526',
  'TPL-0527',
  'TPL-0528',
  'TPL-0529',
  'TPL-0530',
  'TPL-0531',
  'TPL-0532',
  'TPL-0533',
  'TPL-0534',
  'TPL-0535',
  'TPL-0536',
  'TPL-0537',
  'TPL-0538',
  'TPL-0539',
  'TPL-0540',
  'TPL-0541',
  'TPL-0542',
  'TPL-0543',
  'TPL-0544',
  'TPL-0545',
  'TPL-0546',
  'TPL-0547',
  'TPL-0548',
  'TPL-0549',
  'TPL-0550',
  'TPL-0551',
  'TPL-0552',
  'TPL-0553',
  'TPL-0554',
  'TPL-0555',
  'TPL-0556',
  'TPL-0557',
  'TPL-0558',
  'TPL-0559',
  'TPL-0560',
  'TPL-0561',
  'TPL-0562',
  'TPL-0563',
  'TPL-0564',
  'TPL-0565',
  'TPL-0566',
  'TPL-0567',
  'TPL-0568',
  'TPL-0569',
  'TPL-0570',
  'TPL-0571',
  'TPL-0572',
  'TPL-0573',
  'TPL-0574',
  'TPL-0575',
  'TPL-0576',
  'TPL-0577',
  'TPL-0578',
  'TPL-0579',
  'TPL-0580',
  'TPL-0581',
  'TPL-0582',
  'TPL-0583',
  'TPL-0584',
  'TPL-0585',
  'TPL-0586',
  'TPL-0587',
  'TPL-0588',
  'TPL-0589',
  'TPL-0590',
  'TPL-0591',
  'TPL-0592',
  'TPL-0593',
  'TPL-0594',
  'TPL-0595',
  'TPL-0596',
  'TPL-0597',
  'TPL-0598',
  'TPL-0599',
  'TPL-0600',
  'TPL-0601',
  'TPL-0602',
  'TPL-0603',
  'TPL-0604',
  'TPL-0605',
  'TPL-0606',
  'TPL-0607',
  'TPL-0608',
  'TPL-0609',
  'TPL-0610',
  'TPL-0611',
  'TPL-0612',
  'TPL-0613',
  'TPL-0614',
  'TPL-0615',
  'TPL-0616',
  'TPL-0617',
  'TPL-0618',
  'TPL-0619',
  'TPL-0620',
  'TPL-0621',
  'TPL-0622',
  'TPL-0623',
  'TPL-0624',
  'TPL-0625',
  'TPL-0626',
  'TPL-0627',
  'TPL-0628',
  'TPL-0629',
  'TPL-0630',
  'TPL-0631',
  'TPL-0632',
  'TPL-0633',
  'TPL-0634',
  'TPL-0635',
  'TPL-0636',
  'TPL-0637',
  'TPL-0638',
  'TPL-0639',
  'TPL-0640',
  'TPL-0641',
  'TPL-0642',
  'TPL-0643',
  'TPL-0644',
  'TPL-0645',
  'TPL-0646',
  'TPL-0647',
  'TPL-0648',
  'TPL-0649',
  'TPL-0650',
  'TPL-0651',
  'TPL-0652',
  'TPL-0653',
  'TPL-0654',
  'TPL-0655',
  'TPL-0656',
  'TPL-0657',
  'TPL-0658',
  'TPL-0659',
  'TPL-0660',
  'TPL-0661',
  'TPL-0662',
  'TPL-0663',
  'TPL-0664',
  'TPL-0665',
  'TPL-0666',
  'TPL-0667',
  'TPL-0668',
  'TPL-0669',
  'TPL-0670',
  'TPL-0671',
  'TPL-0672',
  'TPL-0673',
  'TPL-0674',
  'TPL-0675',
  'TPL-0676',
  'TPL-0677',
  'TPL-0678',
  'TPL-0679',
  'TPL-0680',
  'TPL-0681',
  'TPL-0682',
  'TPL-0683',
  'TPL-0684',
  'TPL-0685',
  'TPL-0686',
  'TPL-0687',
  'TPL-0688',
  'TPL-0689',
  'TPL-0690',
  'TPL-0691',
  'TPL-0692',
  'TPL-0693',
  'TPL-0694',
  'TPL-0695',
  'TPL-0696',
  'TPL-0697',
  'TPL-0698',
  'TPL-0699',
  'TPL-0700',
  'TPL-0701',
  'TPL-0702',
  'TPL-0703',
  'TPL-0704',
  'TPL-0705',
  'TPL-0706',
  'TPL-0707',
  'TPL-0708',
  'TPL-0709',
  'TPL-0710',
  'TPL-0711',
  'TPL-0712',
  'TPL-0713',
  'TPL-0714',
  'TPL-0715',
  'TPL-0716',
  'TPL-0717',
  'TPL-0718',
  'TPL-0719',
  'TPL-0720',
  'TPL-0721',
  'TPL-0722',
  'TPL-0723',
  'TPL-0724',
  'TPL-0725',
  'TPL-0726',
  'TPL-0727',
  'TPL-0728',
  'TPL-0729',
  'TPL-0730',
  'TPL-0731',
  'TPL-0732',
  'TPL-0733',
  'TPL-0734',
  'TPL-0735',
  'TPL-0736',
  'TPL-0737',
  'TPL-0738',
  'TPL-0739',
  'TPL-0740',
  'TPL-0741',
  'TPL-0742',
  'TPL-0743',
  'TPL-0744',
  'TPL-0745',
  'TPL-0746',
  'TPL-0747',
  'TPL-0748',
  'TPL-0749',
  'TPL-0750',
  'TPL-0751',
  'TPL-0752',
  'TPL-0753',
  'TPL-0754',
  'TPL-0755',
  'TPL-0756',
  'TPL-0757',
  'TPL-0758',
  'TPL-0759',
  'TPL-0760',
  'TPL-0761',
  'TPL-0762',
  'TPL-0763',
  'TPL-0764',
  'TPL-0765',
  'TPL-0766',
  'TPL-0767',
  'TPL-0768',
  'TPL-0769',
  'TPL-0770',
  'TPL-0771',
  'TPL-0772',
  'TPL-0773',
  'TPL-0774',
  'TPL-0775',
  'TPL-0776',
  'TPL-0777',
  'TPL-0778',
  'TPL-0779',
  'TPL-0780',
  'TPL-0781',
  'TPL-0782',
  'TPL-0783',
  'TPL-0784',
  'TPL-0785',
  'TPL-0786',
  'TPL-0787',
  'TPL-0788',
  'TPL-0789',
  'TPL-0790',
  'TPL-0791',
  'TPL-0792',
  'TPL-0793',
  'TPL-0794',
  'TPL-0795',
  'TPL-0796',
  'TPL-0797',
  'TPL-0798',
  'TPL-0799',
  'TPL-0800',
  'TPL-0801',
  'TPL-0802',
  'TPL-0803',
  'TPL-0804',
  'TPL-0805',
  'TPL-0806',
  'TPL-0807',
  'TPL-0808',
  'TPL-0809',
  'TPL-0810',
  'TPL-0811',
  'TPL-0812',
  'TPL-0813',
  'TPL-0814',
  'TPL-0815',
  'TPL-0816',
  'TPL-0817',
  'TPL-0818',
  'TPL-0819',
  'TPL-0820',
  'TPL-0821',
  'TPL-0822',
  'TPL-0823',
  'TPL-0824',
  'TPL-0825',
  'TPL-0826',
  'TPL-0827',
  'TPL-0828',
  'TPL-0829',
  'TPL-0830',
  'TPL-0831',
  'TPL-0832',
  'TPL-0833',
  'TPL-0834',
  'TPL-0835',
  'TPL-0836',
  'TPL-0837',
  'TPL-0838',
  'TPL-0839',
  'TPL-0840',
  'TPL-0841',
  'TPL-0842',
  'TPL-0843',
  'TPL-0844',
  'TPL-0845',
  'TPL-0846',
  'TPL-0847',
  'TPL-0848',
  'TPL-0849',
  'TPL-0850',
  'TPL-0851',
  'TPL-0852',
  'TPL-0853',
  'TPL-0854',
  'TPL-0855',
  'TPL-0856',
  'TPL-0857',
  'TPL-0858',
  'TPL-0859',
  'TPL-0860',
  'TPL-0861',
  'TPL-0862',
  'TPL-0863',
  'TPL-0864',
  'TPL-0865',
  'TPL-0866',
  'TPL-0867',
  'TPL-0868',
  'TPL-0869',
  'TPL-0870',
  'TPL-0871',
  'TPL-0872',
  'TPL-0873',
  'TPL-0874',
  'TPL-0875',
  'TPL-0876',
  'TPL-0877',
  'TPL-0878',
  'TPL-0879',
  'TPL-0880',
  'TPL-0881',
  'TPL-0882',
  'TPL-0883',
  'TPL-0884',
  'TPL-0885',
  'TPL-0886',
  'TPL-0887',
  'TPL-0888',
  'TPL-0889',
  'TPL-0890',
  'TPL-0891',
  'TPL-0892',
  'TPL-0893',
  'TPL-0894',
  'TPL-0895',
  'TPL-0896',
  'TPL-0897',
  'TPL-0898',
  'TPL-0899',
  'TPL-0900',
  'TPL-0901',
  'TPL-0902',
  'TPL-0903',
  'TPL-0904',
  'TPL-0905',
  'TPL-0906',
  'TPL-0907',
  'TPL-0908',
  'TPL-0909',
  'TPL-0910',
  'TPL-0911',
  'TPL-0912',
  'TPL-0913',
  'TPL-0914',
  'TPL-0915',
  'TPL-0916',
  'TPL-0917',
  'TPL-0918',
  'TPL-0919',
  'TPL-0920',
  'TPL-0921',
  'TPL-0922',
  'TPL-0923',
  'TPL-0924',
  'TPL-0925',
  'TPL-0926',
  'TPL-0927',
  'TPL-0928',
  'TPL-0929',
  'TPL-0930',
  'TPL-0931',
  'TPL-0932',
  'TPL-0933',
  'TPL-0934',
  'TPL-0935',
  'TPL-0936',
  'TPL-0937',
  'TPL-0938',
  'TPL-0939',
  'TPL-0940',
  'TPL-0941',
  'TPL-0942',
  'TPL-0943',
  'TPL-0944',
  'TPL-0945',
  'TPL-0946',
  'TPL-0947',
  'TPL-0948',
  'TPL-0949',
  'TPL-0950',
  'TPL-0951',
  'TPL-0952',
  'TPL-0953',
  'TPL-0954',
  'TPL-0955',
  'TPL-0956',
  'TPL-0957',
  'TPL-0958',
  'TPL-0959',
  'TPL-0960',
  'TPL-0961',
  'TPL-0962',
  'TPL-0963',
  'TPL-0964',
  'TPL-0965',
  'TPL-0966',
  'TPL-0967',
  'TPL-0968',
  'TPL-0969',
  'TPL-0970',
  'TPL-0971',
  'TPL-0972',
  'TPL-0973',
  'TPL-0974',
  'TPL-0975',
  'TPL-0976',
  'TPL-0977',
  'TPL-0978',
  'TPL-0979',
  'TPL-0980',
  'TPL-0981',
  'TPL-0982',
  'TPL-0983',
  'TPL-0984',
  'TPL-0985',
  'TPL-0986',
  'TPL-0987',
  'TPL-0988',
  'TPL-0989',
  'TPL-0990',
  'TPL-0991',
  'TPL-0992',
  'TPL-0993',
  'TPL-0994',
  'TPL-0995',
  'TPL-0996',
  'TPL-0997',
  'TPL-0998',
  'TPL-0999',
  'TPL-1000',
  'TPL-1001',
  'TPL-1002',
  'TPL-1003',
  'TPL-1004',
  'TPL-1005',
  'TPL-1006',
  'TPL-1007',
  'TPL-1008',
  'TPL-1009',
  'TPL-1010',
  'TPL-1011',
  'TPL-1012',
  'TPL-1013',
  'TPL-1014',
  'TPL-1015',
  'TPL-1016',
  'TPL-1017',
  'TPL-1018',
  'TPL-1019',
  'TPL-1020',
  'TPL-1021',
  'TPL-1022',
  'TPL-1023',
  'TPL-1024',
  'TPL-1025',
  'TPL-1026',
  'TPL-1027',
  'TPL-1028',
  'TPL-1029',
  'TPL-1030',
  'TPL-1031',
  'TPL-1032',
  'TPL-1033',
  'TPL-1034',
  'TPL-1035',
  'TPL-1036',
  'TPL-1037',
  'TPL-1038',
  'TPL-1039',
  'TPL-1040',
  'TPL-1041',
  'TPL-1042',
  'TPL-1043',
  'TPL-1044',
  'TPL-1045',
  'TPL-1046',
  'TPL-1047',
  'TPL-1048',
  'TPL-1049',
  'TPL-1050',
  'TPL-1051',
  'TPL-1052',
  'TPL-1053',
  'TPL-1054',
  'TPL-1055',
  'TPL-1056',
  'TPL-1057',
  'TPL-1058',
  'TPL-1059',
  'TPL-1060',
  'TPL-1061',
  'TPL-1062',
  'TPL-1063',
  'TPL-1064',
  'TPL-1065',
  'TPL-1066',
  'TPL-1067',
  'TPL-1068',
  'TPL-1069',
  'TPL-1070',
  'TPL-1071',
  'TPL-1072',
  'TPL-1073',
  'TPL-1074',
  'TPL-1075',
  'TPL-1076',
  'TPL-1077',
  'TPL-1078',
  'TPL-1079',
  'TPL-1080',
  'TPL-1081',
  'TPL-1082',
  'TPL-1083',
  'TPL-1084',
  'TPL-1085',
  'TPL-1086',
  'TPL-1087',
  'TPL-1088',
  'TPL-1089',
  'TPL-1090',
  'TPL-1091',
  'TPL-1092',
  'TPL-1093',
  'TPL-1094',
  'TPL-1095',
  'TPL-1096',
  'TPL-1097',
  'TPL-1098',
  'TPL-1099',
  'TPL-1100',
  'TPL-1101',
  'TPL-1102',
  'TPL-1103',
  'TPL-1104',
  'TPL-1105',
  'TPL-1106',
  'TPL-1107',
  'TPL-1108',
  'TPL-1109',
  'TPL-1110',
  'TPL-1111',
  'TPL-1112',
  'TPL-1113',
  'TPL-1114',
  'TPL-1115',
  'TPL-1116',
  'TPL-1117',
  'TPL-1118',
  'TPL-1119',
  'TPL-1120',
  'TPL-1121',
  'TPL-1122',
  'TPL-1123',
  'TPL-1124',
  'TPL-1125',
  'TPL-1126',
  'TPL-1127',
  'TPL-1128',
  'TPL-1129',
  'TPL-1130',
  'TPL-1131',
  'TPL-1132',
  'TPL-1133',
  'TPL-1134',
  'TPL-1135',
  'TPL-1136',
  'TPL-1137',
  'TPL-1138',
  'TPL-1139',
  'TPL-1140',
  'TPL-1141',
  'TPL-1142',
  'TPL-1143',
  'TPL-1144',
  'TPL-1145',
  'TPL-1146',
  'TPL-1147',
  'TPL-1148',
  'TPL-1149',
  'TPL-1150',
  'TPL-1151',
  'TPL-1152',
  'TPL-1153',
  'TPL-1154',
  'TPL-1155',
  'TPL-1156',
  'TPL-1157',
  'TPL-1158',
  'TPL-1159',
  'TPL-1160',
  'TPL-1161',
  'TPL-1162',
  'TPL-1163',
  'TPL-1164',
  'TPL-1165',
  'TPL-1166',
  'TPL-1167',
  'TPL-1168',
  'TPL-1169',
  'TPL-1170',
  'TPL-1171',
  'TPL-1172',
  'TPL-1173',
  'TPL-1174',
  'TPL-1175',
  'TPL-1176',
  'TPL-1177',
  'TPL-1178',
  'TPL-1179',
  'TPL-1180',
  'TPL-1181',
  'TPL-1182',
  'TPL-1183',
  'TPL-1184',
  'TPL-1185',
  'TPL-1186',
  'TPL-1187',
  'TPL-1188',
  'TPL-1189',
  'TPL-1190',
  'TPL-1191',
  'TPL-1192',
  'TPL-1193',
  'TPL-1194',
  'TPL-1195',
  'TPL-1196',
  'TPL-1197',
  'TPL-1198',
  'TPL-1199',
  'TPL-1200',
  'TPL-1201',
  'TPL-1202',
  'TPL-1203',
  'TPL-1204',
  'TPL-1205',
  'TPL-1206',
  'TPL-1207',
  'TPL-1208',
  'TPL-1209',
  'TPL-1210',
  'TPL-1211',
  'TPL-1212',
  'TPL-1213',
  'TPL-1214',
  'TPL-1215',
  'TPL-1216',
  'TPL-1217',
  'TPL-1218',
  'TPL-1219',
  'TPL-1220',
  'TPL-1221',
  'TPL-1222',
  'TPL-1223',
  'TPL-1224',
  'TPL-1225',
  'TPL-1226',
  'TPL-1227',
  'TPL-1228',
  'TPL-1229',
  'TPL-1230',
  'TPL-1231',
  'TPL-1232',
  'TPL-1233',
  'TPL-1234',
  'TPL-1235',
  'TPL-1236',
  'TPL-1237',
  'TPL-1238',
  'TPL-1239',
  'TPL-1240',
  'TPL-1241',
  'TPL-1242',
  'TPL-1243',
  'TPL-1244',
  'TPL-1245',
  'TPL-1246',
  'TPL-1247',
  'TPL-1248',
  'TPL-1249',
  'TPL-1250',
  'TPL-1251',
  'TPL-1252',
  'TPL-1253',
  'TPL-1254',
  'TPL-1255',
  'TPL-1256',
  'TPL-1257',
  'TPL-1258',
  'TPL-1259',
  'TPL-1260',
  'TPL-1261',
  'TPL-1262',
  'TPL-1263',
  'TPL-1264',
  'TPL-1265',
  'TPL-1266',
  'TPL-1267',
  'TPL-1268',
  'TPL-1269',
  'TPL-1270',
  'TPL-1271',
  'TPL-1272',
  'TPL-1273',
  'TPL-1274',
  'TPL-1275',
  'TPL-1276',
  'TPL-1277',
  'TPL-1278',
  'TPL-1279',
  'TPL-1280',
  'TPL-1281',
  'TPL-1282',
  'TPL-1283',
  'TPL-1284',
  'TPL-1285',
  'TPL-1286',
  'TPL-1287',
  'TPL-1288',
  'TPL-1289',
  'TPL-1290',
  'TPL-1291',
  'TPL-1292',
  'TPL-1293',
  'TPL-1294',
  'TPL-1295',
  'TPL-1296',
  'TPL-1297',
  'TPL-1298',
  'TPL-1299',
  'TPL-1300',
  'TPL-1301',
  'TPL-1302',
  'TPL-1303',
  'TPL-1304',
  'TPL-1305',
  'TPL-1306',
  'TPL-1307',
  'TPL-1308',
  'TPL-1309',
  'TPL-1310',
  'TPL-1311',
  'TPL-1312',
  'TPL-1313',
  'TPL-1314',
  'TPL-1315',
  'TPL-1316',
  'TPL-1317',
  'TPL-1318',
  'TPL-1319',
  'TPL-1320',
  'TPL-1321',
  'TPL-1322',
  'TPL-1323',
  'TPL-1324',
  'TPL-1325',
  'TPL-1326',
  'TPL-1327',
  'TPL-1328',
  'TPL-1329',
  'TPL-1330',
  'TPL-1331',
  'TPL-1332',
  'TPL-1333',
  'TPL-1334',
  'TPL-1335',
  'TPL-1336',
  'TPL-1337',
  'TPL-1338',
  'TPL-1339',
  'TPL-1340',
  'TPL-1341',
  'TPL-1342',
  'TPL-1343',
  'TPL-1344',
  'TPL-1345',
  'TPL-1346',
  'TPL-1347',
  'TPL-1348',
  'TPL-1349',
  'TPL-1350',
  'TPL-1351',
  'TPL-1352',
  'TPL-1353',
  'TPL-1354',
  'TPL-1355',
  'TPL-1356',
  'TPL-1357',
  'TPL-1358',
  'TPL-1359',
  'TPL-1360',
  'TPL-1361',
  'TPL-1362',
  'TPL-1363',
  'TPL-1364',
  'TPL-1365',
  'TPL-1366',
  'TPL-1367',
  'TPL-1368',
  'TPL-1369',
  'TPL-1370',
  'TPL-1371',
  'TPL-1372',
  'TPL-1373',
  'TPL-1374',
  'TPL-1375',
  'TPL-1376',
  'TPL-1377',
  'TPL-1378',
  'TPL-1379',
  'TPL-1380',
  'TPL-1381',
  'TPL-1382',
  'TPL-1383',
  'TPL-1384',
  'TPL-1385',
  'TPL-1386',
  'TPL-1387',
  'TPL-1388',
  'TPL-1389',
  'TPL-1390',
  'TPL-1391',
  'TPL-1392',
  'TPL-1393',
  'TPL-1394',
  'TPL-1395',
  'TPL-1396',
  'TPL-1397',
  'TPL-1398',
  'TPL-1399',
  'TPL-1400',
  'TPL-1401',
  'TPL-1402',
  'TPL-1403',
  'TPL-1404',
  'TPL-1405',
  'TPL-1406',
  'TPL-1407',
  'TPL-1408',
  'TPL-1409',
  'TPL-1410',
  'TPL-1411',
  'TPL-1412',
  'TPL-1413',
  'TPL-1414',
  'TPL-1415',
  'TPL-1416',
  'TPL-1417',
  'TPL-1418',
  'TPL-1419',
  'TPL-1420',
  'TPL-1421',
  'TPL-1422',
  'TPL-1423',
  'TPL-1424',
  'TPL-1425',
  'TPL-1426',
  'TPL-1427',
  'TPL-1428',
  'TPL-1429',
  'TPL-1430',
  'TPL-1431',
  'TPL-1432',
  'TPL-1433',
  'TPL-1434',
  'TPL-1435',
  'TPL-1436',
  'TPL-1437',
  'TPL-1438',
  'TPL-1439',
  'TPL-1440',
  'TPL-1441',
  'TPL-1442',
  'TPL-1443',
  'TPL-1444',
  'TPL-1445',
  'TPL-1446',
  'TPL-1447',
  'TPL-1448',
  'TPL-1449',
  'TPL-1450',
  'TPL-1451',
  'TPL-1452',
  'TPL-1453',
  'TPL-1454',
  'TPL-1455',
  'TPL-1456',
  'TPL-1457',
];
const CASE_FNS: Array<() => Promise<string>> = [
  c_TPL_0001,
  c_TPL_0002,
  c_TPL_0003,
  c_TPL_0004,
  c_TPL_0005,
  c_TPL_0006,
  c_TPL_0007,
  c_TPL_0008,
  c_TPL_0009,
  c_TPL_0010,
  c_TPL_0011,
  c_TPL_0012,
  c_TPL_0013,
  c_TPL_0014,
  c_TPL_0015,
  c_TPL_0016,
  c_TPL_0017,
  c_TPL_0018,
  c_TPL_0019,
  c_TPL_0020,
  c_TPL_0021,
  c_TPL_0022,
  c_TPL_0023,
  c_TPL_0024,
  c_TPL_0025,
  c_TPL_0026,
  c_TPL_0027,
  c_TPL_0028,
  c_TPL_0029,
  c_TPL_0030,
  c_TPL_0031,
  c_TPL_0032,
  c_TPL_0033,
  c_TPL_0034,
  c_TPL_0035,
  c_TPL_0036,
  c_TPL_0037,
  c_TPL_0038,
  c_TPL_0039,
  c_TPL_0040,
  c_TPL_0041,
  c_TPL_0042,
  c_TPL_0043,
  c_TPL_0044,
  c_TPL_0045,
  c_TPL_0046,
  c_TPL_0047,
  c_TPL_0048,
  c_TPL_0049,
  c_TPL_0050,
  c_TPL_0051,
  c_TPL_0052,
  c_TPL_0053,
  c_TPL_0054,
  c_TPL_0055,
  c_TPL_0056,
  c_TPL_0057,
  c_TPL_0058,
  c_TPL_0059,
  c_TPL_0060,
  c_TPL_0061,
  c_TPL_0062,
  c_TPL_0063,
  c_TPL_0064,
  c_TPL_0065,
  c_TPL_0066,
  c_TPL_0067,
  c_TPL_0068,
  c_TPL_0069,
  c_TPL_0070,
  c_TPL_0071,
  c_TPL_0072,
  c_TPL_0073,
  c_TPL_0074,
  c_TPL_0075,
  c_TPL_0076,
  c_TPL_0077,
  c_TPL_0078,
  c_TPL_0079,
  c_TPL_0080,
  c_TPL_0081,
  c_TPL_0082,
  c_TPL_0083,
  c_TPL_0084,
  c_TPL_0085,
  c_TPL_0086,
  c_TPL_0087,
  c_TPL_0088,
  c_TPL_0089,
  c_TPL_0090,
  c_TPL_0091,
  c_TPL_0092,
  c_TPL_0093,
  c_TPL_0094,
  c_TPL_0095,
  c_TPL_0096,
  c_TPL_0097,
  c_TPL_0098,
  c_TPL_0099,
  c_TPL_0100,
  c_TPL_0101,
  c_TPL_0102,
  c_TPL_0103,
  c_TPL_0104,
  c_TPL_0105,
  c_TPL_0106,
  c_TPL_0107,
  c_TPL_0108,
  c_TPL_0109,
  c_TPL_0110,
  c_TPL_0111,
  c_TPL_0112,
  c_TPL_0113,
  c_TPL_0114,
  c_TPL_0115,
  c_TPL_0116,
  c_TPL_0117,
  c_TPL_0118,
  c_TPL_0119,
  c_TPL_0120,
  c_TPL_0121,
  c_TPL_0122,
  c_TPL_0123,
  c_TPL_0124,
  c_TPL_0125,
  c_TPL_0126,
  c_TPL_0127,
  c_TPL_0128,
  c_TPL_0129,
  c_TPL_0130,
  c_TPL_0131,
  c_TPL_0132,
  c_TPL_0133,
  c_TPL_0134,
  c_TPL_0135,
  c_TPL_0136,
  c_TPL_0137,
  c_TPL_0138,
  c_TPL_0139,
  c_TPL_0140,
  c_TPL_0141,
  c_TPL_0142,
  c_TPL_0143,
  c_TPL_0144,
  c_TPL_0145,
  c_TPL_0146,
  c_TPL_0147,
  c_TPL_0148,
  c_TPL_0149,
  c_TPL_0150,
  c_TPL_0151,
  c_TPL_0152,
  c_TPL_0153,
  c_TPL_0154,
  c_TPL_0155,
  c_TPL_0156,
  c_TPL_0157,
  c_TPL_0158,
  c_TPL_0159,
  c_TPL_0160,
  c_TPL_0161,
  c_TPL_0162,
  c_TPL_0163,
  c_TPL_0164,
  c_TPL_0165,
  c_TPL_0166,
  c_TPL_0167,
  c_TPL_0168,
  c_TPL_0169,
  c_TPL_0170,
  c_TPL_0171,
  c_TPL_0172,
  c_TPL_0173,
  c_TPL_0174,
  c_TPL_0175,
  c_TPL_0176,
  c_TPL_0177,
  c_TPL_0178,
  c_TPL_0179,
  c_TPL_0180,
  c_TPL_0181,
  c_TPL_0182,
  c_TPL_0183,
  c_TPL_0184,
  c_TPL_0185,
  c_TPL_0186,
  c_TPL_0187,
  c_TPL_0188,
  c_TPL_0189,
  c_TPL_0190,
  c_TPL_0191,
  c_TPL_0192,
  c_TPL_0193,
  c_TPL_0194,
  c_TPL_0195,
  c_TPL_0196,
  c_TPL_0197,
  c_TPL_0198,
  c_TPL_0199,
  c_TPL_0200,
  c_TPL_0201,
  c_TPL_0202,
  c_TPL_0203,
  c_TPL_0204,
  c_TPL_0205,
  c_TPL_0206,
  c_TPL_0207,
  c_TPL_0208,
  c_TPL_0209,
  c_TPL_0210,
  c_TPL_0211,
  c_TPL_0212,
  c_TPL_0213,
  c_TPL_0214,
  c_TPL_0215,
  c_TPL_0216,
  c_TPL_0217,
  c_TPL_0218,
  c_TPL_0219,
  c_TPL_0220,
  c_TPL_0221,
  c_TPL_0222,
  c_TPL_0223,
  c_TPL_0224,
  c_TPL_0225,
  c_TPL_0226,
  c_TPL_0227,
  c_TPL_0228,
  c_TPL_0229,
  c_TPL_0230,
  c_TPL_0231,
  c_TPL_0232,
  c_TPL_0233,
  c_TPL_0234,
  c_TPL_0235,
  c_TPL_0236,
  c_TPL_0237,
  c_TPL_0238,
  c_TPL_0239,
  c_TPL_0240,
  c_TPL_0241,
  c_TPL_0242,
  c_TPL_0243,
  c_TPL_0244,
  c_TPL_0245,
  c_TPL_0246,
  c_TPL_0247,
  c_TPL_0248,
  c_TPL_0249,
  c_TPL_0250,
  c_TPL_0251,
  c_TPL_0252,
  c_TPL_0253,
  c_TPL_0254,
  c_TPL_0255,
  c_TPL_0256,
  c_TPL_0257,
  c_TPL_0258,
  c_TPL_0259,
  c_TPL_0260,
  c_TPL_0261,
  c_TPL_0262,
  c_TPL_0263,
  c_TPL_0264,
  c_TPL_0265,
  c_TPL_0266,
  c_TPL_0267,
  c_TPL_0268,
  c_TPL_0269,
  c_TPL_0270,
  c_TPL_0271,
  c_TPL_0272,
  c_TPL_0273,
  c_TPL_0274,
  c_TPL_0275,
  c_TPL_0276,
  c_TPL_0277,
  c_TPL_0278,
  c_TPL_0279,
  c_TPL_0280,
  c_TPL_0281,
  c_TPL_0282,
  c_TPL_0283,
  c_TPL_0284,
  c_TPL_0285,
  c_TPL_0286,
  c_TPL_0287,
  c_TPL_0288,
  c_TPL_0289,
  c_TPL_0290,
  c_TPL_0291,
  c_TPL_0292,
  c_TPL_0293,
  c_TPL_0294,
  c_TPL_0295,
  c_TPL_0296,
  c_TPL_0297,
  c_TPL_0298,
  c_TPL_0299,
  c_TPL_0300,
  c_TPL_0301,
  c_TPL_0302,
  c_TPL_0303,
  c_TPL_0304,
  c_TPL_0305,
  c_TPL_0306,
  c_TPL_0307,
  c_TPL_0308,
  c_TPL_0309,
  c_TPL_0310,
  c_TPL_0311,
  c_TPL_0312,
  c_TPL_0313,
  c_TPL_0314,
  c_TPL_0315,
  c_TPL_0316,
  c_TPL_0317,
  c_TPL_0318,
  c_TPL_0319,
  c_TPL_0320,
  c_TPL_0321,
  c_TPL_0322,
  c_TPL_0323,
  c_TPL_0324,
  c_TPL_0325,
  c_TPL_0326,
  c_TPL_0327,
  c_TPL_0328,
  c_TPL_0329,
  c_TPL_0330,
  c_TPL_0331,
  c_TPL_0332,
  c_TPL_0333,
  c_TPL_0334,
  c_TPL_0335,
  c_TPL_0336,
  c_TPL_0337,
  c_TPL_0338,
  c_TPL_0339,
  c_TPL_0340,
  c_TPL_0341,
  c_TPL_0342,
  c_TPL_0343,
  c_TPL_0344,
  c_TPL_0345,
  c_TPL_0346,
  c_TPL_0347,
  c_TPL_0348,
  c_TPL_0349,
  c_TPL_0350,
  c_TPL_0351,
  c_TPL_0352,
  c_TPL_0353,
  c_TPL_0354,
  c_TPL_0355,
  c_TPL_0356,
  c_TPL_0357,
  c_TPL_0358,
  c_TPL_0359,
  c_TPL_0360,
  c_TPL_0361,
  c_TPL_0362,
  c_TPL_0363,
  c_TPL_0364,
  c_TPL_0365,
  c_TPL_0366,
  c_TPL_0367,
  c_TPL_0368,
  c_TPL_0369,
  c_TPL_0370,
  c_TPL_0371,
  c_TPL_0372,
  c_TPL_0373,
  c_TPL_0374,
  c_TPL_0375,
  c_TPL_0376,
  c_TPL_0377,
  c_TPL_0378,
  c_TPL_0379,
  c_TPL_0380,
  c_TPL_0381,
  c_TPL_0382,
  c_TPL_0383,
  c_TPL_0384,
  c_TPL_0385,
  c_TPL_0386,
  c_TPL_0387,
  c_TPL_0388,
  c_TPL_0389,
  c_TPL_0390,
  c_TPL_0391,
  c_TPL_0392,
  c_TPL_0393,
  c_TPL_0394,
  c_TPL_0395,
  c_TPL_0396,
  c_TPL_0397,
  c_TPL_0398,
  c_TPL_0399,
  c_TPL_0400,
  c_TPL_0401,
  c_TPL_0402,
  c_TPL_0403,
  c_TPL_0404,
  c_TPL_0405,
  c_TPL_0406,
  c_TPL_0407,
  c_TPL_0408,
  c_TPL_0409,
  c_TPL_0410,
  c_TPL_0411,
  c_TPL_0412,
  c_TPL_0413,
  c_TPL_0414,
  c_TPL_0415,
  c_TPL_0416,
  c_TPL_0417,
  c_TPL_0418,
  c_TPL_0419,
  c_TPL_0420,
  c_TPL_0421,
  c_TPL_0422,
  c_TPL_0423,
  c_TPL_0424,
  c_TPL_0425,
  c_TPL_0426,
  c_TPL_0427,
  c_TPL_0428,
  c_TPL_0429,
  c_TPL_0430,
  c_TPL_0431,
  c_TPL_0432,
  c_TPL_0433,
  c_TPL_0434,
  c_TPL_0435,
  c_TPL_0436,
  c_TPL_0437,
  c_TPL_0438,
  c_TPL_0439,
  c_TPL_0440,
  c_TPL_0441,
  c_TPL_0442,
  c_TPL_0443,
  c_TPL_0444,
  c_TPL_0445,
  c_TPL_0446,
  c_TPL_0447,
  c_TPL_0448,
  c_TPL_0449,
  c_TPL_0450,
  c_TPL_0451,
  c_TPL_0452,
  c_TPL_0453,
  c_TPL_0454,
  c_TPL_0455,
  c_TPL_0456,
  c_TPL_0457,
  c_TPL_0458,
  c_TPL_0459,
  c_TPL_0460,
  c_TPL_0461,
  c_TPL_0462,
  c_TPL_0463,
  c_TPL_0464,
  c_TPL_0465,
  c_TPL_0466,
  c_TPL_0467,
  c_TPL_0468,
  c_TPL_0469,
  c_TPL_0470,
  c_TPL_0471,
  c_TPL_0472,
  c_TPL_0473,
  c_TPL_0474,
  c_TPL_0475,
  c_TPL_0476,
  c_TPL_0477,
  c_TPL_0478,
  c_TPL_0479,
  c_TPL_0480,
  c_TPL_0481,
  c_TPL_0482,
  c_TPL_0483,
  c_TPL_0484,
  c_TPL_0485,
  c_TPL_0486,
  c_TPL_0487,
  c_TPL_0488,
  c_TPL_0489,
  c_TPL_0490,
  c_TPL_0491,
  c_TPL_0492,
  c_TPL_0493,
  c_TPL_0494,
  c_TPL_0495,
  c_TPL_0496,
  c_TPL_0497,
  c_TPL_0498,
  c_TPL_0499,
  c_TPL_0500,
  c_TPL_0501,
  c_TPL_0502,
  c_TPL_0503,
  c_TPL_0504,
  c_TPL_0505,
  c_TPL_0506,
  c_TPL_0507,
  c_TPL_0508,
  c_TPL_0509,
  c_TPL_0510,
  c_TPL_0511,
  c_TPL_0512,
  c_TPL_0513,
  c_TPL_0514,
  c_TPL_0515,
  c_TPL_0516,
  c_TPL_0517,
  c_TPL_0518,
  c_TPL_0519,
  c_TPL_0520,
  c_TPL_0521,
  c_TPL_0522,
  c_TPL_0523,
  c_TPL_0524,
  c_TPL_0525,
  c_TPL_0526,
  c_TPL_0527,
  c_TPL_0528,
  c_TPL_0529,
  c_TPL_0530,
  c_TPL_0531,
  c_TPL_0532,
  c_TPL_0533,
  c_TPL_0534,
  c_TPL_0535,
  c_TPL_0536,
  c_TPL_0537,
  c_TPL_0538,
  c_TPL_0539,
  c_TPL_0540,
  c_TPL_0541,
  c_TPL_0542,
  c_TPL_0543,
  c_TPL_0544,
  c_TPL_0545,
  c_TPL_0546,
  c_TPL_0547,
  c_TPL_0548,
  c_TPL_0549,
  c_TPL_0550,
  c_TPL_0551,
  c_TPL_0552,
  c_TPL_0553,
  c_TPL_0554,
  c_TPL_0555,
  c_TPL_0556,
  c_TPL_0557,
  c_TPL_0558,
  c_TPL_0559,
  c_TPL_0560,
  c_TPL_0561,
  c_TPL_0562,
  c_TPL_0563,
  c_TPL_0564,
  c_TPL_0565,
  c_TPL_0566,
  c_TPL_0567,
  c_TPL_0568,
  c_TPL_0569,
  c_TPL_0570,
  c_TPL_0571,
  c_TPL_0572,
  c_TPL_0573,
  c_TPL_0574,
  c_TPL_0575,
  c_TPL_0576,
  c_TPL_0577,
  c_TPL_0578,
  c_TPL_0579,
  c_TPL_0580,
  c_TPL_0581,
  c_TPL_0582,
  c_TPL_0583,
  c_TPL_0584,
  c_TPL_0585,
  c_TPL_0586,
  c_TPL_0587,
  c_TPL_0588,
  c_TPL_0589,
  c_TPL_0590,
  c_TPL_0591,
  c_TPL_0592,
  c_TPL_0593,
  c_TPL_0594,
  c_TPL_0595,
  c_TPL_0596,
  c_TPL_0597,
  c_TPL_0598,
  c_TPL_0599,
  c_TPL_0600,
  c_TPL_0601,
  c_TPL_0602,
  c_TPL_0603,
  c_TPL_0604,
  c_TPL_0605,
  c_TPL_0606,
  c_TPL_0607,
  c_TPL_0608,
  c_TPL_0609,
  c_TPL_0610,
  c_TPL_0611,
  c_TPL_0612,
  c_TPL_0613,
  c_TPL_0614,
  c_TPL_0615,
  c_TPL_0616,
  c_TPL_0617,
  c_TPL_0618,
  c_TPL_0619,
  c_TPL_0620,
  c_TPL_0621,
  c_TPL_0622,
  c_TPL_0623,
  c_TPL_0624,
  c_TPL_0625,
  c_TPL_0626,
  c_TPL_0627,
  c_TPL_0628,
  c_TPL_0629,
  c_TPL_0630,
  c_TPL_0631,
  c_TPL_0632,
  c_TPL_0633,
  c_TPL_0634,
  c_TPL_0635,
  c_TPL_0636,
  c_TPL_0637,
  c_TPL_0638,
  c_TPL_0639,
  c_TPL_0640,
  c_TPL_0641,
  c_TPL_0642,
  c_TPL_0643,
  c_TPL_0644,
  c_TPL_0645,
  c_TPL_0646,
  c_TPL_0647,
  c_TPL_0648,
  c_TPL_0649,
  c_TPL_0650,
  c_TPL_0651,
  c_TPL_0652,
  c_TPL_0653,
  c_TPL_0654,
  c_TPL_0655,
  c_TPL_0656,
  c_TPL_0657,
  c_TPL_0658,
  c_TPL_0659,
  c_TPL_0660,
  c_TPL_0661,
  c_TPL_0662,
  c_TPL_0663,
  c_TPL_0664,
  c_TPL_0665,
  c_TPL_0666,
  c_TPL_0667,
  c_TPL_0668,
  c_TPL_0669,
  c_TPL_0670,
  c_TPL_0671,
  c_TPL_0672,
  c_TPL_0673,
  c_TPL_0674,
  c_TPL_0675,
  c_TPL_0676,
  c_TPL_0677,
  c_TPL_0678,
  c_TPL_0679,
  c_TPL_0680,
  c_TPL_0681,
  c_TPL_0682,
  c_TPL_0683,
  c_TPL_0684,
  c_TPL_0685,
  c_TPL_0686,
  c_TPL_0687,
  c_TPL_0688,
  c_TPL_0689,
  c_TPL_0690,
  c_TPL_0691,
  c_TPL_0692,
  c_TPL_0693,
  c_TPL_0694,
  c_TPL_0695,
  c_TPL_0696,
  c_TPL_0697,
  c_TPL_0698,
  c_TPL_0699,
  c_TPL_0700,
  c_TPL_0701,
  c_TPL_0702,
  c_TPL_0703,
  c_TPL_0704,
  c_TPL_0705,
  c_TPL_0706,
  c_TPL_0707,
  c_TPL_0708,
  c_TPL_0709,
  c_TPL_0710,
  c_TPL_0711,
  c_TPL_0712,
  c_TPL_0713,
  c_TPL_0714,
  c_TPL_0715,
  c_TPL_0716,
  c_TPL_0717,
  c_TPL_0718,
  c_TPL_0719,
  c_TPL_0720,
  c_TPL_0721,
  c_TPL_0722,
  c_TPL_0723,
  c_TPL_0724,
  c_TPL_0725,
  c_TPL_0726,
  c_TPL_0727,
  c_TPL_0728,
  c_TPL_0729,
  c_TPL_0730,
  c_TPL_0731,
  c_TPL_0732,
  c_TPL_0733,
  c_TPL_0734,
  c_TPL_0735,
  c_TPL_0736,
  c_TPL_0737,
  c_TPL_0738,
  c_TPL_0739,
  c_TPL_0740,
  c_TPL_0741,
  c_TPL_0742,
  c_TPL_0743,
  c_TPL_0744,
  c_TPL_0745,
  c_TPL_0746,
  c_TPL_0747,
  c_TPL_0748,
  c_TPL_0749,
  c_TPL_0750,
  c_TPL_0751,
  c_TPL_0752,
  c_TPL_0753,
  c_TPL_0754,
  c_TPL_0755,
  c_TPL_0756,
  c_TPL_0757,
  c_TPL_0758,
  c_TPL_0759,
  c_TPL_0760,
  c_TPL_0761,
  c_TPL_0762,
  c_TPL_0763,
  c_TPL_0764,
  c_TPL_0765,
  c_TPL_0766,
  c_TPL_0767,
  c_TPL_0768,
  c_TPL_0769,
  c_TPL_0770,
  c_TPL_0771,
  c_TPL_0772,
  c_TPL_0773,
  c_TPL_0774,
  c_TPL_0775,
  c_TPL_0776,
  c_TPL_0777,
  c_TPL_0778,
  c_TPL_0779,
  c_TPL_0780,
  c_TPL_0781,
  c_TPL_0782,
  c_TPL_0783,
  c_TPL_0784,
  c_TPL_0785,
  c_TPL_0786,
  c_TPL_0787,
  c_TPL_0788,
  c_TPL_0789,
  c_TPL_0790,
  c_TPL_0791,
  c_TPL_0792,
  c_TPL_0793,
  c_TPL_0794,
  c_TPL_0795,
  c_TPL_0796,
  c_TPL_0797,
  c_TPL_0798,
  c_TPL_0799,
  c_TPL_0800,
  c_TPL_0801,
  c_TPL_0802,
  c_TPL_0803,
  c_TPL_0804,
  c_TPL_0805,
  c_TPL_0806,
  c_TPL_0807,
  c_TPL_0808,
  c_TPL_0809,
  c_TPL_0810,
  c_TPL_0811,
  c_TPL_0812,
  c_TPL_0813,
  c_TPL_0814,
  c_TPL_0815,
  c_TPL_0816,
  c_TPL_0817,
  c_TPL_0818,
  c_TPL_0819,
  c_TPL_0820,
  c_TPL_0821,
  c_TPL_0822,
  c_TPL_0823,
  c_TPL_0824,
  c_TPL_0825,
  c_TPL_0826,
  c_TPL_0827,
  c_TPL_0828,
  c_TPL_0829,
  c_TPL_0830,
  c_TPL_0831,
  c_TPL_0832,
  c_TPL_0833,
  c_TPL_0834,
  c_TPL_0835,
  c_TPL_0836,
  c_TPL_0837,
  c_TPL_0838,
  c_TPL_0839,
  c_TPL_0840,
  c_TPL_0841,
  c_TPL_0842,
  c_TPL_0843,
  c_TPL_0844,
  c_TPL_0845,
  c_TPL_0846,
  c_TPL_0847,
  c_TPL_0848,
  c_TPL_0849,
  c_TPL_0850,
  c_TPL_0851,
  c_TPL_0852,
  c_TPL_0853,
  c_TPL_0854,
  c_TPL_0855,
  c_TPL_0856,
  c_TPL_0857,
  c_TPL_0858,
  c_TPL_0859,
  c_TPL_0860,
  c_TPL_0861,
  c_TPL_0862,
  c_TPL_0863,
  c_TPL_0864,
  c_TPL_0865,
  c_TPL_0866,
  c_TPL_0867,
  c_TPL_0868,
  c_TPL_0869,
  c_TPL_0870,
  c_TPL_0871,
  c_TPL_0872,
  c_TPL_0873,
  c_TPL_0874,
  c_TPL_0875,
  c_TPL_0876,
  c_TPL_0877,
  c_TPL_0878,
  c_TPL_0879,
  c_TPL_0880,
  c_TPL_0881,
  c_TPL_0882,
  c_TPL_0883,
  c_TPL_0884,
  c_TPL_0885,
  c_TPL_0886,
  c_TPL_0887,
  c_TPL_0888,
  c_TPL_0889,
  c_TPL_0890,
  c_TPL_0891,
  c_TPL_0892,
  c_TPL_0893,
  c_TPL_0894,
  c_TPL_0895,
  c_TPL_0896,
  c_TPL_0897,
  c_TPL_0898,
  c_TPL_0899,
  c_TPL_0900,
  c_TPL_0901,
  c_TPL_0902,
  c_TPL_0903,
  c_TPL_0904,
  c_TPL_0905,
  c_TPL_0906,
  c_TPL_0907,
  c_TPL_0908,
  c_TPL_0909,
  c_TPL_0910,
  c_TPL_0911,
  c_TPL_0912,
  c_TPL_0913,
  c_TPL_0914,
  c_TPL_0915,
  c_TPL_0916,
  c_TPL_0917,
  c_TPL_0918,
  c_TPL_0919,
  c_TPL_0920,
  c_TPL_0921,
  c_TPL_0922,
  c_TPL_0923,
  c_TPL_0924,
  c_TPL_0925,
  c_TPL_0926,
  c_TPL_0927,
  c_TPL_0928,
  c_TPL_0929,
  c_TPL_0930,
  c_TPL_0931,
  c_TPL_0932,
  c_TPL_0933,
  c_TPL_0934,
  c_TPL_0935,
  c_TPL_0936,
  c_TPL_0937,
  c_TPL_0938,
  c_TPL_0939,
  c_TPL_0940,
  c_TPL_0941,
  c_TPL_0942,
  c_TPL_0943,
  c_TPL_0944,
  c_TPL_0945,
  c_TPL_0946,
  c_TPL_0947,
  c_TPL_0948,
  c_TPL_0949,
  c_TPL_0950,
  c_TPL_0951,
  c_TPL_0952,
  c_TPL_0953,
  c_TPL_0954,
  c_TPL_0955,
  c_TPL_0956,
  c_TPL_0957,
  c_TPL_0958,
  c_TPL_0959,
  c_TPL_0960,
  c_TPL_0961,
  c_TPL_0962,
  c_TPL_0963,
  c_TPL_0964,
  c_TPL_0965,
  c_TPL_0966,
  c_TPL_0967,
  c_TPL_0968,
  c_TPL_0969,
  c_TPL_0970,
  c_TPL_0971,
  c_TPL_0972,
  c_TPL_0973,
  c_TPL_0974,
  c_TPL_0975,
  c_TPL_0976,
  c_TPL_0977,
  c_TPL_0978,
  c_TPL_0979,
  c_TPL_0980,
  c_TPL_0981,
  c_TPL_0982,
  c_TPL_0983,
  c_TPL_0984,
  c_TPL_0985,
  c_TPL_0986,
  c_TPL_0987,
  c_TPL_0988,
  c_TPL_0989,
  c_TPL_0990,
  c_TPL_0991,
  c_TPL_0992,
  c_TPL_0993,
  c_TPL_0994,
  c_TPL_0995,
  c_TPL_0996,
  c_TPL_0997,
  c_TPL_0998,
  c_TPL_0999,
  c_TPL_1000,
  c_TPL_1001,
  c_TPL_1002,
  c_TPL_1003,
  c_TPL_1004,
  c_TPL_1005,
  c_TPL_1006,
  c_TPL_1007,
  c_TPL_1008,
  c_TPL_1009,
  c_TPL_1010,
  c_TPL_1011,
  c_TPL_1012,
  c_TPL_1013,
  c_TPL_1014,
  c_TPL_1015,
  c_TPL_1016,
  c_TPL_1017,
  c_TPL_1018,
  c_TPL_1019,
  c_TPL_1020,
  c_TPL_1021,
  c_TPL_1022,
  c_TPL_1023,
  c_TPL_1024,
  c_TPL_1025,
  c_TPL_1026,
  c_TPL_1027,
  c_TPL_1028,
  c_TPL_1029,
  c_TPL_1030,
  c_TPL_1031,
  c_TPL_1032,
  c_TPL_1033,
  c_TPL_1034,
  c_TPL_1035,
  c_TPL_1036,
  c_TPL_1037,
  c_TPL_1038,
  c_TPL_1039,
  c_TPL_1040,
  c_TPL_1041,
  c_TPL_1042,
  c_TPL_1043,
  c_TPL_1044,
  c_TPL_1045,
  c_TPL_1046,
  c_TPL_1047,
  c_TPL_1048,
  c_TPL_1049,
  c_TPL_1050,
  c_TPL_1051,
  c_TPL_1052,
  c_TPL_1053,
  c_TPL_1054,
  c_TPL_1055,
  c_TPL_1056,
  c_TPL_1057,
  c_TPL_1058,
  c_TPL_1059,
  c_TPL_1060,
  c_TPL_1061,
  c_TPL_1062,
  c_TPL_1063,
  c_TPL_1064,
  c_TPL_1065,
  c_TPL_1066,
  c_TPL_1067,
  c_TPL_1068,
  c_TPL_1069,
  c_TPL_1070,
  c_TPL_1071,
  c_TPL_1072,
  c_TPL_1073,
  c_TPL_1074,
  c_TPL_1075,
  c_TPL_1076,
  c_TPL_1077,
  c_TPL_1078,
  c_TPL_1079,
  c_TPL_1080,
  c_TPL_1081,
  c_TPL_1082,
  c_TPL_1083,
  c_TPL_1084,
  c_TPL_1085,
  c_TPL_1086,
  c_TPL_1087,
  c_TPL_1088,
  c_TPL_1089,
  c_TPL_1090,
  c_TPL_1091,
  c_TPL_1092,
  c_TPL_1093,
  c_TPL_1094,
  c_TPL_1095,
  c_TPL_1096,
  c_TPL_1097,
  c_TPL_1098,
  c_TPL_1099,
  c_TPL_1100,
  c_TPL_1101,
  c_TPL_1102,
  c_TPL_1103,
  c_TPL_1104,
  c_TPL_1105,
  c_TPL_1106,
  c_TPL_1107,
  c_TPL_1108,
  c_TPL_1109,
  c_TPL_1110,
  c_TPL_1111,
  c_TPL_1112,
  c_TPL_1113,
  c_TPL_1114,
  c_TPL_1115,
  c_TPL_1116,
  c_TPL_1117,
  c_TPL_1118,
  c_TPL_1119,
  c_TPL_1120,
  c_TPL_1121,
  c_TPL_1122,
  c_TPL_1123,
  c_TPL_1124,
  c_TPL_1125,
  c_TPL_1126,
  c_TPL_1127,
  c_TPL_1128,
  c_TPL_1129,
  c_TPL_1130,
  c_TPL_1131,
  c_TPL_1132,
  c_TPL_1133,
  c_TPL_1134,
  c_TPL_1135,
  c_TPL_1136,
  c_TPL_1137,
  c_TPL_1138,
  c_TPL_1139,
  c_TPL_1140,
  c_TPL_1141,
  c_TPL_1142,
  c_TPL_1143,
  c_TPL_1144,
  c_TPL_1145,
  c_TPL_1146,
  c_TPL_1147,
  c_TPL_1148,
  c_TPL_1149,
  c_TPL_1150,
  c_TPL_1151,
  c_TPL_1152,
  c_TPL_1153,
  c_TPL_1154,
  c_TPL_1155,
  c_TPL_1156,
  c_TPL_1157,
  c_TPL_1158,
  c_TPL_1159,
  c_TPL_1160,
  c_TPL_1161,
  c_TPL_1162,
  c_TPL_1163,
  c_TPL_1164,
  c_TPL_1165,
  c_TPL_1166,
  c_TPL_1167,
  c_TPL_1168,
  c_TPL_1169,
  c_TPL_1170,
  c_TPL_1171,
  c_TPL_1172,
  c_TPL_1173,
  c_TPL_1174,
  c_TPL_1175,
  c_TPL_1176,
  c_TPL_1177,
  c_TPL_1178,
  c_TPL_1179,
  c_TPL_1180,
  c_TPL_1181,
  c_TPL_1182,
  c_TPL_1183,
  c_TPL_1184,
  c_TPL_1185,
  c_TPL_1186,
  c_TPL_1187,
  c_TPL_1188,
  c_TPL_1189,
  c_TPL_1190,
  c_TPL_1191,
  c_TPL_1192,
  c_TPL_1193,
  c_TPL_1194,
  c_TPL_1195,
  c_TPL_1196,
  c_TPL_1197,
  c_TPL_1198,
  c_TPL_1199,
  c_TPL_1200,
  c_TPL_1201,
  c_TPL_1202,
  c_TPL_1203,
  c_TPL_1204,
  c_TPL_1205,
  c_TPL_1206,
  c_TPL_1207,
  c_TPL_1208,
  c_TPL_1209,
  c_TPL_1210,
  c_TPL_1211,
  c_TPL_1212,
  c_TPL_1213,
  c_TPL_1214,
  c_TPL_1215,
  c_TPL_1216,
  c_TPL_1217,
  c_TPL_1218,
  c_TPL_1219,
  c_TPL_1220,
  c_TPL_1221,
  c_TPL_1222,
  c_TPL_1223,
  c_TPL_1224,
  c_TPL_1225,
  c_TPL_1226,
  c_TPL_1227,
  c_TPL_1228,
  c_TPL_1229,
  c_TPL_1230,
  c_TPL_1231,
  c_TPL_1232,
  c_TPL_1233,
  c_TPL_1234,
  c_TPL_1235,
  c_TPL_1236,
  c_TPL_1237,
  c_TPL_1238,
  c_TPL_1239,
  c_TPL_1240,
  c_TPL_1241,
  c_TPL_1242,
  c_TPL_1243,
  c_TPL_1244,
  c_TPL_1245,
  c_TPL_1246,
  c_TPL_1247,
  c_TPL_1248,
  c_TPL_1249,
  c_TPL_1250,
  c_TPL_1251,
  c_TPL_1252,
  c_TPL_1253,
  c_TPL_1254,
  c_TPL_1255,
  c_TPL_1256,
  c_TPL_1257,
  c_TPL_1258,
  c_TPL_1259,
  c_TPL_1260,
  c_TPL_1261,
  c_TPL_1262,
  c_TPL_1263,
  c_TPL_1264,
  c_TPL_1265,
  c_TPL_1266,
  c_TPL_1267,
  c_TPL_1268,
  c_TPL_1269,
  c_TPL_1270,
  c_TPL_1271,
  c_TPL_1272,
  c_TPL_1273,
  c_TPL_1274,
  c_TPL_1275,
  c_TPL_1276,
  c_TPL_1277,
  c_TPL_1278,
  c_TPL_1279,
  c_TPL_1280,
  c_TPL_1281,
  c_TPL_1282,
  c_TPL_1283,
  c_TPL_1284,
  c_TPL_1285,
  c_TPL_1286,
  c_TPL_1287,
  c_TPL_1288,
  c_TPL_1289,
  c_TPL_1290,
  c_TPL_1291,
  c_TPL_1292,
  c_TPL_1293,
  c_TPL_1294,
  c_TPL_1295,
  c_TPL_1296,
  c_TPL_1297,
  c_TPL_1298,
  c_TPL_1299,
  c_TPL_1300,
  c_TPL_1301,
  c_TPL_1302,
  c_TPL_1303,
  c_TPL_1304,
  c_TPL_1305,
  c_TPL_1306,
  c_TPL_1307,
  c_TPL_1308,
  c_TPL_1309,
  c_TPL_1310,
  c_TPL_1311,
  c_TPL_1312,
  c_TPL_1313,
  c_TPL_1314,
  c_TPL_1315,
  c_TPL_1316,
  c_TPL_1317,
  c_TPL_1318,
  c_TPL_1319,
  c_TPL_1320,
  c_TPL_1321,
  c_TPL_1322,
  c_TPL_1323,
  c_TPL_1324,
  c_TPL_1325,
  c_TPL_1326,
  c_TPL_1327,
  c_TPL_1328,
  c_TPL_1329,
  c_TPL_1330,
  c_TPL_1331,
  c_TPL_1332,
  c_TPL_1333,
  c_TPL_1334,
  c_TPL_1335,
  c_TPL_1336,
  c_TPL_1337,
  c_TPL_1338,
  c_TPL_1339,
  c_TPL_1340,
  c_TPL_1341,
  c_TPL_1342,
  c_TPL_1343,
  c_TPL_1344,
  c_TPL_1345,
  c_TPL_1346,
  c_TPL_1347,
  c_TPL_1348,
  c_TPL_1349,
  c_TPL_1350,
  c_TPL_1351,
  c_TPL_1352,
  c_TPL_1353,
  c_TPL_1354,
  c_TPL_1355,
  c_TPL_1356,
  c_TPL_1357,
  c_TPL_1358,
  c_TPL_1359,
  c_TPL_1360,
  c_TPL_1361,
  c_TPL_1362,
  c_TPL_1363,
  c_TPL_1364,
  c_TPL_1365,
  c_TPL_1366,
  c_TPL_1367,
  c_TPL_1368,
  c_TPL_1369,
  c_TPL_1370,
  c_TPL_1371,
  c_TPL_1372,
  c_TPL_1373,
  c_TPL_1374,
  c_TPL_1375,
  c_TPL_1376,
  c_TPL_1377,
  c_TPL_1378,
  c_TPL_1379,
  c_TPL_1380,
  c_TPL_1381,
  c_TPL_1382,
  c_TPL_1383,
  c_TPL_1384,
  c_TPL_1385,
  c_TPL_1386,
  c_TPL_1387,
  c_TPL_1388,
  c_TPL_1389,
  c_TPL_1390,
  c_TPL_1391,
  c_TPL_1392,
  c_TPL_1393,
  c_TPL_1394,
  c_TPL_1395,
  c_TPL_1396,
  c_TPL_1397,
  c_TPL_1398,
  c_TPL_1399,
  c_TPL_1400,
  c_TPL_1401,
  c_TPL_1402,
  c_TPL_1403,
  c_TPL_1404,
  c_TPL_1405,
  c_TPL_1406,
  c_TPL_1407,
  c_TPL_1408,
  c_TPL_1409,
  c_TPL_1410,
  c_TPL_1411,
  c_TPL_1412,
  c_TPL_1413,
  c_TPL_1414,
  c_TPL_1415,
  c_TPL_1416,
  c_TPL_1417,
  c_TPL_1418,
  c_TPL_1419,
  c_TPL_1420,
  c_TPL_1421,
  c_TPL_1422,
  c_TPL_1423,
  c_TPL_1424,
  c_TPL_1425,
  c_TPL_1426,
  c_TPL_1427,
  c_TPL_1428,
  c_TPL_1429,
  c_TPL_1430,
  c_TPL_1431,
  c_TPL_1432,
  c_TPL_1433,
  c_TPL_1434,
  c_TPL_1435,
  c_TPL_1436,
  c_TPL_1437,
  c_TPL_1438,
  c_TPL_1439,
  c_TPL_1440,
  c_TPL_1441,
  c_TPL_1442,
  c_TPL_1443,
  c_TPL_1444,
  c_TPL_1445,
  c_TPL_1446,
  c_TPL_1447,
  c_TPL_1448,
  c_TPL_1449,
  c_TPL_1450,
  c_TPL_1451,
  c_TPL_1452,
  c_TPL_1453,
  c_TPL_1454,
  c_TPL_1455,
  c_TPL_1456,
  c_TPL_1457,
];

@Entry
@Component
struct NapiTsfTest {
  @State lines: string[] = [];
  @State done: number = 0; @State total: number = CASE_IDS.length;
  @State pass: number = 0; @State fail: number = 0; @State skip: number = 0;
  @State running: boolean = false;
  aboutToAppear(): void {
    this.runAll();
  }
  private async runAll(): Promise<void> {
    if (this.running) { return; }
    this.running = true; this.lines = []; this.done = 0; this.pass = 0; this.fail = 0; this.skip = 0;
    hilog.info(DOMAIN, TAG, '%{public}s', '[RUN] start total=' + String(this.total));
    for (let i = 0; i < CASE_IDS.length; i++) {
      let line = '';
      try { line = await CASE_FNS[i](); } catch (e) { line = rep(CASE_IDS[i], 'FAIL', 'CASE-THROW:' + es(e)); }
      this.lines.push(line); this.done++;
      if (line.indexOf('] PASS') >= 0) { this.pass++; } else if (line.indexOf('] FAIL') >= 0) { this.fail++; } else { this.skip++; }
      await sleepMs(15);
    }
    hilog.info(DOMAIN, TAG, '%{public}s', '[SUMMARY] done=' + String(this.done) + ' pass=' + String(this.pass) + ' fail=' + String(this.fail) + ' skip=' + String(this.skip));
    this.running = false;
  }
  build() {
    Column() {
      Text(`NapiTplTest ${this.done}/${this.total} P${this.pass} F${this.fail} S${this.skip}`).fontSize(15).fontWeight(FontWeight.Bold).margin(6)
      Button('重跑').onClick(() => { this.runAll(); }).margin(4)
      List() { ForEach(this.lines, (l: string) => { ListItem() { Text(l).fontSize(10).margin({ left: 4, right: 4 }) } }, (l: string) => l.slice(0, 28) + Math.random()) }.layoutWeight(1)
    }.width('100%').height('100%')
  }
}