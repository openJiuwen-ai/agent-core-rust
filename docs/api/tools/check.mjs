#!/usr/bin/env node
// docs/api 数据文件自查：结构不变量 + 源码坐标有效性。
//
// 用法：
//   node docs/api/tools/check.mjs                       # 完整自查
//   node docs/api/tools/check.mjs --snapshot=/tmp/a.json  # 存基线快照
//   node docs/api/tools/check.mjs --against=/tmp/a.json   # 与基线比对
//
// --against 会校验"除 path 外内容逐字节未变"，这是 relocate 的核心不变量：
// 一次重定位只应改动 path 值，不该碰 summary/detail/methods 等任何字段。
import fs from 'fs';
import path from 'path';
import crypto from 'crypto';
import {
  REPO_ROOT, DATA_DIR, WHITELIST, STALE_PREFIXES, dataFiles,
  loadEntries, collectPaths, stripPaths, parseCoord,
} from './lib.mjs';

const argv = process.argv.slice(2);
const snapshotTo = (argv.find(a => a.startsWith('--snapshot=')) || '').split('=')[1];
const against = (argv.find(a => a.startsWith('--against=')) || '').split('=')[1];
const tablePath = (argv.find(a => a.startsWith('--table=')) || '').split('=')[1];

const entries = loadEntries();
const paths = entries.flatMap(collectPaths);

const fail = [];
const ok = (cond, msg, extra = '') => {
  console.log(`  ${cond ? '✓' : '✗'} ${msg}${extra ? '  ' + extra : ''}`);
  if (!cond) fail.push(msg);
};

// ---------------------------------------------------------------------------
console.log('=== 结构不变量 ===');
ok(entries.length > 0, `条目数 ${entries.length}`);
const ids = entries.map(e => e.id);
ok(new Set(ids).size === ids.length, `id 唯一（${ids.length} 条）`);
ok(paths.length > 0, `path 总数 ${paths.length}`);

// ---------------------------------------------------------------------------
// path 字段有三类取值，校验口径不同：
//   ① 真坐标      —— 指向 core 源码，必须以 crates/openjiuwen-core/src/ 开头，且文件/行号有效
//   ② 白名单      —— 三方 crate / Java 侧 / jiuwen-va，本就不该指向 core
//   ③ 描述性文本  —— 如「AsyncMcpTool → … → DuplexController」这类说明，不是坐标
console.log('\n=== 源码坐标 ===');
let resolved = 0, missing = 0, outOfRange = 0, external = 0, descriptive = 0;
const problems = [], coreCoords = [];
for (const raw of paths) {
  const c = parseCoord(raw);
  if (!c) { descriptive++; continue; }                      // ③ 描述性文本

  if (!c.file.startsWith('crates/openjiuwen-core/src/')) {  // ② 三方 / Java / jiuwen-va
    if (WHITELIST.some(re => re.test(c.file))) external++;
    else descriptive++;
    continue;
  }
  coreCoords.push(String(raw));
  const abs = path.join(REPO_ROOT, c.file);
  if (!fs.existsSync(abs)) { missing++; problems.push(['文件不存在', raw]); continue; }
  if (c.lines.length) {
    const total = fs.readFileSync(abs, 'utf8').split('\n').length;
    const bad = c.lines.filter(n => n < 1 || n > total);
    if (bad.length) {
      outOfRange++;
      problems.push(['行号越界', `${raw}（${bad.join('/')} 超出文件 ${total} 行）`]);
      continue;
    }
  }
  resolved++;
}
console.log(`  core 坐标 ${resolved}/${coreCoords.length} 有效`
  + ` · 白名单 ${external} · 描述性文本 ${descriptive}`);
ok(missing === 0 && outOfRange === 0, 'core 坐标全部有效');
for (const [w, p] of problems) console.log(`      [${w}] ${p}`);

