// docs/api 数据文件的共享工具：条目加载、旧→新路径映射、符号定位。
//
// 这里集中了"源码坐标维护"所需的全部知识：核心 crate 历次重构留下的
// 旧路径前缀、如何把一个条目定位到它讲的那个符号、以及哪些引用属于
// 本仓之外的（三方 crate / Java 侧 / 子模块副本）而应当原样保留。
import fs from 'fs';
import path from 'path';
import vm from 'vm';
import { fileURLToPath } from 'url';

const HERE = path.dirname(fileURLToPath(import.meta.url));   // docs/api/tools
export const REPO_ROOT = path.resolve(HERE, '../../..');
export const DATA_DIR = path.resolve(HERE, '../data');
export const SRC = 'crates/core/src/';
export const SUBMODULE = 'jiuwen-a2x';   // 内含一份 a2a/mcp 的旧快照副本，不是权威实现

// ---------------------------------------------------------------------------
// 旧 → 新路径映射
// 顺序敏感：文件级例外必须排在目录级规则之前，否则会被前缀规则吃掉。
// 每条规则都对应一次真实重构提交，改动前请先确认代码确实又搬家了。
// ---------------------------------------------------------------------------
export const RULES = [
  // 文件级例外优先于目录级规则。
  [SRC + 'single_agent/base.rs', SRC + 'agent_base/base_agent.rs'],
  [SRC + 'single_agent/react_agent_config.rs', SRC + 'agent_base/react_config.rs'],
  [SRC + 'single_agent/react_agent.rs', SRC + 'react_agent/react_agent.rs'],
  [SRC + 'single_agent/controller_agent.rs', SRC + 'controller_agent/controller_agent.rs'],
  [SRC + 'single_agent/skills.rs', SRC + 'skills/mod.rs'],
  [SRC + 'single_agent/rail/memory_rail.rs', SRC + 'agent_base/rail/builtin/memory_rail.rs'],
  [SRC + 'single_agent/rail/react_agent_memory_rail.rs', SRC + 'agent_base/rail/builtin/react_agent_memory_rail.rs'],
  [SRC + 'extension/a2a/client/jiuwen_a2a_remote_client_provider.rs', SRC + 'remote_agent_access/remoteclient/jiuwen_a2a_remote_client_provider.rs'],
  [SRC + 'extension/a2a/server/registry/agent_registry.rs', SRC + 'duplexagent/agent_registry.rs'],
  [SRC + 'context_engine/engine.rs', SRC + 'context/context_engine.rs'],
  [SRC + 'context_engine/context.rs', SRC + 'context/model_context.rs'],
  [SRC + 'foundation/prompt/template.rs', SRC + 'models/prompt_template.rs'],
  // 目录级平移
  [SRC + 'single_agent/runtime/', SRC + 'react_agent/runtime/'],
  [SRC + 'single_agent/rail/', SRC + 'agent_base/rail/'],
  [SRC + 'single_agent/', SRC + 'agent_base/'],
  [SRC + 'extension/a2a/', SRC + 'a2a/'],
  [SRC + 'runner/drunner/remoteclient/', SRC + 'remote_agent_access/remoteclient/'],
  [SRC + 'runner/drunner/dmessage_queue/', SRC + 'remote_agent_access/dmq/'],
  [SRC + 'runner/drunner/server_adapter/', SRC + 'runner/server_adapter/'],
  [SRC + 'runner/mq/', SRC + 'common/message_queue/'],
  [SRC + 'foundation/llm/', SRC + 'models/'],
  [SRC + 'foundation/tool/', SRC + 'tools/'],
  [SRC + 'context_engine/', SRC + 'context/'],
  [SRC + 'session/checkpointer/', SRC + 'store/checkpoint/'],
  [SRC + 'extension/store/kv/', SRC + 'store/kv/'],
  [SRC + 'runner/base/result.rs', SRC + 'common/result.rs'],
  [SRC + 'runner/base/tag_match_strategy.rs', SRC + 'common/tag_match_strategy.rs'],
  [SRC + 'runner/runner_config.rs', SRC + 'common/runner_config.rs'],
  ['plugins/context_engine/', 'plugins/context/'],
];

