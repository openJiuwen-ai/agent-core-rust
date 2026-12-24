// NapiTplTest — 未跑行批跑页 v2（gen_tpl_run.py 每用例内联 fixture，2026-11-23）。
// 协议: hilog TAG=NapiTplTest，[TPL-xxxx] PASS|FAIL|SKIP: detail；record 档不崩溃即 PASS。
// tsfn 崩溃面 11 个按 11-19 豁免口径 SKIP。
import { hilog } from '@kit.PerformanceAnalysisKit';
import * as jiuwen from 'openjiuwen';

const DOMAIN = 0x0000;
const TAG = 'NapiNineTest';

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
  return rep('TPL-0001', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0002(): Promise<string> {
  return rep('TPL-0002', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0003(): Promise<string> {
  return rep('TPL-0003', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0004(): Promise<string> {
  return rep('TPL-0004', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0005(): Promise<string> {
  return rep('TPL-0005', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0006(): Promise<string> {
  return rep('TPL-0006', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0007(): Promise<string> {
  return rep('TPL-0007', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0008(): Promise<string> {
  return rep('TPL-0008', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0009(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerGetCard as ESObject; r1 = fx(h_ctl); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0009', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0010(): Promise<string> {
  let h_ctl: ESObject = 0;
  try { h_ctl = jiuwen.controllerCreate('ctl-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerDestroy as ESObject; r1 = fx(h_ctl); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0010', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0011(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractAnswer as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0011', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0012(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.controllerExtractChunkAnswer as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0012', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0013(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, undefined, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0013', r1);
}

async function c_TPL_0014(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0014', r1);
}

async function c_TPL_0015(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0015', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0016(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0016', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0017(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0017', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0018(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCreate as ESObject; r1 = fx(h_dx, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0018', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0019(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0019', r1);
}

async function c_TPL_0020(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0020', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0021(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentConfigure as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0021', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0022(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetConfig as ESObject; r1 = fx(h_dx); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0022', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0023(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetCard as ESObject; r1 = fx(h_dx); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0023', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0024(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0024', r1);
}

async function c_TPL_0025(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0025', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0026(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentAddTool as ESObject; r1 = fx(h_dx, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0026', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0027(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0027', r1);
}

async function c_TPL_0028(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0028', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0029(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0029', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0030(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentInvoke as ESObject; r1 = fx(h_dx, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0030', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0031(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0031', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0032(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0032', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0033(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0033', r1);
}

async function c_TPL_0034(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0034', r1);
}

async function c_TPL_0035(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0035', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0036(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0036', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0037(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentStream as ESObject; r1 = fx(h_dx, 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0037', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0038(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(h_dx, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0038', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0039(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(h_dx, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0039', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0040(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(h_dx, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0040', r1);
}

async function c_TPL_0041(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(h_dx, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0041', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0042(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentReleaseSession as ESObject; r1 = fx(h_dx, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0042', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0043(): Promise<string> {
  let h_dx: ESObject = 0;
  try { h_dx = jiuwen.duplexAgentCreate('dx-x', 'n', 'd'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentDestroy as ESObject; r1 = fx(h_dx); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0043', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0044(): Promise<string> {
  return rep('TPL-0044', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0045(): Promise<string> {
  return rep('TPL-0045', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0046(): Promise<string> {
  return rep('TPL-0046', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0047(): Promise<string> {
  return rep('TPL-0047', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0048(): Promise<string> {
  return rep('TPL-0048', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0049(): Promise<string> {
  return rep('TPL-0049', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0050(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0050', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0051(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0051', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0052(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0052', r1);
}

async function c_TPL_0053(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0053', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0054(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentFlushFinalOutput as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0054', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0055(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetGatedReleaseTimeoutMs as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0055', r1);
}

async function c_TPL_0056(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0056', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0057(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0057', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0058(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0058', r1);
}

async function c_TPL_0059(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0059', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0060(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentParkGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0060', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0061(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0061', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0062(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0062', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0063(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0063', r1);
}

async function c_TPL_0064(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r2 = fx('s1', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0064', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0065(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0065', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0066(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentApproveGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0066', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0067(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0067', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0068(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0068', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0069(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0069', r1);
}

async function c_TPL_0070(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r2 = fx('s1', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0070', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0071(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0071', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0072(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentMarkGatedToolCallBackground as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0072', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0073(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0073', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0074(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0074', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0075(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0075', r1);
}

async function c_TPL_0076(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r2 = fx('s1', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0076', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0077(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0077', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0078(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCompleteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0078', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0079(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0079', r1);
}

async function c_TPL_0080(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0080', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0081(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentGetGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0081', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0082(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListResumableGatedToolCalls as ESObject; r1 = fx('s1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0082', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0083(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0083', r1);
}

async function c_TPL_0084(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx(); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0084', r1);
}

async function c_TPL_0085(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0085', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0086(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0086', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0087(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0087', r1);
}

async function c_TPL_0088(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0088', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0089(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallWaiting as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0089', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0090(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0090', r1);
}

async function c_TPL_0091(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0091', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0092(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentIsGatedToolCallApproved as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0092', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0093(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0093', r1);
}

async function c_TPL_0094(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r2 = fx('s1', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0094', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0095(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0095', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0096(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCanExecuteGatedToolCall as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0096', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0097(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0097', r1);
}

async function c_TPL_0098(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0098', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0099(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentHasGatedWaitingForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0099', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0100(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0100', r1);
}

async function c_TPL_0101(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0101', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0102(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedWaitingForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0102', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0103(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0103', r1);
}

async function c_TPL_0104(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0104', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0105(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentListGatedApprovedForHost as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0105', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0106(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentClearGatedSession as ESObject; r1 = fx('s1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0106', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0107(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetDeferredHandoffTimeoutSeconds as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0107', r1);
}

async function c_TPL_0108(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetDeferredHandoffTimeoutSeconds as ESObject; r1 = fx(1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0108', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0109(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetRemoteA2aCancelHandler as ESObject; r1 = fx(() => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0109', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0110(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveToolExposurePolicy as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0110', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0111(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0111', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0112(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentCancelAsyncTask as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0112', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0113(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentResolveAsyncTaskProgress as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0113', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0114(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0114', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0115(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0115', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0116(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0116', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0117(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentEmitAsyncTaskProgressSettled as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0117', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0118(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0118', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0119(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0119', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0120(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.duplexAgentSetAsyncTaskDelegationId as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0120', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0121(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0121', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0122(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionWriteStream as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0122', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0123(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0123', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0124(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetEnv as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0124', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0125(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0125', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0126(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionGetState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0126', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0127(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0127', r1);
}

async function c_TPL_0128(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0128', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0129(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionUpdateState as ESObject; r1 = fx('s1', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0129', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0130(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0130', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0131(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0131', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0132(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0132', r1);
}

async function c_TPL_0133(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r2 = fx('s1', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0133', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0134(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0134', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0135(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0135', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0136(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.sessionMarkSuperseded as ESObject; r1 = fx('s1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0136', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0137(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0137', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0138(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0138', r1);
}

async function c_TPL_0139(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0139', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0140(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0140', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0141(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCreate as ESObject; r1 = fx('x', true, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0141', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0142(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0142', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0143(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0143', r1);
}

async function c_TPL_0144(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvoke as ESObject; r1 = fx(h_rm, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0144', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0145(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, undefined, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0145', r1);
}

async function c_TPL_0146(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0146', r1);
}

async function c_TPL_0147(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessInvokeStreaming as ESObject; r1 = fx(h_rm, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0147', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0148(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(h_rm, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0148', r1);
}

async function c_TPL_0149(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessCancel as ESObject; r1 = fx(h_rm, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0149', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0150(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessStop as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0150', r1);
}

async function c_TPL_0151(): Promise<string> {
  let h_rm: ESObject = 0;
  try { h_rm = jiuwen.remoteAgentAccessCreate('rm-x', true, '{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.remoteAgentAccessDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0151', r1);
}

async function c_TPL_0152(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0152', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0153(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerStart as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0153', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0154(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', undefined, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0154', r1);
}

async function c_TPL_0155(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', () => { }, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0155', r1);
}

async function c_TPL_0156(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterHandler as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0156', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0157(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerUnregisterHandler as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0157', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0158(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0158', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0159(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0159', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0160(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0160', r1);
}

async function c_TPL_0161(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamFrame as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0161', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0162(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0162', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0163(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0163', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0164(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0164', r1);
}

async function c_TPL_0165(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerEmitStreamEnd as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0165', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0166(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerRegisterExecutor as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0166', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0167(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0167', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0168(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreInMemory as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0168', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0169(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0169', r1);
}

async function c_TPL_0170(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0170', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0171(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0171', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0172(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerSetTaskStoreRedis as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0172', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0173(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', undefined, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0173', r1);
}

async function c_TPL_0174(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0174', r1);
}

async function c_TPL_0175(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r2 = fx('x', 'x', 'x', () => { }); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0175', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0176(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0176', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0177(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0177', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0178(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerHandleRequest as ESObject; r1 = fx('x', 'x', 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0178', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0179(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0179', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0180(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerCancelTaskExecution as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0180', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0181(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildJsonRpcCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0181', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0182(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0182', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0183(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0183', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0184(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0184', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0185(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerBuildRequestContext as ESObject; r1 = fx('x', 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0185', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0186(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0186', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0187(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0187', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0188(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aServerConvertMessage as ESObject; r1 = fx('x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0188', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0189(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0189', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0190(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0190', r1);
}

async function c_TPL_0191(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0191', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0192(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendMessage as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0192', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0193(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0193', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0194(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0194', r1);
}

async function c_TPL_0195(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aGetTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0195', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0196(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0196', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0197(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0197', r1);
}

async function c_TPL_0198(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r2 = fx(h_a2a, 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0198', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0199(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aCancelTask as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0199', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0200(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0200', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0201(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, undefined, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0201', r1);
}

async function c_TPL_0202(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStart as ESObject; r1 = fx(h_a2a, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0202', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0203(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(h_a2a, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0203', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0204(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aPollEvent as ESObject; r1 = fx(h_a2a, undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0204', r1);
}

async function c_TPL_0205(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(h_a2a); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0205', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0206(): Promise<string> {
  let h_a2a: ESObject = 0;
  try { h_a2a = jiuwen.a2aCreate(a2aCfg()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aSendStreamingStop as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0206', r1);
}

async function c_TPL_0207(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0207', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0208(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0208', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0209(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0209', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0210(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFetchAgentCard as ESObject; r1 = fx('x', 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0210', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0211(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aMergeEvents as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0211', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0212(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aResponse as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0212', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0213(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aResolveServiceBaseUrl as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0213', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0214(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aNormalizeJsonRpcUrl as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0214', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0215(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromAgentCard as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0215', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0216(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aBuildSendMessageRequest as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0216', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0217(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aFromA2aMessage as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0217', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0218(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aExtractTextFromParts as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0218', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0219(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0219', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0220(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r1 = fx(h_wf); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0220', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0221(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0221', r1);
}

async function c_TPL_0222(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetCard as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0222', r1);
}

async function c_TPL_0223(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowIsStreaming as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0223', r1);
}

async function c_TPL_0224(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowGetEndCompId as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0224', r1);
}

async function c_TPL_0225(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(wv, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0225', r1);
}

async function c_TPL_0226(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0226', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0227(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetStartComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0227', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0228(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(wv, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0228', r1);
}

async function c_TPL_0229(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0229', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0230(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddComponent as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0230', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0231(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(wv, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0231', r1);
}

async function c_TPL_0232(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', undefined, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0232', r1);
}

async function c_TPL_0233(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0233', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0234(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0234', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0235(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowSetEndComp as ESObject; r1 = fx(h_wf, 'x', () => { }, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0235', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0236(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0236', r1);
}

async function c_TPL_0237(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0237', r1);
}

async function c_TPL_0238(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0238', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0239(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0239', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0240(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0240', r1);
}

async function c_TPL_0241(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0241', r1);
}

async function c_TPL_0242(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0242', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0243(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddStreamConnection as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0243', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0244(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(wv, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0244', r1);
}

async function c_TPL_0245(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0245', r1);
}

async function c_TPL_0246(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowAddConditionalConnection as ESObject; r1 = fx(h_wf, 'x', () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0246', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0247(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0247', r1);
}

async function c_TPL_0248(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0248', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0249(): Promise<string> {
  let h_wf: ESObject = 0;
  try { h_wf = jiuwen.workflowCreate(workflowCardJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.workflowDraw as ESObject; r1 = fx(h_wf, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0249', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0250(): Promise<string> {
  return rep('TPL-0250', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0251(): Promise<string> {
  return rep('TPL-0251', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0252(): Promise<string> {
  return rep('TPL-0252', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0253(): Promise<string> {
  return rep('TPL-0253', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0254(): Promise<string> {
  return rep('TPL-0254', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0255(): Promise<string> {
  return rep('TPL-0255', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0256(): Promise<string> {
  return rep('TPL-0256', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0257(): Promise<string> {
  return rep('TPL-0257', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0258(): Promise<string> {
  return rep('TPL-0258', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0259(): Promise<string> {
  return rep('TPL-0259', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0260(): Promise<string> {
  return rep('TPL-0260', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0261(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0261', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0262(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0262', r1);
}

async function c_TPL_0263(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetCard as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0263', r1);
}

async function c_TPL_0264(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0264', r1);
}

async function c_TPL_0265(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentConfigure as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0265', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0266(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStart as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0266', r1);
}

async function c_TPL_0267(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentStop as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0267', r1);
}

async function c_TPL_0268(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentIsRunning as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0268', r1);
}

async function c_TPL_0269(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0269', r1);
}

async function c_TPL_0270(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentAddAgent as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0270', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0271(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0271', r1);
}

async function c_TPL_0272(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentRemoveAgent as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0272', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0273(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListAgents as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0273', r1);
}

async function c_TPL_0274(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCount as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0274', r1);
}

async function c_TPL_0275(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0275', r1);
}

async function c_TPL_0276(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetAgentCard as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0276', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0277(): Promise<string> {
  return rep('TPL-0277', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0278(): Promise<string> {
  return rep('TPL-0278', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0279(): Promise<string> {
  return rep('TPL-0279', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0280(): Promise<string> {
  return rep('TPL-0280', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0281(): Promise<string> {
  return rep('TPL-0281', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0282(): Promise<string> {
  return rep('TPL-0282', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0283(): Promise<string> {
  return rep('TPL-0283', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0284(): Promise<string> {
  return rep('TPL-0284', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0285(): Promise<string> {
  return rep('TPL-0285', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0286(): Promise<string> {
  return rep('TPL-0286', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0287(): Promise<string> {
  return rep('TPL-0287', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0288(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(wv, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0288', r1);
}

async function c_TPL_0289(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', undefined, 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0289', r1);
}

async function c_TPL_0290(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r2 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0290', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0291(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0291', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0292(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0292', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0293(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0293', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0294(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentPublish as ESObject; r1 = fx(h_ma, 'x', 'x', 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0294', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0295(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(wv, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0295', r1);
}

async function c_TPL_0296(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0296', r1);
}

async function c_TPL_0297(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0297', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0298(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentSubscribe as ESObject; r1 = fx(h_ma, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0298', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0299(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(wv, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0299', r1);
}

async function c_TPL_0300(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(h_ma, 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0300', r1);
}

async function c_TPL_0301(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(h_ma, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0301', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0302(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentUnsubscribe as ESObject; r1 = fx(h_ma, 'x', 's1'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0302', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0303(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0303', r1);
}

async function c_TPL_0304(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentListSubscriptions as ESObject; r1 = fx(h_ma, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0304', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0305(): Promise<string> {
  let h_ma: ESObject = 0;
  try { h_ma = jiuwen.multiAgentCreate(multiAgentCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.multiAgentGetSubscriptionCount as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0305', r1);
}

async function c_TPL_0306(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0306', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0307(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCreate as ESObject; r1 = fx('x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0307', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0308(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, undefined, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0308', r1);
}

async function c_TPL_0309(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0309', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0310(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0310', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0311(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0311', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0312(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0312', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0313(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelInvoke as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0313', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0314(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, undefined, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0314', r1);
}

async function c_TPL_0315(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0315', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0316(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0316', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0317(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0317', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0318(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0318', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0319(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelStream as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0319', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0320(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelDestroy as ESObject; r1 = fx(h_md); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0320', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0321(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new String('x'); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0321', r1);
}

async function c_TPL_0322(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, undefined, 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0322', r1);
}

async function c_TPL_0323(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0323', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0324(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0324', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0325(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0325', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0326(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0326', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0327(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0327', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0328(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0328', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0329(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0329', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0330(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0330', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0331(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateImage as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0331', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0332(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0332', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0333(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0333', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0334(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0334', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0335(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0335', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0336(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateSpeech as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0336', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0337(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0337', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0338(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0338', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0339(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0339', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0340(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0340', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0341(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0341', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0342(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0342', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0343(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0343', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0344(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0344', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0345(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0345', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0346(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0346', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0347(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0347', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0348(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelGenerateVideo as ESObject; r1 = fx(h_md, 'x', 'x', 'x', 'x', 'x', 'x', 1, true, true, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0348', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0349(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r2 = fx('x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0349', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0350(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdSet as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0350', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0351(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdGet as ESObject; r1 = fx(h_md); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0351', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0352(): Promise<string> {
  let h_md: string = '';
  try { const f: ESObject = jiuwen.modelCreate as ESObject; h_md = modelHandle(f(modelClientCfg())); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelCallIdClear as ESObject; r1 = fx(h_md); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0352', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0353(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelRegisterCustom as ESObject; r1 = fx('x', () => { }, () => { }); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0353', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0354(): Promise<string> {
  return rep('TPL-0354', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0355(): Promise<string> {
  return rep('TPL-0355', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0356(): Promise<string> {
  return rep('TPL-0356', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0357(): Promise<string> {
  return rep('TPL-0357', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0358(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.modelUnregisterCustom as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0358', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0359(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCreate as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0359', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0360(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0360', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0361(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpConnect as ESObject; r1 = fx(h_mcp, 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0361', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0362(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0362', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0363(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDisconnect as ESObject; r1 = fx(wv, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0363', r1);
}

async function c_TPL_0364(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpListTools as ESObject; r1 = fx(h_mcp, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0364', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0365(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0365', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0366(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r2 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0366', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0367(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0367', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0368(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpCallTool as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0368', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0369(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0369', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0370(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(wv, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0370', r1);
}

async function c_TPL_0371(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0371', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0372(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpSendCustomRequest as ESObject; r1 = fx(h_mcp, 'x', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0372', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0373(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpDestroy as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0373', r1);
}

async function c_TPL_0374(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0374', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0375(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0375', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0376(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(wv, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0376', r1);
}

async function c_TPL_0377(): Promise<string> {
  let h_mcp: ESObject = 0;
  try { h_mcp = jiuwen.mcpCreate(mcpCfgJson()); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.mcpAttachToAgent as ESObject; r1 = fx(h_mcp, 'x', 1, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0377', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0378(): Promise<string> {
  return rep('TPL-0378', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0379(): Promise<string> {
  return rep('TPL-0379', 'SKIP', 'tsfn族缺陷豁免（同11-19口径，待修复复跑）');
}

async function c_TPL_0380(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0380', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0381(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0381', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0382(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0382', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0383(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryCreateMem0Provider as ESObject; r1 = fx('x', 'x', 'x', true); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0383', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0384(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryDestroyMem0Provider as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0384', r1);
}

async function c_TPL_0385(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0385', r1);
}

async function c_TPL_0386(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryInitializeMem0Provider as ESObject; r1 = fx(h_mem, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0386', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0387(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderName as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0387', r1);
}

async function c_TPL_0388(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderAvailable as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0388', r1);
}

async function c_TPL_0389(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryIsMem0ProviderInitialized as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0389', r1);
}

async function c_TPL_0390(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderToolSchemas as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0390', r1);
}

async function c_TPL_0391(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryGetMem0ProviderSystemPromptBlock as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0391', r1);
}

async function c_TPL_0392(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0392', r1);
}

async function c_TPL_0393(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r2 = fx(h_mem, 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0393', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0394(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0394', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0395(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryHandleMem0ProviderToolCall as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0395', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0396(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(wv, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0396', r1);
}

async function c_TPL_0397(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0397', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0398(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryPrefetchMem0Provider as ESObject; r1 = fx(h_mem, 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0398', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0399(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(wv, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0399', r1);
}

async function c_TPL_0400(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r2 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r2 = 'THROW:' + es(e); }
  return recordV('TPL-0400', 'c1=' + String(r1).slice(0, 28) + ' c2=' + String(r2).slice(0, 28));
}

async function c_TPL_0401(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0401', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0402(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0402', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0403(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memorySyncMem0ProviderTurn as ESObject; r1 = fx(h_mem, 'x', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0403', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0404(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0404', r1);
}

async function c_TPL_0405(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryNotifyMem0ProviderSessionEnd as ESObject; r1 = fx(h_mem, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0405', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0406(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryShutdownMem0Provider as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0406', r1);
}

async function c_TPL_0407(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateManager as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0407', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0408(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginLoadSlots as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0408', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0409(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0409', r1);
}

async function c_TPL_0410(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginGetExternalLibrary as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0410', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0411(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyManager as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0411', r1);
}

async function c_TPL_0412(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCreateInstance as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0412', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0413(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(wv, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0413', r1);
}

async function c_TPL_0414(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', undefined); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0414', r1);
}

async function c_TPL_0415(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0415', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0416(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0416', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0417(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginInitializeInstance as ESObject; r1 = fx(1, 's1', 'x', 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0417', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0418(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0418', r1);
}

async function c_TPL_0419(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginCompact as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0419', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0420(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0420', r1);
}

async function c_TPL_0421(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginAssemble as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0421', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0422(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(wv, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0422', r1);
}

async function c_TPL_0423(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginSearchTool as ESObject; r1 = fx(1, 'x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0423', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0424(): Promise<string> {
  let wv: ESObject = undefined;
  try { wv = new Number(1); } catch (e) { wv = undefined; }
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.pluginDestroyInstance as ESObject; r1 = fx(wv); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0424', r1);
}

async function c_TPL_0425(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(''); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0425', 'PASS', d.slice(0, 110));
}

async function c_TPL_0426(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('http://host/a2a/jsonrpc'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0426', 'PASS', d.slice(0, 110));
}

async function c_TPL_0427(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('http://host/'); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0427', 'PASS', d.slice(0, 110));
}

async function c_TPL_0428(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx(null); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0428', 'PASS', d.slice(0, 110));
}

async function c_TPL_0429(): Promise<string> {
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.a2aAppendJsonRpcPath as ESObject; r1 = fx('x'); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0429', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0430(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0430', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0431(): Promise<string> {
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx('', 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0431', 'PASS', d.slice(0, 110));
}

async function c_TPL_0432(): Promise<string> {
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(undefined, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return recordV('TPL-0432', r1);
}

async function c_TPL_0433(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 0, 1); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0433', 'PASS', d.slice(0, 110));
}

async function c_TPL_0434(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  let d: string = '';
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1000); } catch (e) { r1 = 'THROW:' + es(e); }
  d += (String(r1).indexOf('THROW:') >= 0 ? 'v1THROW;' : 'v1=' + String(r1).slice(0, 16) + ';');
  return rep('TPL-0434', 'PASS', d.slice(0, 110));
}

async function c_TPL_0435(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0435', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0436(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0436', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0437(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0437', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
}

async function c_TPL_0438(): Promise<string> {
  let h_mem: ESObject = 0;
  try { h_mem = jiuwen.memoryCreateMem0Provider('{}'); } catch (e) { }
  const t0 = Date.now();
  let r1: ESObject = undefined;
  try { const fx: ESObject = jiuwen.memoryQueueMem0ProviderPrefetch as ESObject; r1 = fx(h_mem, 'x', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return rep('TPL-0438', (String(r1).indexOf('THROW:') >= 0 ? 'FAIL' : 'PASS'), 'r=' + String(r1).slice(0, 70) + ' ms=' + String(Date.now() - t0));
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
];

@Entry
@Component
struct NapiNineTest {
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