// ---------------------------------------------------------------------------
console.log('\n=== 旧前缀残留 ===');
// 只看真坐标：Java 侧路径里的 foundation/ 是 Java 的包布局，不随 Rust 重构改变
const residuals = coreCoords.filter(p => STALE_PREFIXES.some(o => p.includes(o)));
ok(residuals.length === 0, '无旧路径前缀残留', residuals.length ? `（${residuals.length} 处）` : '');
for (const r of residuals) console.log(`      ${r}`);

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------
// 可选：用《对外全量 API 表》校验 code 示例里的 use 路径是否真的可达。
// 文件存在 ≠ 对外可达——门面收窄会把子模块降成 pub(crate)，目录还在但外部
// 已经 use 不到了。只有这张表能判。
console.log('\n=== use 路径可达性 ===');
if (!tablePath) {
  console.log('  跳过（加 --table=<对外全量API表.md> 启用）');
} else if (!fs.existsSync(tablePath)) {
  console.log(`  ⚠ 表不存在：${tablePath}`);
} else {
  const tbl = fs.readFileSync(tablePath, 'utf8');
  const known = new Set();
  for (const m of tbl.matchAll(/^\|\s*`([a-z_][A-Za-z0-9_:]*)`\s*\|/gm)) known.add(m[1]);
  // "是表内某条目的前缀" = 它是个包含公开条目的模块，也可达
  const isModuleOf = p => [...known].some(k => k.startsWith(p + '::'));

  const refs = new Map();
  for (const f of dataFiles()) {
    const t = fs.readFileSync(path.join(DATA_DIR, f), 'utf8');
    for (const m of t.matchAll(/openjiuwen_core::([A-Za-z0-9_:]+)/g)) {
      const p = m[1].replace(/:+$/, '');
      if (p) refs.set(p, (refs.get(p) || 0) + 1);
    }
  }
  const unreachable = [...refs.keys()].filter(p => !known.has(p) && !isModuleOf(p));
  console.log(`  表内 ${known.size} 条 · 文档引用 ${refs.size} 条 · 不可达 ${unreachable.length}`);
  ok(unreachable.length === 0, 'use 路径全部可达');
  for (const p of unreachable.sort()) console.log(`      ✗ openjiuwen_core::${p}  (${refs.get(p)} 处)`);
}

// ---------------------------------------------------------------------------
console.log('\n=== 语法 ===');
let syntaxOk = true;
for (const f of dataFiles()) {
  try { new (await import('vm')).Script(fs.readFileSync(path.join(DATA_DIR, f), 'utf8')); }
  catch (e) { syntaxOk = false; console.log(`      ✗ ${f}: ${e.message}`); }
}
ok(syntaxOk, `${dataFiles().length} 个数据文件语法通过`);

// ---------------------------------------------------------------------------
// 快照 / 基线比对
const snap = {
  entries: entries.length,
  ids: ids.slice().sort(),
  paths,
  nopathHash: crypto.createHash('sha256')
    .update(JSON.stringify(entries.map(stripPaths))).digest('hex'),
};

if (snapshotTo) {
  fs.writeFileSync(snapshotTo, JSON.stringify(snap));
  console.log(`\n快照已写入 ${snapshotTo}`);
}

if (against) {
  console.log(`\n=== 与基线比对（${against}）===`);
  const base = JSON.parse(fs.readFileSync(against, 'utf8'));
  ok(base.entries === snap.entries, `条目数不变`, `${base.entries} → ${snap.entries}`);
  ok(JSON.stringify(base.ids) === JSON.stringify(snap.ids), 'id 集合完全一致');
  ok(base.paths.length === snap.paths.length, `path 总数不变`, `${base.paths.length} → ${snap.paths.length}`);
  const changed = base.paths.filter((p, i) => p !== snap.paths[i]);
  let lineMoved = 0;
  for (const p of changed) {
    const i = base.paths.indexOf(p);
    const a = /^(.*?):(\d+)/.exec(p), b = /^(.*?):(\d+)/.exec(snap.paths[i]);
    if (a && b && a[2] !== b[2]) lineMoved++;
  }
  console.log(`  · path 值改动 ${changed.length} / ${base.paths.length}，其中行号重锚 ${lineMoved}`);
  const same = base.nopathHash === snap.nopathHash;
  console.log(`  ${same ? '✓' : 'ℹ'} 非 path 内容 sha256 ${same ? '逐字节相同' : '有变化（若本轮只做重定位，这里应相同）'}`);
  if (!same) console.log(`      基线 ${base.nopathHash.slice(0, 16)}…  当前 ${snap.nopathHash.slice(0, 16)}…`);
}

console.log(fail.length ? `\n✗ ${fail.length} 项未通过：${fail.join('；')}` : '\n全部通过。');
process.exit(fail.length ? 1 : 0);