// 非本仓引用：保持原样，不算"没修好"。
// 注意 foundation/llm、foundation/tool 这些前缀在 Java 侧依然成立
// （Java 内核的包布局没有随 Rust 重构改变）。
export const WHITELIST = [
  /^a2a-(client|server)?-?lf-[\d.]+\//,
  /^rmcp-[\d.]+\//,
  /^tokio::/, /^tokio_stream::/, /^futures::/, /^std::/, /^reqwest/,
  /^jiuwen-va\//,
  /^openjiuwen_(src|extension)\//,   // Java 内核源码树
  /^jni\/java\//,                    // JNI 桥的 Java 侧
];

// 旧前缀残留检查用的模式（check.mjs）
export const STALE_PREFIXES = [
  'crates/openjiuwen-core/', 'crates/openjiuwen-jni/', 'crates/openjiuwen-napi/',
  'crates/openjiuwen-capi/', 'crates/openjiuwen-py/', 'crates/openjiuwen-harness/',
  'foundation/', 'extension/a2a/', 'extension/store/', 'session/checkpointer/',
  'runner/drunner/', 'runner/base/', 'runner/mq/', 'context_engine/',
  'single_agent/',
];

// ---------------------------------------------------------------------------
// 索引
// ---------------------------------------------------------------------------
const walkRs = (dir, onFile) => {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) { if (e.name !== SUBMODULE) walkRs(p, onFile); }
    else if (e.name.endsWith('.rs')) onFile(p);
  }
};

// basename → 全仓唯一路径（用于兜底匹配只写了文件名的引用）
const baseIndex = new Map();
walkRs(path.join(REPO_ROOT, SRC), p => {
  const rel = path.relative(REPO_ROOT, p);
  const b = path.basename(p);
  if (!baseIndex.has(b)) baseIndex.set(b, []);
  baseIndex.get(b).push(rel);
});

// 符号 → [{file, line}]，只收 pub 声明。
// 用于跨文件兜底：① 目标文件里只是 `pub use` 再导出、真定义在别处；
// ② 代码整体搬到另一个文件（如 WorkflowChunk 从 workflow/base.rs 挪到 session/stream.rs）。
const symIndex = new Map();
const DECL = /^\s*pub(?:\([^)]*\))?\s+(?:unsafe\s+)?(?:async\s+)?(struct|enum|trait|type|fn|const|static|union)\s+([A-Za-z_]\w*)/;
walkRs(path.join(REPO_ROOT, SRC), p => {
  const rel = path.relative(REPO_ROOT, p);
  fs.readFileSync(p, 'utf8').split('\n').forEach((l, i) => {
    const m = DECL.exec(l);
    if (m) {
      if (!symIndex.has(m[2])) symIndex.set(m[2], []);
      symIndex.get(m[2]).push({ file: rel, line: i + 1 });
    }
  });
});

