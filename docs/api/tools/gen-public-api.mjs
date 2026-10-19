#!/usr/bin/env node
// 从《jiuwen-core-对外全量API表.md》生成一份可折叠的对外接口类清单 HTML。
//
// 表里既有类型也有函数/常量，本生成器只取"类型类"（结构体 / trait / 枚举 /
// 类型别名 / 外部再导出 / 别名再导出）——即能被当作"类"来引用的名字。
// 函数与常量不入本页（计数在页头注明）。
//
// 用法：
//   node docs/api/tools/gen-public-api.mjs [表路径] [输出路径]
//
// 默认读 /home/caoxiya/code/Jiuwen-BBP/reports/jiuwen-core-对外全量API表.md，
// 写到 docs/api/public-api.html。
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';
const norm = s => String(s).toLowerCase().replace(/_/g, '');

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(HERE, '../../..');
const SRC = 'crates/openjiuwen-core/src/';
const SUBMODULE = 'jiuwen-a2x';   // 内含 a2a/mcp 的旧快照副本，索引时要跳过
const DEFAULT_TABLE = '/home/caoxiya/code/Jiuwen-BBP/reports/jiuwen-core-对外全量API表.md';
const TABLE = process.argv[2] || DEFAULT_TABLE;
const OUT = process.argv[3] || path.resolve(HERE, '../public-api.html');

// 表里 类型 列的取值 → 是否算"接口类"
const TYPE_KINDS = {
  '结构体':    { label: '结构体',   kind: 'type',  cls: 'k-struct' },
  'trait':     { label: 'trait',    kind: 'type',  cls: 'k-trait'  },
  '枚举':      { label: '枚举',     kind: 'type',  cls: 'k-enum'   },
  '类型别名':  { label: '类型别名', kind: 'type',  cls: 'k-alias'  },
  '外部再导出': { label: '外部再导出', kind: 'type', cls: 'k-ext'  },
  '别名再导出': { label: '别名再导出', kind: 'type', cls: 'k-ext'  },
  '函数':      { label: '函数',     kind: 'fn',    cls: 'k-fn'     },
  '常量':      { label: '常量',     kind: 'fn',    cls: 'k-const'  },
};

// 模块展示顺序（表的 §2 顺序 = 架构层次序）；未知模块排最后
const MODULE_ORDER = ['common', 'tools', 'models', 'store', 'sys_operation', 'plugin',
  'session', 'context', 'memory', 'controller', 'graph', 'agents', 'duplexagent',
  'multi_agent', 'workflow', 'remote_agent_access', 'a2a', 'runner'];
// 层号（表的 §1 结构规则），仅用于展示
const LAYER = { common: 0, tools: 1, models: 1, store: 1, sys_operation: 1, plugin: 1,
  session: 2, context: 2, memory: 2, controller: 3, graph: 3, agents: 4, duplexagent: 4,
  multi_agent: 4, workflow: 4, remote_agent_access: null, a2a: 5, runner: 5 };

