// NapiFixTest — 测试侧/环境 38 条内联修复补跑页（gen_fix_run.py, 2026-11-25）。
// 协议: hilog TAG=NapiFixTest, [FIX-xxxx] PASS|FAIL: detail; record 档。
import { hilog } from '@kit.PerformanceAnalysisKit';
import * as jiuwen from 'openjiuwen';
const DOMAIN = 0x0000;
const TAG = 'NapiFixTest';
const MOCK_REACT = '{"react_config":{"model_client_config":{"client_id":"fx-mc","client_provider":"openai","api_key":"sk-local-mock","api_base":"http://127.0.0.1:18085/v1"},"model_name":"mock-model","max_iterations":5}}';
const CARD1 = '{"agentId":"fx-a2a-1","name":"fx1","description":"fix-run","endpoint":"http://127.0.0.1:18201/a2a"}';
const CARD2 = '{"agentId":"fx-a2a-2","name":"fx2","description":"fix-run","endpoint":"http://127.0.0.1:18202/a2a"}';
const INVOKE_FN: (i: string, c: string) => string = (i: string, c: string): string => '{"status":"completed","artifacts":[{"artifactId":"a1","parts":[{"text":"fx-reply"}]}]}';
const STREAM_FN: (i: string, c: string, s: number) => void = (i: string, c: string, s: number): void => {};
const TOOL79 = '{"id":"fx-t79","name":"fxtool79","description":"fix","input_params":{"type":"object"}}';
const TOOL83 = '{"id":"fx-t83","name":"fxtool83","description":"fix","input_params":{"type":"object"}}';
const PROV1 = '{"kind":"react","card":{"id":"fx-ma-1","name":"n1","description":"d"}}';
const PROV2 = '{"kind":"react","card":{"id":"fx-ma-2","name":"n2","description":"d"}}';
const FXCB: (i: string) => string = (i: string): string => '{"ok":true}';
let CHUNK41: string = '';
const ONCHUNK41: (t: string, p: string) => void = (t: string, p: string): void => { CHUNK41 += t + ';'; };
let EVT72: string = '';
const ONEVT72: (t: string, p: string) => void = (t: string, p: string): void => { EVT72 += t + ';'; };
const WFNB: (i: string) => string = (i: string): string => '{"ok":true}';
const WFROUTER: (o: string) => string = (o: string): string => 'fx-comp15';
const CB_CANCEL: (r: string, t: string) => void = (r: string, t: string): void => {};
const CB_REPLY: (r: string, t?: string) => void = (r: string, t?: string): void => {};
const CB_STREAMTASK: (s: string) => void = (s: string): void => {};
const CB_FRAME: (f: string) => void = (f: string): void => {};
const MOCKFLAT = '{"model_name":"mock-model","model_provider":"openai","api_key":"sk-local-mock","api_base":"http://10.100.91.24:18085/v1","max_iterations":5}';

function es(e: Error | string): string { return (e as Error)?.message ?? String(e); }
function sleepMs(ms: number): Promise<void> { return new Promise<void>((r) => setTimeout(r, ms)); }
function rep(id: string, v: string, detail: string): string {
  const line = '[' + id + '] ' + v + ': ' + detail;
  hilog.info(DOMAIN, TAG, '%{public}s', line);
  return line;
}

