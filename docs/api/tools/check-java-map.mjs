#!/usr/bin/env node
// 核对 docs/api/data/demo.js 的逐行 Java 映射与 Jiuwen-BBP 的对照报告是否仍一致。
//
// demo.js 的「Java BBP 对应接口」列按该报告建立，报告重新生成后（类增减、
// 编号变化）需要重新对照。本工具做三件事：
//   1. demo.js 里带 java 映射的行 → FQCN 是否仍在报告类清单里
//   2. 每行 javaLinks 指向的小节是否就是该类实际所在的小节
//   3. 标「—」的行 → 其 Rust 名是否其实已有 Java 对应（反向漏配）
//
// 用法：
//   node docs/api/tools/check-java-map.mjs [报告html路径]
//
// 注意：报告的 HTML 里有个别行漏了 <tr> 标签，所以必须用 <td class="path">
// 作为行标记来抽取类清单，用 <tr> 会少数几个类。
import fs from 'fs';
import vm from 'vm';
import path from 'path';
import { REPO_ROOT, DATA_DIR } from './lib.mjs';

// 报告在仓库之外（与本仓同级的 Jiuwen-BBP），相对 data 目录要上溯 4 层
const REPORT = process.argv[2]
  || path.resolve(DATA_DIR, '../../../../Jiuwen-BBP/reports/demo-java-kernel-imports_76.html');

if (!fs.existsSync(REPORT)) {
  console.error(`找不到报告：${REPORT}\n用法：node check-java-map.mjs [报告html路径]`);
  process.exit(2);
}

const html = fs.readFileSync(REPORT, 'utf8');
const strip = s => s.replace(/<[^>]*>/g, ' ')
  .replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&')
  .replace(/&nbsp;/g, ' ').replace(/\s+/g, ' ').trim();

// ---- 报告：按小节抽类清单（用 td.path 而非 <tr>）----
const secs = {};            // t1 -> [类名]
const secOf = {};           // 类名 -> t1
for (const m of html.matchAll(/id="(t\d)"[^>]*>([\s\S]*?)(?=id="t\d"|$)/g)) {
  secs[m[1]] = [...m[2].matchAll(/<td class="path">([\s\S]*?)<\/td>/g)].map(td => strip(td[1])).filter(Boolean);
  for (const c of secs[m[1]]) secOf[c] = m[1];
}
const allClasses = new Set(Object.values(secs).flat());
const shortNames = new Set([...allClasses].map(c => c.split('.').pop()));
console.log(`报告：${path.basename(REPORT)}`);
console.log(`类清单：${Object.entries(secs).map(([k, v]) => `${k}=${v.length}`).join('  ')}   去重合计 ${allClasses.size}`);
const plain = strip(html);
const claim = (plain.match(/合计\s*(\d+)\s*类/) || [])[1];
console.log(`（报告自称 ${claim || '?'} 类${claim && +claim !== allClasses.size ? ' ← 与抽到的数不符，检查解析口径' : ''}）`);

// ---- demo.js 行 ----
const ctx = {}; vm.createContext(ctx);
vm.runInContext(fs.readFileSync(path.join(DATA_DIR, 'demo.js'), 'utf8'), ctx);
vm.runInContext('globalThis.__d = DOC_DEMO[0];', ctx);
const groups = ctx.__d.methodsGroups || [];
let rows = [];
for (const g of groups) rows = rows.concat((g.rows || []).map(r => ({ ...r, _g: g.title })));
console.log(`demo.js：${rows.length} 行（${groups.map(g => g.title).join(' / ')}）\n`);

// ---- 1 & 2：正向核对 ----
let matched = 0, dash = 0;
const missing = [], mismatch = [];
for (const r of rows) {
  const j = String(r.java || '').trim();
  if (!j || j.startsWith('—')) { dash++; continue; }
  const m = j.match(/[a-z][A-Za-z0-9_.]*(?:\.[A-Z]\w+)+/);
  if (!m) { missing.push([r.name, j, '无法解析 FQCN']); continue; }
  const fqcn = m[0];
  if (!allClasses.has(fqcn)) { missing.push([r.name, fqcn, '报告里查无此类']); continue; }
  matched++;
  const linkSec = (JSON.stringify(r.javaLinks || {}).match(/#(t\d)/) || [])[1];
  if (linkSec && secOf[fqcn] && linkSec !== secOf[fqcn])
    mismatch.push([r.name, fqcn, `链接 → ${linkSec}，实际在 ${secOf[fqcn]}`]);
}
console.log('=== 正向核对 ===');
console.log(`  报告中找到 ${matched} · 标 —${dash} · 查无 ${missing.length} · 节位不符 ${mismatch.length}`);
for (const [n, f, w] of missing) console.log(`    [${w}] ${n} → ${f}`);
for (const [n, f, w] of mismatch) console.log(`    ${n} → ${w}`);

// ---- 3：反向核对（标 — 但其实有对应）----
console.log('\n=== 反向核对（标 — 但报告里已有同类名）===');
console.log('  提示：仅供参考，不一定是错。同名类可能已被本表另一行映射');
console.log('        （如 AgentCard 由「AgentCard（单智能体）」一行承担），');
console.log('        也可能是 Rust 侧的同名异构类型。需人工判断。');
let rev = 0;
for (const r of rows) {
  if (!String(r.java || '').startsWith('—')) continue;
  const nm = String(r.name).replace(/（[^）]*）/g, '').trim();
  if (shortNames.has(nm)) {
    rev++;
    console.log(`    ${r.name}  →  报告中已有 ${[...allClasses].find(c => c.endsWith('.' + nm))}`);
    console.log(`        当前 java 值：${String(r.java).slice(0, 80)}`);
  }
}
if (!rev) console.log('    无');

const bad = missing.length + mismatch.length;
console.log(bad ? `\n✗ ${bad} 处需修正` : '\n✓ 逐行映射与报告一致');
process.exit(bad ? 1 : 0);