// ---------- 解析 ----------
const md = fs.readFileSync(TABLE, 'utf8');
const rows = [];
for (const m of md.matchAll(/^\|\s*`([a-z_][A-Za-z0-9_:]*)`\s*\|\s*([^|]+?)\s*\|\s*`?([^`|]*?)`?\s*\|/gm)) {
  const [, p, rawType, file] = m;
  const meta = TYPE_KINDS[rawType.trim()];
  if (!meta) continue;                       // §2 摘要表等非条目行
  rows.push({ path: p, type: meta.label, kind: meta.kind, cls: meta.cls, file: file.trim() });
}

// 只留类型类；按 定义文件+名+类型 去重（同一项可能有多条路径）
const typeRows = rows.filter(r => r.kind === 'type');
const seen = new Set();
const uniq = [];
for (const r of typeRows) {
  const k = `${r.type}|${r.file}|${r.path.split('::').pop()}`;
  if (seen.has(k)) continue;
  seen.add(k);
  uniq.push(r);
}
const fnCount = rows.length - typeRows.length;

// 按顶层模块分组
const byMod = new Map();
for (const r of uniq) {
  const mod = r.path.split('::')[0];
  if (!byMod.has(mod)) byMod.set(mod, []);
  byMod.get(mod).push(r);
}
const mods = [...byMod.keys()].sort((a, b) => {
  const ia = MODULE_ORDER.indexOf(a), ib = MODULE_ORDER.indexOf(b);
  return (ia < 0 ? 99 : ia) - (ib < 0 ? 99 : ib);
});
for (const m of mods) byMod.get(m).sort((a, b) => a.path.localeCompare(b.path));

const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const total = uniq.length;

// ---------------------------------------------------------------------------
// Java 侧对应类（可选）：在表同级目录找 openjiuwen_src / openjiuwen_extension 的
// src/main/java，按"同名 + 包路径亲和度"配对，并用现成的三方对照表做权威锚点。
// ---------------------------------------------------------------------------
const BB = path.resolve(path.dirname(TABLE), '..');          // Jiuwen-BBP/
const JAVA_TREES = [
  { tag: 'src',       dir: path.join(BB, 'openjiuwen_src/src/main/java') },
  { tag: 'extension', dir: path.join(BB, 'openjiuwen_extension/src/main/java') },
];
const CSV_ANCHORS = path.join(path.dirname(TABLE), '41-data-types-java-jni-core-paths.csv');

let javaIndex = new Map();      // 简单名 → [{fqcn, tree}]
for (const { tag, dir } of JAVA_TREES) {
  if (!fs.existsSync(dir)) continue;
  const walk = d => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) { if (e.name !== 'target') walk(p); }
      else if (e.name.endsWith('.java')) {
        const m = /com\/openjiuwen\/(.*)\.java$/.exec(p);
        if (!m) continue;
        const simple = path.basename(p, '.java');
        if (!javaIndex.has(simple)) javaIndex.set(simple, []);
        javaIndex.get(simple).push({
          fqcn: 'com.openjiuwen.' + m[1].replace(/\//g, '.'), tree: tag,
          pkg: m[1].split('/').slice(0, -1).map(norm),        // 归一化后的包段，供亲和度比对
        });
      }
    }
  };
  walk(dir);
}

// 权威锚点：CSV 的类型名 → { fqcn, tree, rustSegs }
// 注意 CSV 的 RustCore 列是**重构前**的路径（如 single_agent/agent_card.rs），
// 而同一类名在 Rust 侧可能有好几个不同类型（AgentCard 就有三份），
// 所以锚点必须按路径亲和度落到**最匹配的那一条**上，不能见名就给全部同名行。
const anchors = new Map();
if (fs.existsSync(CSV_ANCHORS)) {
  for (const line of fs.readFileSync(CSV_ANCHORS, 'utf8').replace(/\r/g, '').trim().split('\n').slice(1)) {
    const c = line.split(',');
    const m = /com\/openjiuwen\/(.*)\.java$/.exec(c[1] || '');
    if (!c[0] || !m) continue;
    anchors.set(c[0], {
      fqcn: 'com.openjiuwen.' + m[1].replace(/\//g, '.'),
      tree: /^openjiuwen_extension/.test(c[1]) ? 'extension' : 'src',
      rustSegs: (c[3] || '').replace(/^openjiuwen-core\/src\//, '').replace(/\.rs$/, '').split('/').filter(Boolean),
    });
  }
}

// 人工确认表：同名启发式配不出来的，在 java-map-overrides.tsv 里显式钉死。
// 优先级最高——同名启发式再合理，也盖不过人工读代码后的判断。
const OVERRIDES = new Map();
const OV_FILE = path.resolve(HERE, 'java-map-overrides.tsv');
if (fs.existsSync(OV_FILE)) {
  for (const line of fs.readFileSync(OV_FILE, 'utf8').split('\n')) {
    if (!line.trim() || line.startsWith('#')) continue;
    const [rust, fqcn, why] = line.split('\t');
    if (rust && fqcn) OVERRIDES.set(rust.trim(), { fqcn: fqcn.trim(), why: (why || '').trim() });
  }
}

// 段的归一化与同义：下划线无关（single_agent ≡ singleagent），
// 并且承认 Rust 侧改过名的门面（agents 就是 single_agent 的对外名）
const SYNGRP = [['agents', 'singleagent']];
const segEq = (a, b) => norm(a) === norm(b) ||
  SYNGRP.some(g => g.includes(norm(a)) && g.includes(norm(b)));
const SYN = { agents: 'singleagent' };

function affinity(rustSegs, javaPkg) {
  let inter = 0;
  for (const s of new Set(rustSegs)) if (javaPkg.some(j => segEq(s, j))) inter++;
  let suf = 0;
  while (suf < rustSegs.length && suf < javaPkg.length &&
         segEq(rustSegs[rustSegs.length - 1 - suf], javaPkg[javaPkg.length - 1 - suf])) suf++;
  const legacy = javaPkg.some(j => norm(j) === 'legacy') ? 5 : 0;   // legacy 包是旧版本，降权
  return inter * 10 + suf - legacy;
}

// 匹配分四档：
//   A 权威锚点（CSV 三方对照表）——人工核过
//   B 唯一同名            ——Java 两棵树里该类名唯一，且没有别的 Rust 类型来争
//   C 有歧义但能定        ——多候选（按包路径亲和度选）或同名多 Rust 类型争用（标记）
//   D 有歧义定不了        ——给最佳猜测，明确标 ?
//   无 Java 同名类        —— 显示 —
// 同名多 Rust 类型争用是个真问题：Java 常只有一个 X，而 Rust 侧 X 可能是好几个
// 不同的类型（如 AgentCard 在 session/agents/a2a 各有一份）。这类必须标记。
const bySimple = new Map();
for (const r of uniq) {
  const s = r.path.split('::').pop();
  if (!bySimple.has(s)) bySimple.set(s, []);
  bySimple.get(s).push(r);
}

const rustSegsOf = r => {
  const seg = r.path.split('::');
  const fileSegs = r.file.replace(/\.rs$/, '').split('/').filter(s => s && s !== 'mod');
  return [...seg.slice(0, -1), ...fileSegs];
};

// 锚点归属：同一类名若有多条 Rust 路径争用，锚点只给亲和度最高、且不并列的那一条；
// 并列则放弃锚点，退回普通同名匹配（宁可标不确定，也不给错锚点）
const anchorOwner = new Map();
for (const [name, a] of anchors) {
  const rows = bySimple.get(name);
  if (!rows) continue;
  const scored = rows
    .map(r => ({ r, s: affinity([...rustSegsOf(r), ...a.rustSegs], a.rustSegs) }))
    .sort((p, q) => q.s - p.s);
  if (scored.length === 1 || scored[0].s > scored[1].s) anchorOwner.set(name, scored[0].r);
}

for (const r of uniq) {
  const seg = r.path.split('::');
  const simple = seg[seg.length - 1];
  const mods = seg.slice(0, -1);
  const fileSegs = r.file.replace(/\.rs$/, '').split('/').filter(s => s !== 'mod' && s !== r.file);
  const pkgOf = f => f.split('.').slice(0, -1);

  // M：人工确认表（最高优先级）
  const ov = OVERRIDES.get(r.path);
  if (ov) {
    r.java = { fqcn: ov.fqcn, tree: treeOf(ov.fqcn), conf: 'M', alt: [], rivals: [], why: ov.why };
    continue;
  }

  // A：CSV 权威锚点（只认锚点自己那条 Rust 路径）
  if (anchorOwner.get(simple) === r) {
    const a = anchors.get(simple);
    r.java = { fqcn: a.fqcn, tree: a.tree, conf: 'A', alt: [], rivals: [] };
    continue;
  }

  const cands = javaIndex.get(simple);
  if (!cands || !cands.length) { r.java = null; continue; }          // 无

  const rivals = bySimple.get(simple).filter(x => x !== r).map(x => x.path);
  const scored = cands
    .map(x => ({ x, s: affinity([...mods, ...fileSegs], pkgOf(x.fqcn)) }))
    .sort((p, q) => q.s - p.s);
  const best = scored[0], second = scored[1];
  const altFqcn = scored.slice(1, 4).map(z => z.x.fqcn);
  const ambJava = second && best.s === second.s;                     // Java 侧同分

  let conf;
  if (cands.length === 1 && !rivals.length) conf = 'B';
  else if (!ambJava) conf = 'C';
  else conf = 'D';

  r.java = { fqcn: best.x.fqcn, tree: best.x.tree, conf, alt: altFqcn, rivals };
}

// 「外部再导出」的定义在**外部 crate**（多数是 A2A SDK），与同名的 jiuwen 类
// 是两回事——如 a2a::server::Task 是 A2A 协议类型，不是 task_manager.Task。
// 这类只有在 Java 包路径也能印证时才保留配对，否则一律判为无对应。
for (const r of uniq) {
  if (r.type !== '外部再导出' || !r.java) continue;
  const mods = r.path.split('::').slice(0, -1);
  const dirs = r.file.replace(/\.rs$/, '').split('/').filter(s => s && s !== 'mod');
  const want = new Set([...mods, ...dirs].map(norm));
  const hit = r.java.fqcn.split('.').slice(0, -1).some(p => want.has(norm(p)));
  if (!hit) { r.java = null; r.externalOnly = true; }
}

// ---------------------------------------------------------------------------
// 模块级对应：Rust 常把 Java 某个类的静态方法拆成"模块自由函数 + 辅助类型"，
// 于是 Rust 的 **模块** 对应 Java 的 **类**（如 duplexagent::remote_a2a_stream_bridge
// ↔ RemoteA2aStreamBridge）。这与"类型级对应"是两回事，单独一列，不混进类型列。
// 判据：模块末段转 Pascal 后恰是某 Java 类名，且 Java 包的**其他**段还能与 Rust
// 模块路径相互印证（排除 memory::graph → core.graph.Graph 这种仅靠类名自证的）。
// ---------------------------------------------------------------------------
function computeModuleMap() {
  const out = new Map();
  const pascal = s => s.split('_').map(w => w ? w[0].toUpperCase() + w.slice(1) : '').join('');
  const byName = new Map();
  for (const { tag, dir } of JAVA_TREES) {
    if (!fs.existsSync(dir)) continue;
    const walk = d => {
      for (const e of fs.readdirSync(d, { withFileTypes: true })) {
        const p = path.join(d, e.name);
        if (e.isDirectory()) { if (e.name !== 'target') walk(p); }
        else if (e.name.endsWith('.java')) {
          const m = /com\/openjiuwen\/(.*)\.java$/.exec(p);
          if (!m) continue;
          const s = path.basename(p, '.java');
          if (!byName.has(s)) byName.set(s, []);
          byName.get(s).push({ fqcn: 'com.openjiuwen.' + m[1].replace(/\//g, '.'), tree: tag,
            pkg: m[1].split('/').slice(0, -1).map(norm) });
        }
      }
    };
    walk(dir);
  }
  for (const r of uniq) {
    const mods = r.path.split('::').slice(0, -1);
    if (mods.length < 2) continue;                      // 顶层模块对应的是包，不是类
    const key = mods.join('::');
    if (out.has(key)) continue;
    const leaf = mods[mods.length - 1];
    const c = byName.get(pascal(leaf));
    if (!c) { out.set(key, null); continue; }
    const want = new Set([...mods, ...r.file.replace(/\.rs$/, '').split('/').filter(s => s && s !== 'mod')].map(norm));
    want.delete(norm(leaf));                            // 印证必须来自类名之外的段
    const scored = c.map(x => ({ x, hit: x.pkg.filter(p => want.has(p)).length })).sort((a, b) => b.hit - a.hit);
    if (scored[0].hit === 0 || (c.length > 1 && scored[0].hit === scored[1].hit)) { out.set(key, null); continue; }
    out.set(key, { fqcn: scored[0].x.fqcn, tree: scored[0].x.tree });
  }
  return out;
}
const MODULE_MAP = computeModuleMap();
for (const r of uniq) r.javaMod = MODULE_MAP.get(r.path.split('::').slice(0, -1).join('::')) || null;

// ---------------------------------------------------------------------------
// 无 Java 对应时的原因说明（只给两列都空的那些）
// 全部由可观测信号推导，不做主观判断：
//   API 表的类型列（结构体/枚举/trait/类型别名）+ 结构体字段数 + 该模块在 Java 侧
//   是否**整体**无对应。字段数先在本文件找定义，找不到再全仓找（type 常在本文件
//   只是 re-export）。
// ---------------------------------------------------------------------------
const ALL_RS = [];
(function loadRs() {
  const walk2 = d => { for (const e of fs.readdirSync(d, { withFileTypes: true })) {
    const p = path.join(d, e.name);
    if (e.isDirectory()) { if (e.name !== SUBMODULE) walk2(p); }
    else if (e.name.endsWith('.rs')) ALL_RS.push(fs.readFileSync(p, 'utf8')); } };
  walk2(path.join(REPO_ROOT, SRC));
})();

function rustFieldCount(file, name) {
  const declRe = new RegExp(`(?:^|\\n)(?:pub\\s+)?struct\\s+${name}\\s*(?:<[^>]*>)?\\s*\\{`);
  const count = src => {
    const d = declRe.exec(src);
    if (!d) return null;
    const st = d.index + d[0].length;
    let dep = 1, i = st;
    for (; i < src.length && dep > 0; i++) { if (src[i] === '{') dep++; else if (src[i] === '}') dep--; }
    return [...src.slice(st, i - 1).matchAll(/^\s*(?:pub(?:\([^)]*\))?\s+)?([a-z]\w*)\s*:/gm)].length;
  };
  const p = path.join(REPO_ROOT, file);
  let n = fs.existsSync(p) ? count(fs.readFileSync(p, 'utf8')) : null;
  if (n !== null) return n;
  for (const src of ALL_RS) { if (declRe.test(src)) { const m = count(src); if (m !== null) return m; } }
  return null;
}

// 该 Rust 模块路径在 Java 侧有没有**任何**包与之对应
const javaPkgKeys = [...new Set([...javaIndex.values()].flat().map(j =>
  (j.pkg || []).join('.')))];
function moduleHasNoJava(r) {
  const dirs = r.file.replace(/\.rs$/, '').split('/').filter(s => s && s !== 'mod').map(norm);
  if (dirs.length < 2) return false;
  for (const key of javaPkgKeys) {
    if (!key) continue;
    const segs = key.split('.');
    let k = 0;
    while (k < dirs.length && k < segs.length && segs[segs.length - 1 - k] === dirs[dirs.length - 1 - k]) k++;
    if (k >= 2) return false;
  }
  return true;
}

for (const r of uniq) {
  // 外部再导出：定义在外部 crate，与有没有配到juwen 类无关，一律标「外部」
  if (r.type === '外部再导出' && !r.java) { r.externalOnly = true; continue; }
  if (r.java || r.javaMod || r.externalOnly) continue;      // 只给两列都空的写原因
  const name = r.path.split('::').pop();
  const noPkg = moduleHasNoJava(r);
  let label, detail;
  if (r.type === '枚举') { label = '枚举'; detail = 'Rust 侧分类枚举，Java 侧无同名枚举'; }
  else if (r.type === 'trait') { label = 'trait'; detail = 'Rust trait，Java 侧无同名接口'; }
  else if (r.type === '类型别名') { label = '别名'; detail = '类型别名 / 函数指针——Java 无此构造'; }
  else if (r.type === '别名再导出') { label = '别名导出'; detail = '别名再导出'; }
  else if (r.type === '结构体') {
    const n = rustFieldCount(r.file, name);
    if (n === null) { label = '结构体'; detail = '无字段结构体或元组结构体，无数据可比'; }
    else if (n <= 2) { label = `薄包装·${n}字段`; detail = `仅 ${n} 个字段的薄包装/适配器（持句柄），Java 侧另行组织`; }
    else { label = `数据类·${n}字段`; detail = `${n} 个字段的数据类，Java 侧无同名者`; }
  } else { label = r.type; detail = r.type; }
  if (noPkg) detail += '；且该模块在 Java 侧整体无对应';
  r.why = { label, detail };
}

// 原因分布（页面说明里用），字段数变体合并成"数据类/薄包装"两类
const jWhy = {};
for (const r of uniq) {
  if (!r.why) continue;
  const k = r.why.label.startsWith('数据类') ? '数据类'
          : r.why.label.startsWith('薄包装') ? '薄包装' : r.why.label;
  jWhy[k] = (jWhy[k] || 0) + 1;
}

// 从 FQCN 反查落在哪棵 Java 树（嵌套类取外层类所在文件）
function treeOf(fqcn) {
  // 嵌套类用 Outer.Inner 表示，文件只在 Outer 那层，故从长到短逐级回退
  const parts = fqcn.split('.');           // com.openjiuwen.core.…（保留全前缀）
  for (let n = parts.length; n > 1; n--) {
    const rel = parts.slice(0, n).join('/') + '.java';
    for (const t of JAVA_TREES) if (fs.existsSync(path.join(t.dir, rel))) return t.tag;
  }
  return '?';
}

const jStats = { A: 0, B: 0, C: 0, D: 0, M: 0, none: 0 };
for (const r of uniq) r.java ? jStats[r.java.conf]++ : jStats.none++;

// ---------- 渲染 ----------
const sections = mods.map((mod, idx) => {
  const list = byMod.get(mod);
  const counts = {};
  for (const r of list) counts[r.type] = (counts[r.type] || 0) + 1;
  const legend = Object.entries(counts).sort((a, b) => b[1] - a[1])
    .map(([t, n]) => `<span class="tally"><span class="badge ${TYPE_KINDS[t].cls}">${esc(t)}</span>${n}</span>`).join('');
  const layer = LAYER[mod] === null ? '旁路' : (LAYER[mod] !== undefined ? `L${LAYER[mod]}` : '—');
  const javaCell = r => {
    if (!r.java) {
      if (r.externalOnly)
        return '<span class="none ext" title="外部再导出：类型定义在外部 crate（多为 A2A SDK），不在 jiuwen 的 Java 树里">外部</span>';
      if (r.why)
        return `<span class="none why" title="${esc(r.why.detail)}">${esc(r.why.label)}</span>`;
      return '<span class="none" title="两棵 Java 树里没有同名类">—</span>';
    }
    const { fqcn, tree, conf, alt, rivals, why } = r.java;
    const tips = [];
    if (why) tips.push(`人工确认依据：${why}`);
    if (rivals && rivals.length) tips.push(`同名但本表另有 Rust 类型：${rivals.join('  /  ')}`);
    if (alt && alt.length) tips.push(`Java 侧其他候选：${alt.join('  /  ')}`);
    const title = tips.length ? ` title="${esc(tips.join('   ｜   '))}"` : '';
    const mark = conf === 'M' ? `<span class="conf m"${title || ' title="人工读代码确认"'}>✓</span>`
               : conf === 'C' ? `<span class="conf c"${title || ' title="多候选或同名争用，已按包路径亲和度选定"'}>≈</span>`
               : conf === 'D' ? `<span class="conf d"${title || ' title="多候选且无法确定"'}>?</span>` : '';
    return `<code${title}>${esc(fqcn)}</code><span class="tree">${tree}</span>${mark}`;
  };
  // 与类型列指向同一个类时不重复显示
  const modCell = r => (r.javaMod && r.javaMod.fqcn !== (r.java && r.java.fqcn))
    ? `<code>${esc(r.javaMod.fqcn)}</code><span class="tree">${r.javaMod.tree}</span>`
    : '';
  const body = list.map(r => `
        <tr data-p="${esc(r.path.toLowerCase())}" data-j="${esc(r.java ? r.java.fqcn.toLowerCase() : '')}${esc(r.javaMod ? ' ' + r.javaMod.fqcn.toLowerCase() : '')}">
          <td class="path">openjiuwen_core::<b>${esc(r.path)}</b></td>
          <td><span class="badge ${r.cls}">${esc(r.type)}</span></td>
          <td class="java">${javaCell(r)}</td>
          <td class="java mod">${modCell(r)}</td>
          <td class="file">${esc(r.file || '—')}</td>
        </tr>`).join('');
  return `
      <details class="mod" data-mod="${esc(mod)}">
        <summary>
          <span class="chev" aria-hidden="true"></span>
          <span class="mod-name">${esc(mod)}</span>
          <span class="layer">${layer}</span>
          <span class="mod-count">${list.length}</span>
          <span class="tallies">${legend}</span>
        </summary>
        <div class="table-wrap">
          <table>
            <thead><tr><th>路径</th><th>类型</th><th>Java 对应类</th><th>所属模块的 Java 类</th><th>Rust 定义文件</th></tr></thead>
            <tbody>${body}
            </tbody>
          </table>
        </div>
      </details>`;
}).join('\n');

const html = `<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>openjiuwen-core 对外接口类</title>
<style>
  :root {
    color-scheme: light;
    --bg: #f6f7f9; --card: #fff; --border: #e4e7ec; --text: #1d2939; --text-2: #667085;
    --accent: #2563eb; --accent-soft: #eff4ff; --code-bg: #f8fafc;
  }
  @media (prefers-color-scheme: dark) {
    :root:not([data-theme="light"]) {
      color-scheme: dark;
      --bg: #101828; --card: #1a2233; --border: #2d3a4f; --text: #e4e7ec; --text-2: #98a2b3;
      --accent: #7aa7ff; --accent-soft: #1e2b45; --code-bg: #131b2b;
    }
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body {
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
    background: var(--bg); color: var(--text); line-height: 1.6;
    padding: 0 16px 48px;
  }
  header {
    position: sticky; top: env(safe-area-inset-top, 0px); z-index: 10;
    background: var(--card); border-bottom: 1px solid var(--border);
    margin: 0 -16px 20px; padding: 14px 24px;
  }
  .hdr-row { display: flex; align-items: baseline; gap: 14px; flex-wrap: wrap; max-width: 1180px; margin: 0 auto; }
  h1 { font-size: 19px; font-weight: 650; }
  .sub { color: var(--text-2); font-size: 13px; }
  .tools { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; max-width: 1180px; margin: 10px auto 0; }
  #q { flex: 1 1 260px; max-width: 420px; padding: 7px 12px; font-size: 13px;
       border: 1px solid var(--border); border-radius: 8px; background: var(--bg); color: var(--text); }
  #q:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  button { font: inherit; font-size: 12.5px; padding: 6px 12px; cursor: pointer;
           border: 1px solid var(--border); border-radius: 8px; background: var(--card); color: var(--text-2); }
  button:hover { color: var(--accent); border-color: var(--accent); }
  main { max-width: 1180px; margin: 0 auto; }
  .note { background: var(--card); border: 1px solid var(--border); border-radius: 10px;
          padding: 12px 16px; font-size: 13px; color: var(--text-2); margin-bottom: 18px; }
  .note b { color: var(--text); font-weight: 600; }
  .note code { background: var(--code-bg); padding: 1px 5px; border-radius: 4px;
               font-family: "SFMono-Regular", Consolas, monospace; font-size: 12px; }

  details.mod { background: var(--card); border: 1px solid var(--border); border-radius: 10px;
                margin-bottom: 10px; overflow: hidden; }
  details.mod > summary { display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
                padding: 11px 16px; cursor: pointer; user-select: none; list-style: none; }
  details.mod > summary::-webkit-details-marker { display: none; }
  details.mod > summary:hover { background: var(--accent-soft); }
  .chev { width: 0; height: 0; border-left: 5px solid var(--text-2);
          border-top: 4px solid transparent; border-bottom: 4px solid transparent;
          transition: transform .15s; flex: none; }
  details[open] .chev { transform: rotate(90deg); }
  .mod-name { font-family: "SFMono-Regular", Consolas, monospace; font-size: 14px; font-weight: 650; }
  .layer { font-size: 11px; color: var(--text-2); border: 1px solid var(--border);
           border-radius: 999px; padding: 0 7px; }
  .mod-count { font-size: 12px; font-weight: 650; color: var(--accent);
               background: var(--accent-soft); border-radius: 999px; padding: 1px 9px; }
  .tallies { margin-left: auto; display: flex; gap: 8px; flex-wrap: wrap; }
  .tally { display: inline-flex; align-items: center; gap: 3px; font-size: 11px; color: var(--text-2); }

  .badge { font-size: 11px; padding: 1px 7px; border-radius: 5px; white-space: nowrap; }
  .k-struct { background: #eff4ff; color: #2459bd; }
  .k-trait  { background: #f5f0fa; color: #7040a0; }
  .k-enum   { background: #fffaeb; color: #985b00; }
  .k-alias  { background: #ecfdf3; color: #067647; }
  .k-ext    { background: #f2f4f7; color: #475467; }

  td.java code { font-family: "SFMono-Regular", Consolas, monospace; font-size: 11.5px;
                 word-break: break-all; color: var(--text); }
  td.java.mod code { color: var(--text-2); font-size: 11px; }
  td.java.mod .tree { opacity: .75; }
  td.java .none { color: var(--text-2); }
  td.java .none.why { color: #7040a0; border-bottom: 1px dotted #7040a0; cursor: help; font-size: 11px; }
  td.java .none.ext { color: #985b00; border-bottom: 1px dotted #985b00; cursor: help; }
  .tree { font-size: 10px; margin-left: 5px; padding: 0 5px; border-radius: 4px;
          background: var(--code-bg); color: var(--text-2); border: 1px solid var(--border); }
  .conf { font-size: 11px; margin-left: 5px; font-weight: 700; cursor: help; }
  .conf.c { color: #985b00; }
  .conf.d { color: #d92d20; }
  .conf.m { color: #067647; }

  .table-wrap { overflow-x: auto; border-top: 1px solid var(--border); }
  table { width: 100%; border-collapse: collapse; font-size: 12.5px; }
  th { text-align: left; font-weight: 600; color: var(--text-2); font-size: 11.5px;
       padding: 7px 16px; background: var(--code-bg); position: sticky; top: 0; }
  td { padding: 6px 16px; border-top: 1px solid var(--border); vertical-align: top; }
  td.path { font-family: "SFMono-Regular", Consolas, monospace; word-break: break-all; }
  td.path b { font-weight: 600; }
  td.file { font-family: "SFMono-Regular", Consolas, monospace; font-size: 11.5px; color: var(--text-2); }
  tr.hide { display: none; }
  details.mod.hide { display: none; }
  .empty { text-align: center; color: var(--text-2); padding: 32px; font-size: 13px; }
</style>
</head>
<body>
<header>
  <div class="hdr-row">
    <h1>openjiuwen-core 对外接口类</h1>
    <span class="sub" id="stat">${total} 个类型 · ${mods.length} 个顶层模块 · ${total - jStats.none} 个有 Java 同名对应</span>
  </div>
  <div class="tools">
    <input id="q" type="search" placeholder="过滤路径…（如 a2a::server、AgentCard）" autocomplete="off">
    <button id="expand">全部展开</button>
    <button id="collapse">全部折叠</button>
  </div>
</header>
<main>
  <div class="note">
    <b>口径</b>：<code>openjiuwen-core</code> 在当前代码状态下对<b>下游 crate 可达</b>的类型类——
    任意外部 crate 写 <code>use openjiuwen_core::&lt;路径&gt;;</code> 能编译通过的名字。
    仅取类型（结构体 / trait / 枚举 / 类型别名 / 再导出）；<b>${fnCount} 个函数与常量不在本页</b>，方法（<code>impl</code> 内的
    <code>pub fn</code>）因不可独立 <code>use</code> 也不计。<br>
    <b>外部再导出</b> 与 <b>别名再导出</b> 的名字可达，但类型定义不在本 crate（来自 A2A SDK）。
    同一项可能有多条路径，本页已按 定义文件+名+类型 去重。
  </div>
  <div class="note">
    <b>Java 对应类</b>：在 <code>openjiuwen_src</code> 与 <code>openjiuwen_extension</code> 两棵
    Java 树的 <code>src/main/java</code> 下按<b>同名</b>配对，后缀标出所在树
    （<span class="tree">src</span> / <span class="tree">extension</span>）。
    配对可信度分四档：<span class="conf m">✓</span>＝人工读代码确认（悬停看依据）；
    <b>无标记</b>＝唯一同名<sup>*</sup>；
    <span class="conf c">≈</span>＝同名多候选或同名争用，按包路径亲和度选定（悬停看候选）；
    <span class="conf d">?</span>＝多候选且无法确定（悬停看候选）。
    <b>—</b> 表示两棵 Java 树里没有同名类——可能是 Rust 独有类型（FFI/绑定层产物），
    也可能 Java 侧命名不同，需人工判断。
    <br>
    <b>配对不上时给原因</b>（紫色虚下划线，悬停看完整说明）。原因全部由可观测信号推导，
    不做主观判断——取自 API 表的类型列 + 结构体的字段数 + 该模块在 Java 侧是否整体无对应：
    <br>
    <span class="sub">
    · <b>数据类·N字段</b>（${jWhy['数据类'] || 0}）——有数据字段但 Java 侧无同名者，多因 Rust 侧改过名或拆分过；
    · <b>薄包装·N字段</b>（${jWhy['薄包装'] || 0}）——只持句柄的适配器，Java 侧另行组织；
    · <b>枚举</b>（${jWhy['枚举'] || 0} / <b>trait</b> ${jWhy['trait'] || 0}）——Rust 侧的分类/抽象，Java 侧无同名者；
    · <b>结构体</b>（${jWhy['结构体'] || 0}）——无字段或元组结构体，无数据可比；
    · <b>别名</b>（${(jWhy['别名'] || 0) + (jWhy['别名导出'] || 0)}）——类型别名/函数指针，Java 无此构造。
    </span>
    <br>
    <b>所属模块的 Java 类</b>：Rust 常把 Java 某个类的静态方法拆成"模块自由函数 + 辅助类型"，
    于是 Rust 的<b>模块</b>对应 Java 的<b>类</b>（如 <code>duplexagent::remote_a2a_stream_bridge</code>
    ↔ <code>RemoteA2aStreamBridge</code>）。这是<b>模块级</b>对应，与左侧的类型级对应是两回事，
    故单列一列；两列指向同一个类时不重复显示。
    <br>
    <span class="sub">* ${jStats.A} 条另有权威锚点：《41-data-types-java-jni-core-paths.csv》的
    三方对照（Java 内核 / RustJNI / RustCore），配对结果以其为准。</span><br>
    <span class="sub">本页共 ${total} 个类型：人工确认 ${jStats.M} · 唯一同名 ${jStats.B} ·
    锚点 ${jStats.A} · 歧义已消解 ${jStats.C} · 仍歧义 ${jStats.D} · 无同名 ${jStats.none}。</span>
  </div>
  ${sections}
  <div class="empty" id="empty" hidden>没有匹配的路径</div>
</main>
<script>
const q = document.getElementById('q');
const stat = document.getElementById('stat');
const empty = document.getElementById('empty');
const mods = [...document.querySelectorAll('details.mod')];
const TOTAL = ${total}, MODS = ${mods.length};

q.addEventListener('input', () => {
  const kw = q.value.trim().toLowerCase();
  let shown = 0;
  for (const d of mods) {
    let hit = 0;
    for (const tr of d.querySelectorAll('tbody tr')) {
      const ok = !kw || tr.dataset.p.includes(kw) || (tr.dataset.j || '').includes(kw);
      tr.classList.toggle('hide', !ok);
      if (ok) hit++;
    }
    d.classList.toggle('hide', hit === 0);
    if (hit) d.open = true;              // 过滤时自动展开命中的模块
    shown += hit;
  }
  stat.textContent = kw ? \`匹配 \${shown} / \${TOTAL} 个类型\` : \`\${TOTAL} 个类型 · \${MODS} 个顶层模块\`;
  empty.hidden = shown !== 0;
});
document.getElementById('expand').onclick = () => mods.forEach(d => d.open = true);
document.getElementById('collapse').onclick = () => mods.forEach(d => d.open = false);
</script>
</body>
</html>
`;

fs.writeFileSync(OUT, html);
console.log(`已生成 ${OUT}`);
console.log(`  类型类 ${total} 个 · 顶层模块 ${mods.length} 个（函数/常量 ${fnCount} 个未收录）`);
console.log(`  来源：${TABLE}`);