// ---------------------------------------------------------------------------
// 路径映射
// ---------------------------------------------------------------------------
export function mapFile(fp) {
  // 2026-10-19 crates 目录按职责重排：先把旧 crate 前缀归一到新路径，
  // 再走下面的 src 内部规则。
  const normalizeCrate = s => s
    .replace(/^crates\/openjiuwen-core\//, 'crates/core/')
    .replace(/^crates\/openjiuwen-jni\//, 'crates/ffi/jni/')
    .replace(/^crates\/openjiuwen-napi\//, 'crates/ffi/napi/')
    .replace(/^crates\/openjiuwen-capi\//, 'crates/ffi/capi/')
    .replace(/^crates\/openjiuwen-py\//, 'crates/ffi/py/')
    .replace(/^crates\/openjiuwen-harness\//, 'crates/harness/');
  const cands = [normalizeCrate(fp)];
  // 文档里存在省略 crates/core/src/ 前缀的简写
  if (!fp.startsWith('crates/') && !fp.startsWith('/') && /\.rs$/.test(fp)) cands.push(SRC + fp);

  // 1) 规则映射（补前缀前后都试），要求结果真实存在
  for (const cand of cands)
    for (const [from, to] of RULES) {
      if (cand.startsWith(from)) {
        const mapped = to + cand.slice(from.length);
        if (fs.existsSync(path.join(REPO_ROOT, mapped))) return mapped;
      }
    }
  // 2) 原样就存在
  for (const cand of cands) if (fs.existsSync(path.join(REPO_ROOT, cand))) return cand;
  // 3) 裸文件名兜底：仅接受全仓唯一匹配
  const hits = baseIndex.get(path.basename(fp)) || [];
  if (hits.length === 1) return hits[0];
  return null;
}

// ---------------------------------------------------------------------------
// 符号抽取与定位
// ---------------------------------------------------------------------------
const NOISE = new Set(['pub', 'self', 'impl', 'async', 'const', 'static', 'struct', 'enum',
  'trait', 'type', 'fn', 'let', 'mut', 'use', 'crate', 'mod', 'new', 'default', 'from', 'into']);
// 纯大写缩写（A2A / URL / HTTP / SDK…）不是可靠锚点
const isAcronym = s => /^[A-Z0-9_]{1,5}$/.test(s);

// 条目的 name 字段形态很杂：`Runner::global()`、`Task（任务）`、
// `create_model_client()（模型 client 工厂）`、纯中文机制描述……
// 这里把能当锚点的标识符按可信度从高到低排出来。
export function extractSymbols(name) {
  const out = [];
  const push = (sym, owner) => {
    if (!sym || NOISE.has(sym) || isAcronym(sym)) return;
    if (!out.some(c => c.sym === sym && c.owner === owner)) out.push({ sym, owner: owner || null });
  };
  for (const m of name.matchAll(/([A-Za-z_]\w*)::(\w+)/g)) { push(m[2], m[1]); push(m[1], null); }
  for (const m of name.matchAll(/\b([a-z_][a-z0-9_]{3,})\b(?=\s*\()/g)) push(m[1], null);
  for (const m of name.matchAll(/\b([A-Z]\w{2,})\b/g)) push(m[1], null);
  for (const m of name.matchAll(/\b([a-z_][a-z0-9_]{4,})\b/g)) push(m[1], null);
  return out;
}

// 足够独特、才允许参与跨文件兜底的符号（否则 server/headers 这类通用词会撞到无关声明）
const distinctive = s => /^[A-Z]\w{5,}$/.test(s) || (/^[a-z]\w*_\w+$/.test(s) && s.length >= 8);

const esc = s => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

// 归属校验：命中行向上回溯，最近的 impl 块必须是 impl <owner>
function ownerOk(src, lineNo, owner) {
  const lines = src.split('\n');
  for (let i = lineNo - 1; i >= 0 && i > lineNo - 1 - 500; i--) {
    const l = lines[i];
    if (/^\s*impl\b/.test(l)) return new RegExp(`\\bimpl\\b[^{]*\\b${esc(owner)}\\b`).test(l);
    if (/^\s*(pub(\s*\([^)]*\))?\s+)?(struct|enum|trait|union)\s+\w/.test(l)) return false;
  }
  return true;
}

// 强定位：必须带 Rust 结构关键字
export function locate(src, { sym, owner }) {
  for (const t of [`\\bfn\\s+${esc(sym)}\\b`,
                   `\\b(?:struct|enum|trait|type|union)\\s+${esc(sym)}\\b`,
                   `\\b(?:const|static)\\s+${esc(sym)}\\b`]) {
    const re = new RegExp(t, 'g');
    let m;
    while ((m = re.exec(src)) !== null) {
      const line = src.slice(0, m.index).split('\n').length;
      if (!owner || ownerOk(src, line, owner)) return line;
    }
  }
  return null;
}

// 弱定位：裸词，仅接受「足够长 且 全文件唯一出现」
export function locateWeak(src, sym) {
  if (sym.length < 8) return null;
  const hits = [...src.matchAll(new RegExp(`\\b${esc(sym)}\\b`, 'g'))];
  if (hits.length !== 1) return null;
  return src.slice(0, hits[0].index).split('\n').length;
}

// 跨文件兜底：全仓找该符号的唯一 pub 声明
export function locateCrossFile(sym, excludeFile) {
  if (!distinctive(sym)) return null;
  const hits = (symIndex.get(sym) || []).filter(h => h.file !== excludeFile);
  return hits.length === 1 ? hits[0] : null;
}

// ---------------------------------------------------------------------------
// 坐标解析
// ---------------------------------------------------------------------------
// path 字段的取值形态（本仓坐标）：
//   'a/b.rs:12'          单行
//   'a/b.rs:12-14'       行区间
//   'a/b.rs:71/90/91'    多个离散行
//   'a/b.rs'             只到文件
//   'a/b.rs（尾注）'      带中文尾注
//   'a/b/'               目录
// 返回 null 表示这不是一个本仓坐标（描述性文本、三方路径等）。
export function parseCoord(value) {
  let v = String(value);
  const mAnnot = /^(.*?\.rs)(（[^）]*）)$/.exec(v);
  const annot = mAnnot ? mAnnot[2] : '';
  if (mAnnot) v = mAnnot[1];

  const m = /^(.*?\.rs)(?::(\d+(?:[-/]\d+)*))?$/.exec(v);
  if (m) return {
    file: m[1],
    lines: m[2] ? m[2].split(/[-/]/).map(Number) : [],
    lineText: m[2] || '',                                 // 原样的 ':N' / ':N-M' / ':N/M' 后缀
    annot, isDir: false, raw: String(value),
  };

  if (!annot && /^[A-Za-z0-9_./-]+\/$/.test(v))            // 目录形态 'a/b/'
    return { file: v, lines: [], lineText: '', annot: '', isDir: true, raw: String(value) };

  return null;
}

// ---------------------------------------------------------------------------
// 条目加载
// ---------------------------------------------------------------------------
export function dataFiles() {
  return fs.readdirSync(DATA_DIR).filter(f => f.endsWith('.js')).sort();
}

// 数据文件是 `const DOC_X = [...]`，const 是词法绑定、不会挂到 vm context 对象上，
// 所以要在同一个 context 里再跑一段把它们导出。
export function loadEntries() {
  const ctx = {};
  vm.createContext(ctx);
  const names = [];
  for (const f of dataFiles()) {
    const code = fs.readFileSync(path.join(DATA_DIR, f), 'utf8');
    const m = code.match(/const\s+(DOC_[A-Z0-9_]+)\s*=/);
    if (m) names.push(m[1]);
    vm.runInContext(code, ctx);
  }
  vm.runInContext(`globalThis.__all = [${names.join(',')}].flat();`, ctx);
  return ctx.__all;
}

// 递归收集所有名为 path 的键值（含 defs 等嵌套结构）
export function collectPaths(obj) {
  const acc = [];
  const walk = x => {
    if (Array.isArray(x)) x.forEach(walk);
    else if (x && typeof x === 'object')
      for (const [k, v] of Object.entries(x)) k === 'path' ? acc.push(v) : walk(v);
  };
  walk(obj);
  return acc;
}

// 剥离所有 path 键，用于"除 path 外内容未变"的不变量校验
export function stripPaths(v) {
  if (Array.isArray(v)) return v.map(stripPaths);
  if (v && typeof v === 'object')
    return Object.fromEntries(Object.entries(v).filter(([k]) => k !== 'path').map(([k, x]) => [k, stripPaths(x)]));
  return v;
}