function eqV(id: string, actual: string, expected: string): string {
  return rep(id, actual === expected ? 'PASS' : 'FAIL', '预期 ' + expected + ' 实测 ' + actual.slice(0, 80));
}
function numV(id: string, n: ESObject, expected: number): string {
  return rep(id, Number(n) === expected ? 'PASS' : 'FAIL', '预期 ' + String(expected) + ' 实测 ' + String(n).slice(0, 80));
}
function gtV(id: string, n: ESObject): string {
  return rep(id, Number(n) > 0 ? 'PASS' : 'FAIL', '预期>0 实测 ' + String(n).slice(0, 80));
}
function undefV(id: string, v: ESObject): string {
  return rep(id, (v === undefined || v === null || String(v) === 'undefined') ? 'PASS' : 'FAIL', '预期 undefined 实测 ' + String(v).slice(0, 80));
}
function boolV(id: string, cond: boolean): string {
  return rep(id, cond === true ? 'PASS' : 'FAIL', '预期条件成立 实测 ' + String(cond));
}
function containsV(id: string, s: string, sub: string): string {
  return rep(id, s.indexOf(sub) >= 0 ? 'PASS' : 'FAIL', '预期含[' + sub + '] 实测 ' + s.slice(0, 90));
}
function codeV(id: string, s: string, code: number): string {
  let got = 'parse-fail';
  try { got = String((JSON.parse(s) as Record<string, ESObject>)['code']); } catch (e) { }
  return rep(id, got === String(code) ? 'PASS' : 'FAIL', '预期 code=' + String(code) + ' 实测 ' + s.slice(0, 90));
}
async function c_FIX_0001(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentCreate('dx-f1', '双工1', '簇③', MOCK_REACT); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0001', String(r1), 'dx-f1');
}
async function c_FIX_0002(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentCreate('dx-f2', '双工2', '簇③', MOCK_REACT); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0002', String(r1), 'dx-f2');
}
async function c_FIX_0003(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.duplexAgentCreate('dx-c1', 'n', 'd', MOCK_REACT); } catch (e) { }
  try { r1 = jiuwen.duplexAgentConfigure('dx-c1', '{bad-json'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0003', String(r1), 120102);
}
async function c_FIX_0004(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.duplexAgentCreate('dx-c2', 'n', 'd', MOCK_REACT); } catch (e) { }
  try { r1 = jiuwen.duplexAgentAddTool('dx-c2', '{bad-card'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0004', String(r1), 120102);
}
async function c_FIX_0005(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.duplexAgentCreate('dx-c3', 'n', 'd', MOCK_REACT); } catch (e) { }
  try { r1 = jiuwen.duplexAgentInvoke('dx-c3', '{bad-inputs'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0005', String(r1), 120102);
}
async function c_FIX_0006(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentFlushFinalOutput('{"output":123}', 'fx-tool'); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0006', r1);
}
async function c_FIX_0007(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentParkGatedToolCall('fx-s50', '{"call_id":"gc-50","tool_name":"demo_tool","arguments_json":"{}"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0007', r1);
}
async function c_FIX_0008(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.duplexAgentParkGatedToolCall('fx-s56', '{"call_id":"gc-56"}'); } catch (e) { }
  try { r1 = jiuwen.duplexAgentApproveGatedToolCall('fx-s56', 'gc-56'); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0008', r1);
}
async function c_FIX_0009(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.duplexAgentParkGatedToolCall('fx-s58', '{"call_id":"gc-58"}'); } catch (e) { }
  try { r1 = jiuwen.duplexAgentMarkGatedToolCallBackground('fx-s58', 'gc-58'); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0009', r1);
}
async function c_FIX_0010(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentGetGatedToolCall('fx-none', 'no-such-call'); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0010', String(r1), 'null');
}
async function c_FIX_0011(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.duplexAgentParkGatedToolCall('fx-s69', '{"call_id":"gc-69"}'); } catch (e) { }
  try { jiuwen.duplexAgentApproveGatedToolCall('fx-s69', 'gc-69'); } catch (e) { }
  try { r1 = jiuwen.duplexAgentIsGatedToolCallApproved('fx-s69', 'gc-69'); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0011', r1, 1);
}
async function c_FIX_0012(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.duplexAgentParkGatedToolCall('fx-s72', '{"call_id":"gc-72"}'); } catch (e) { }
  try { r1 = jiuwen.duplexAgentCanExecuteGatedToolCall('fx-s72', 'gc-72'); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0012', r1, 0);
}
async function c_FIX_0013(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.a2aServerRegisterHandler('fx-a2a-1', INVOKE_FN); } catch (e) { }
  try { r1 = jiuwen.a2aServerStart(CARD1, '{"agentId":"fx-a2a-1","port":18201}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return gtV('FIX-0013', r1);
}
async function c_FIX_0014(): Promise<string> {
  let r1: ESObject = undefined; let r2: ESObject = undefined;
  try { jiuwen.a2aServerRegisterHandler('fx-a2a-1', INVOKE_FN); jiuwen.a2aServerRegisterHandler('fx-a2a-2', INVOKE_FN); } catch (e) { }
  try { r1 = jiuwen.a2aServerStart(CARD1, '{"agentId":"fx-a2a-1","port":18201}'); } catch (e) { r1 = 'THROW:' + es(e); }
  try { r2 = jiuwen.a2aServerStart(CARD2, '{"agentId":"fx-a2a-2","port":18202}'); } catch (e) { r2 = 'THROW:' + es(e); }
  return boolV('FIX-0014', Number(r1) > 0 && Number(r2) > 0 && Number(r1) !== Number(r2));
}
async function c_FIX_0015(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { jiuwen.a2aServerRegisterHandler('fx-a2a-1', INVOKE_FN); } catch (e) { }
  try { h = jiuwen.a2aServerStart(CARD1, '{"agentId":"fx-a2a-1","port":18201}') as number; } catch (e) { }
  try { r1 = jiuwen.a2aServerIsRunning(h); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0015', r1, 1);
}
async function c_FIX_0016(): Promise<string> {
  let ch: number = -1; let req: string = ''; let r1: ESObject = undefined;
  try { jiuwen.a2aServerRegisterHandler('fx-a2a-1', INVOKE_FN, STREAM_FN); } catch (e) { }
  try { jiuwen.a2aServerStart(CARD1, '{"agentId":"fx-a2a-1","port":18201}') as number; } catch (e) { }
  try { ch = jiuwen.a2aCreate('{"endpoint":"http://127.0.0.1:18201/a2a","verify_ssl":false}') as number; } catch (e) { }
  try { req = jiuwen.a2aBuildSendMessageRequest('{"query":"hi"}'); } catch (e) { req = ''; }
  try { r1 = jiuwen.a2aSendStreamingStart(ch, req); } catch (e) { r1 = 'THROW:' + es(e); }
  return gtV('FIX-0016', r1);
}
async function c_FIX_0017(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { r1 = jiuwen.sysOperationExecuteCmd(h, 'echo hi'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0017', String(r1), 199000);
}
async function c_FIX_0018(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { r1 = jiuwen.sysOperationExecuteCmd(h, 'echo hi', '/data/el2'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0018', String(r1), 199000);
}
async function c_FIX_0019(): Promise<string> {
  let h: number = -1; let r2: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { jiuwen.sysOperationWriteFile(h, '/data/storage/el2/base/cache/fx-159.txt', 'napi-hello'); } catch (e) { }
  try { r2 = jiuwen.sysOperationReadFile(h, '/data/storage/el2/base/cache/fx-159.txt'); } catch (e) { r2 = 'THROW:' + es(e); }
  return containsV('FIX-0019', String(r2), 'napi-hello');
}
async function c_FIX_0020(): Promise<string> {
  let h: number = -1; let r2: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { jiuwen.sysOperationWriteFile(h, '/data/storage/el2/base/cache/fx-160.txt', 'utf8-content'); } catch (e) { }
  try { r2 = jiuwen.sysOperationReadFile(h, '/data/storage/el2/base/cache/fx-160.txt', 'utf-8'); } catch (e) { r2 = 'THROW:' + es(e); }
  return containsV('FIX-0020', String(r2), 'utf8-content');
}
async function c_FIX_0021(): Promise<string> {
  let KVH: number = 0; let r1: ESObject = undefined;
  try { KVH = jiuwen.kvConnect('{"type":"in_process"}') as number; } catch (e) { }
  try { jiuwen.kvPut(KVH, 'k-str', '"hello"'); } catch (e) { }
  try { r1 = jiuwen.kvGet(KVH, 'k-str'); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0021', String(r1), '"hello"');
}
async function c_FIX_0022(): Promise<string> {
  let KVH: number = 0; let r1: ESObject = undefined;
  try { KVH = jiuwen.kvConnect('{"type":"in_process"}') as number; } catch (e) { }
  try { jiuwen.kvPut(KVH, '', '"empty-key-val"'); } catch (e) { }
  try { r1 = jiuwen.kvGet(KVH, ''); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0022', String(r1), '"empty-key-val"');
}
async function c_FIX_0023(): Promise<string> {
  let KVH: number = 0; let r1: ESObject = undefined;
  try { KVH = jiuwen.kvConnect('{"type":"in_process"}') as number; } catch (e) { }
  try { jiuwen.kvPut(KVH, 'k-str', '"v"'); } catch (e) { }
  try { r1 = jiuwen.kvExists(KVH, 'k-str'); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0023', r1, 1);
}
async function c_FIX_0024(): Promise<string> {
  let KVH: number = 0; let r1: ESObject = undefined;
  try { KVH = jiuwen.kvConnect('{"type":"in_process"}') as number; } catch (e) { }
  try { jiuwen.kvPut(KVH, 'k-d1', '"1"'); } catch (e) { }
  try { jiuwen.kvPut(KVH, 'k-d2', '"2"'); } catch (e) { }
  try { r1 = jiuwen.kvDeleteBatch(KVH, '["k-d1","k-d2"]'); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0024', String(r1), '2');
}
async function c_FIX_0025(): Promise<string> {
  let KVH: number = 0; let r1: ESObject = undefined;
  try { KVH = jiuwen.kvConnect('{"type":"in_process"}') as number; } catch (e) { }
  try { jiuwen.kvPut(KVH, 'k-d3', '"3"'); } catch (e) { }
  try { r1 = jiuwen.kvDeleteBatch(KVH, '["k-d3","k-missing2"]'); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0025', r1, 1);
}
async function c_FIX_0026(): Promise<string> {
  let CKH: number = 0; let r1: ESObject = undefined;
  try { CKH = jiuwen.checkpointCreate('{"type":"in_memory"}') as number; } catch (e) { }
  try { jiuwen.checkpointSave(CKH, 'fx-s83', '{"version":1,"messages":[{"role":"user","content":"hi"}]}'); } catch (e) { }
  try { r1 = jiuwen.checkpointExists(CKH, 'fx-s83'); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0026', r1, 1);
}
async function c_FIX_0027(): Promise<string> {
  let CKH: number = 0; let gd: number = -1;
  try { CKH = jiuwen.checkpointCreate('{"type":"in_memory"}') as number; } catch (e) { }
  try { jiuwen.checkpointSetDefault(CKH); } catch (e) { }
  try { gd = jiuwen.checkpointGetDefault() as number; } catch (e) { }
  return gtV('FIX-0027', gd);
}
async function c_FIX_0028(): Promise<string> {
  let CEH: ESObject = ''; let r1: ESObject = undefined;
  try { CEH = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  try { CEH = jiuwen.contextCreate(CEH, 'fx-c139', 'fx-s139'); } catch (e) { }
  try { r1 = jiuwen.contextSize(CEH); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0028', r1, 0);
}
async function c_FIX_0029(): Promise<string> {
  let CEH: ESObject = ''; let r1: ESObject = undefined;
  try { CEH = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  try { CEH = jiuwen.contextCreate(CEH, 'fx-c140', 'fx-s140'); } catch (e) { }
  try { jiuwen.contextAddMessages(CEH, '[{"role":"user","content":"m1"},{"role":"assistant","content":"m2"},{"role":"user","content":"m3"}]'); } catch (e) { }
  try { r1 = jiuwen.contextSize(CEH); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0029', r1, 3);
}
async function c_FIX_0030(): Promise<string> {
  let CEH: ESObject = ''; let r1: ESObject = undefined;
  try { CEH = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  try { CEH = jiuwen.contextCreate(CEH, 'fx-c146', 'fx-s146'); } catch (e) { }
  try { r1 = jiuwen.contextSessionId(CEH); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0030', String(r1), 'fx-s146');
}
async function c_FIX_0031(): Promise<string> {
  let CEH: ESObject = ''; let r1: ESObject = undefined;
  try { CEH = jiuwen.contextEngineCreate('{}'); } catch (e) { }
  try { CEH = jiuwen.contextCreate(CEH, 'fx-c148', 'fx-s148'); } catch (e) { }
  try { r1 = jiuwen.contextId(CEH); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0031', String(r1), 'fx-c148');
}
async function c_FIX_0032(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.agentCreate('fx-agt34', 'n', 'd'); } catch (e) { }
  try { jiuwen.agentAddTool('fx-agt34', '{"id":"t34","name":"weather","description":"查天气","input_params":{"type":"object"}}'); } catch (e) { }
  try { r1 = jiuwen.agentRemoveTool('fx-agt34', 'weather'); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0032', r1, 1);
}
async function c_FIX_0033(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { jiuwen.runnerAddCallbackTool(FXCB, TOOL79, 'fx-tag79'); } catch (e) { }
  try { r1 = jiuwen.runnerGetResource('tool', 'fx-t79'); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0033', String(r1), '"found":true');
}
async function c_FIX_0034(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { r1 = jiuwen.runnerGetResource('tool', 'fx-no-such-80'); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0034', String(r1), '"found":false');
}
async function c_FIX_0035(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { jiuwen.runnerAddCallbackTool(FXCB, TOOL83, 'fx-tag83'); } catch (e) { }
  try { r1 = jiuwen.runnerRemoveResource('tool', 'fx-t83'); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0035', String(r1), '"removed":true');
}
async function c_FIX_0036(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { r1 = jiuwen.runnerRemoveResource('tool', 'fx-no-such-84'); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0036', String(r1), '"removed":false');
}
async function c_FIX_0037(): Promise<string> {
  let mah: number = -1; let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { mah = jiuwen.multiAgentCreate('{"kind":"handoff","card":{"id":"fx-team1","name":"t1","description":"d"}}') as number; } catch (e) { }
  try { jiuwen.multiAgentAddAgent(mah, PROV1); } catch (e) { }
  try { jiuwen.multiAgentAddAgent(mah, PROV2); } catch (e) { }
  try { r1 = jiuwen.multiAgentGetAgentCount(mah); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0037', String(r1), '2');
}
async function c_FIX_0038(): Promise<string> {
  let mah: number = -1; let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { mah = jiuwen.multiAgentCreate('{"kind":"handoff","card":{"id":"fx-team2","name":"t2","description":"d"}}') as number; } catch (e) { }
  try { jiuwen.multiAgentAddAgent(mah, PROV1); } catch (e) { }
  try { jiuwen.multiAgentSubscribe(mah, 'fx-ma-1', 'fx-topic'); } catch (e) { }
  try { r1 = jiuwen.multiAgentGetSubscriptionCount(mah); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0038', r1, 1);
}
async function c_FIX_0039(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.contextHasProcessor('fx-unknown-proc'); } catch (e) { r1 = 'THROW:' + es(e); }
  return numV('FIX-0039', r1, 0);
}
async function c_FIX_0040(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { jiuwen.sysOperationWriteFile(h, '/data/storage/el2/base/cache/fx-dir/a.txt', 'a'); } catch (e) { }
  try { jiuwen.sysOperationWriteFile(h, '/data/storage/el2/base/cache/fx-dir/b.txt', 'b'); } catch (e) { }
  try { r1 = jiuwen.sysOperationListFiles(h, '/data/storage/el2/base/cache/fx-dir', false); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0040', String(r1), 'a.txt');
}
async function c_FIX_0041(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { r1 = jiuwen.sysOperationListFiles(h, '/data/storage/el2/base/cache/fx-empty-' + String(Date.now()), false); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0041', String(r1), 199000);
}
async function c_FIX_0042(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { jiuwen.sysOperationWriteFile(h, '/data/storage/el2/base/cache/fx-dir/a.txt', 'a'); } catch (e) { }
  try { r1 = jiuwen.sysOperationSearchFiles(h, '/data/storage/el2/base/cache/fx-dir', 'a.txt'); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0042', String(r1), 'a.txt');
}
async function c_FIX_0043(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { r1 = jiuwen.sysOperationSearchFiles(h, '/data/storage/el2/base/cache/fx-dir', 'fx-zzz-none'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0043', String(r1), 0);
}
async function c_FIX_0044(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { r1 = jiuwen.sysOperationExecuteCode(h, 'napi-code-ok', 'js'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0044', String(r1), 199000);
}
async function c_FIX_0045(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { r1 = jiuwen.sysOperationExecuteCode(h, 'napi-code-ok', 'js', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0045', String(r1), 199000);
}
async function c_FIX_0046(): Promise<string> {
  let h: number = -1; let r1: ESObject = undefined;
  try { h = jiuwen.sysOperationCreate('{}') as number; } catch (e) { }
  try { r1 = jiuwen.sysOperationExecuteCode(h, 'import time; time.sleep(5)', 'python', 1); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0046', String(r1), 199000);
}
async function c_FIX_0047(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.agentCreate('fx-agt38', 'n', 'd'); } catch (e) { }
  try { r1 = jiuwen.agentRegisterSkill('fx-agt38', '"/data/local/tmp/fx-skill-38"'); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0047', r1);
}
async function c_FIX_0048(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.agentCreate('fx-agt41', 'n', 'd'); } catch (e) { }
  try { r1 = jiuwen.agentStream('fx-agt41', 'hi', '', ONCHUNK41); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0048', String(r1), 'started');
}
async function c_FIX_0049(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.agentStream('fx-none-44', 'hi', '', ONCHUNK41); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0049', String(r1), 120100);
}
async function c_FIX_0050(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.agentAddCallbackTool('fx-none-49', TOOL79, FXCB); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0050', String(r1), 120100);
}
async function c_FIX_0051(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.agentCreate('fx-agt64', 'n', 'd'); } catch (e) { }
  try { jiuwen.agentConfigure('fx-agt64', '{"model_client_config":{"client_id":"fx-mc64","client_provider":"openai","api_key":"sk-local-mock","api_base":"http://127.0.0.1:18085/v1"},"model_name":"mock-model","max_iterations":5}'); jiuwen.runnerStart(); } catch (e) { }
  try { r1 = jiuwen.runnerRunAgent('fx-agt64', '{"query":"hi"}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0051', String(r1), '"answer"');
}
async function c_FIX_0052(): Promise<string> {
  let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { r1 = jiuwen.runnerAddCallbackTool(FXCB, TOOL79, 'fx-tag74'); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0052', String(r1), 'added_callback');
}
async function c_FIX_0053(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentStream('fx-none-29', '{"query":"hi"}', '', ONCHUNK41); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0053', String(r1), 120100);
}
async function c_FIX_0054(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentSetRemoteA2aCancelHandler(CB_CANCEL); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0054', r1);
}
async function c_FIX_0055(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentSetReplyIdBindHandler(CB_REPLY); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0055', r1);
}
async function c_FIX_0056(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.duplexAgentSetStreamTaskBindHandler(CB_STREAMTASK); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0056', r1);
}
async function c_FIX_0057(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.sessionWriteStream('fx-s100', '{"type":"llm_output","index":0,"payload":{"content":"hi"}}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0057', String(r1), 121000);
}
async function c_FIX_0058(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.sessionWriteStream('fx-s102', 'not-json{'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0058', String(r1), 121001);
}
async function c_FIX_0059(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.sessionGetEnv('fx-s105', undefined as ESObject as string); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0059', String(r1), 'null');
}
async function c_FIX_0060(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.sessionGetEnv('fx-s108', ''); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0060', String(r1), 121001);
}
async function c_FIX_0061(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.sessionGetState('fx-s110', undefined as ESObject as string); } catch (e) { r1 = 'THROW:' + es(e); }
  return eqV('FIX-0061', String(r1), 'null');
}
async function c_FIX_0062(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.sessionUpdateState('fx-s113', '[bad'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0062', String(r1), 121001);
}
async function c_FIX_0063(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.sessionMarkSuperseded('fx-s115', 'fx-task115'); } catch (e) { r1 = 'THROW:' + es(e); }
  return undefV('FIX-0063', r1);
}
async function c_FIX_0064(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.remoteAgentAccessInvokeStreaming(999999, '{"query":"hi"}', CB_FRAME); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0064', String(r1), 121202);
}
async function c_FIX_0065(): Promise<string> {
  let card: string = '';
  try { jiuwen.a2aServerRegisterHandler('fx-a2a-1', INVOKE_FN); } catch (e) { }
  try { jiuwen.a2aServerStart(CARD1, '{"agentId":"fx-a2a-1","port":18201}') as number; } catch (e) { }
  try { card = jiuwen.a2aFetchAgentCard('http://127.0.0.1:18201'); } catch (e) { card = 'THROW:' + es(e); }
  return containsV('FIX-0065', String(card), '"name":"fx1"');
}
async function c_FIX_0066(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.a2aServerRegisterHandler('fx-a2a-11', INVOKE_FN); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0066', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0067(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.a2aServerRegisterHandler('fx-a2a-12', INVOKE_FN); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0067', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0068(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.a2aServerRegisterExecutor('fx-a2a-19'); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0068', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0069(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.a2aServerSetTaskStoreInMemory('fx-a2a-21'); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0069', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0070(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.a2aServerSetTaskStoreRedis('fx-a2a-22', 'bad-url'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0070', String(r1), 120404);
}
async function c_FIX_0071(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.a2aServerSetTaskStoreRedis('fx-a2a-23', 'redis://127.0.0.1:1/0'); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0071', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0072(): Promise<string> {
  let req: string = ''; let r1: ESObject = undefined;
  try { jiuwen.a2aServerRegisterHandler('fx-a2a-11', INVOKE_FN); jiuwen.a2aServerRegisterExecutor('fx-a2a-11'); } catch (e) { }
  try { req = jiuwen.a2aBuildSendMessageRequest('{"query":"hi"}'); } catch (e) { req = ''; }
  try { r1 = jiuwen.a2aServerHandleRequest('fx-a2a-11', req, undefined, ONEVT72); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0072', String(r1).indexOf('"result_type":"error"') < 0 || EVT72.indexOf('a2a_event') >= 0);
}
async function c_FIX_0073(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.a2aServerHandleRequest('fx-a2a-11', '{"jsonrpc":"2.0","id":7,"method":"methods/fx-unknown","params":{}}'); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0073', String(r1), '-32601');
}
async function c_FIX_0074(): Promise<string> {
  let ch: number = -1; let resp: string = ''; let r1: ESObject = undefined; let taskId: string = '';
  try { jiuwen.a2aServerRegisterHandler('fx-a2a-1', INVOKE_FN); jiuwen.a2aServerSetTaskStoreInMemory('fx-a2a-1'); } catch (e) { }
  try { jiuwen.a2aServerStart(CARD1, '{"agentId":"fx-a2a-1","port":18201}') as number; } catch (e) { }
  try { ch = jiuwen.a2aCreate('{"endpoint":"http://127.0.0.1:18201/a2a","verify_ssl":false}') as number; } catch (e) { }
  try { resp = jiuwen.a2aSendMessage(ch, jiuwen.a2aBuildSendMessageRequest('{"query":"hi"}')); } catch (e) { resp = 'THROW:' + es(e); }
  try { const mm = String(resp).match(/"id"\s*:\s*"([^"]+)"/); if (mm) { taskId = mm[1]; } } catch (e) { taskId = ''; }
  try { r1 = jiuwen.a2aGetTask(ch, taskId); } catch (e) { r1 = 'THROW:' + es(e); }
  return containsV('FIX-0074', String(r1), '"status"');
}
async function c_FIX_0075(): Promise<string> {
  let wfh: number = -1; let r1: ESObject = undefined;
  try { wfh = jiuwen.workflowCreate('{"id":"fx-wf15","name":"n","description":"d"}') as number; } catch (e) { }
  try { r1 = jiuwen.workflowAddComponent(wfh, 'fx-comp15', WFNB); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0075', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0076(): Promise<string> {
  let wfh: number = -1; let r1: ESObject = undefined;
  try { wfh = jiuwen.workflowCreate('{"id":"fx-wf24","name":"n","description":"d"}') as number; } catch (e) { }
  try { jiuwen.workflowAddComponent(wfh, 'fx-comp15', WFNB); } catch (e) { }
  try { r1 = jiuwen.workflowAddConditionalConnection(wfh, 'fx-comp15', WFROUTER); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0076', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0077(): Promise<string> {
  let wfh: number = -1; let r1: ESObject = undefined;
  try { wfh = jiuwen.workflowCreate('{"id":"fx-wf25","name":"n","description":"d"}') as number; } catch (e) { }
  try { r1 = jiuwen.workflowAddConditionalConnection(wfh, 'fx-comp15', undefined as ESObject as (o: string) => string); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0077', String(r1), 120701);
}
async function c_FIX_0078(): Promise<string> {
  let mah: number = -1; let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { mah = jiuwen.multiAgentCreate('{"kind":"handoff","card":{"id":"fx-team82","name":"t","description":"d"}}') as number; } catch (e) { }
  try { jiuwen.multiAgentAddAgent(mah, PROV1); } catch (e) { }
  try { r1 = jiuwen.multiAgentSubscribe(mah, 'fx-ma-1', 'fx-topic82'); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0078', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0079(): Promise<string> {
  let mah: number = -1; let r1: ESObject = undefined;
  try { jiuwen.runnerStart(); } catch (e) { }
  try { mah = jiuwen.multiAgentCreate('{"kind":"handoff","card":{"id":"fx-team84","name":"t","description":"d"}}') as number; } catch (e) { }
  try { jiuwen.multiAgentAddAgent(mah, PROV1); } catch (e) { }
  try { jiuwen.multiAgentSubscribe(mah, 'fx-ma-1', 'fx-topic84'); } catch (e) { }
  try { r1 = jiuwen.multiAgentUnsubscribe(mah, 'fx-ma-1', 'fx-topic84'); } catch (e) { r1 = 'THROW:' + es(e); }
  return boolV('FIX-0079', String(r1).indexOf('"result_type":"error"') < 0);
}
async function c_FIX_0080(): Promise<string> {
  let r1: ESObject = undefined;
  try { r1 = jiuwen.mcpAttachToAgent(999999, 'fx-agt39'); } catch (e) { r1 = 'THROW:' + es(e); }
  return codeV('FIX-0080', String(r1), 121100);
}
const CASE_IDS: string[] = ['FIX-0001', 'FIX-0002', 'FIX-0003', 'FIX-0004', 'FIX-0005', 'FIX-0006', 'FIX-0007', 'FIX-0008', 'FIX-0009', 'FIX-0010', 'FIX-0011', 'FIX-0012', 'FIX-0013', 'FIX-0014', 'FIX-0015', 'FIX-0016', 'FIX-0017', 'FIX-0018', 'FIX-0019', 'FIX-0020', 'FIX-0021', 'FIX-0022', 'FIX-0023', 'FIX-0024', 'FIX-0025', 'FIX-0026', 'FIX-0027', 'FIX-0028', 'FIX-0029', 'FIX-0030', 'FIX-0031', 'FIX-0032', 'FIX-0033', 'FIX-0034', 'FIX-0035', 'FIX-0036', 'FIX-0037', 'FIX-0038', 'FIX-0039', 'FIX-0040', 'FIX-0041', 'FIX-0042', 'FIX-0043', 'FIX-0044', 'FIX-0045', 'FIX-0046', 'FIX-0047', 'FIX-0048', 'FIX-0049', 'FIX-0050', 'FIX-0051', 'FIX-0052', 'FIX-0053', 'FIX-0054', 'FIX-0055', 'FIX-0056', 'FIX-0057', 'FIX-0058', 'FIX-0059', 'FIX-0060', 'FIX-0061', 'FIX-0062', 'FIX-0063', 'FIX-0064', 'FIX-0065', 'FIX-0066', 'FIX-0067', 'FIX-0068', 'FIX-0069', 'FIX-0070', 'FIX-0071', 'FIX-0072', 'FIX-0073', 'FIX-0074', 'FIX-0075', 'FIX-0076', 'FIX-0077', 'FIX-0078', 'FIX-0079', 'FIX-0080'];
const CASE_FNS: Array<() => Promise<string>> = [c_FIX_0001, c_FIX_0002, c_FIX_0003, c_FIX_0004, c_FIX_0005, c_FIX_0006, c_FIX_0007, c_FIX_0008, c_FIX_0009, c_FIX_0010, c_FIX_0011, c_FIX_0012, c_FIX_0013, c_FIX_0014, c_FIX_0015, c_FIX_0016, c_FIX_0017, c_FIX_0018, c_FIX_0019, c_FIX_0020, c_FIX_0021, c_FIX_0022, c_FIX_0023, c_FIX_0024, c_FIX_0025, c_FIX_0026, c_FIX_0027, c_FIX_0028, c_FIX_0029, c_FIX_0030, c_FIX_0031, c_FIX_0032, c_FIX_0033, c_FIX_0034, c_FIX_0035, c_FIX_0036, c_FIX_0037, c_FIX_0038, c_FIX_0039, c_FIX_0040, c_FIX_0041, c_FIX_0042, c_FIX_0043, c_FIX_0044, c_FIX_0045, c_FIX_0046, c_FIX_0047, c_FIX_0048, c_FIX_0049, c_FIX_0050, c_FIX_0051, c_FIX_0052, c_FIX_0053, c_FIX_0054, c_FIX_0055, c_FIX_0056, c_FIX_0057, c_FIX_0058, c_FIX_0059, c_FIX_0060, c_FIX_0061, c_FIX_0062, c_FIX_0063, c_FIX_0064, c_FIX_0065, c_FIX_0066, c_FIX_0067, c_FIX_0068, c_FIX_0069, c_FIX_0070, c_FIX_0071, c_FIX_0072, c_FIX_0073, c_FIX_0074, c_FIX_0075, c_FIX_0076, c_FIX_0077, c_FIX_0078, c_FIX_0079, c_FIX_0080];

@Entry
@Component
struct NapiFixTest {
  @State lines: string[] = [];
  @State done: number = 0; @State total: number = CASE_IDS.length;
  @State pass: number = 0; @State fail: number = 0; @State skip: number = 0;
  @State running: boolean = false;
  aboutToAppear(): void { this.runAll(); }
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
      Text(`NapiFixTest ${this.done}/${this.total} P${this.pass} F${this.fail} S${this.skip}`).fontSize(15).fontWeight(FontWeight.Bold).margin(6)
      Button('重跑').onClick(() => { this.runAll(); }).margin(4)
      List() { ForEach(this.lines, (l: string) => { ListItem() { Text(l).fontSize(10).margin({ left: 4, right: 4 }) } }, (l: string) => l.slice(0, 28) + Math.random()) }.layoutWeight(1)
    }.width('100%').height('100%')
  }
}
