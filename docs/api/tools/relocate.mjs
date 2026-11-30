#!/usr/bin/env node
// 把 docs/api 条目的源码坐标重新锚定到当前代码。
//
// 核心 crate 每次大重构（目录改名、文件搬迁、符号拆解）之后，
// 数据文件里的 `path: '文件:行号'` 都会失效。本工具按 lib.mjs 的映射规则
// 换掉文件路径，再按条目自身描述去找符号的真实声明行。
//
// 用法：
//   node docs/api/tools/relocate.mjs                 # dry-run，只出报告
//   node docs/api/tools/relocate.mjs --write         # 就地重写数据文件
//   node docs/api/tools/relocate.mjs --only=mcp.js   # 只处理一个文件
//   node docs/api/tools/relocate.mjs --report=r.tsv  # 指定报告路径
//
// 这是"重定位器"，不是"生成器"：它不新增/删除条目，也不改任何非 path 字段。
// 改完请务必跑 check.mjs。
import fs from 'fs';
import path from 'path';
import {
  REPO_ROOT, DATA_DIR, WHITELIST, dataFiles, parseCoord,
  mapFile, extractSymbols, locate, locateWeak, locateCrossFile,
} from './lib.mjs';

const argv = process.argv.slice(2);
const write = argv.includes('--write');
const only = (argv.find(a => a.startsWith('--only=')) || '').split('=')[1] || null;
const reportPath = (argv.find(a => a.startsWith('--report=')) || '').split('=')[1]
  || '/tmp/jiuwen-docs-relocate.tsv';

// 同行内联的 path 字段：{ name: 'x', path: '...', desc: ... }
const INLINE_PATH = /^(\s+\{.*?\bpath: ')([^']+)(')/;

const report = { changed: [], manual: [], skipped: [] };

for (const f of dataFiles()) {
  if (only && f !== only) continue;
  const abs = path.join(DATA_DIR, f);
  const lines = fs.readFileSync(abs, 'utf8').split('\n');
  let entryName = null;      // 当前条目的 4 空格 name
  let touched = false;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/^    id: '/.test(line)) entryName = null;
    const mName = /^    name: '([^']*)'/.exec(line);
    if (mName) entryName = mName[1];

    const label = `${f}:${i + 1}`;
    const mPath = /^(\s+)path: '(.*?)'(,?)\s*$/.exec(line);

    if (!mPath) {
      // 同行内联的 path（当前仅 core-a2a.js 有 4 处）
      const mi = INLINE_PATH.exec(line);
      if (mi) {
        const v = mi[2];
        const mc = /^(.*?):(\d+)/.exec(v);
        const f2 = mc ? mc[1] : v;
        if (/\.rs$/.test(f2)) {
          const nf = mapFile(f2);
          if (!nf) report.manual.push([label, v, '内联 path：文件无法定位']);
          else if (nf !== f2) {
            lines[i] = line.slice(0, mi.index + mi[1].length) + v.replace(f2, nf)
              + line.slice(mi.index + mi[1].length + v.length);
            touched = true;
            report.changed.push([label, v, v.replace(f2, nf), '内联 path：文件重定位（行号未动）']);
          } else report.skipped.push([label, v, '内联 path：文件本就正确']);
        }
      }
      continue;
    }

    const [, indent, value, comma] = mPath;

    // path 的归属 name：4 空格用条目名；更深缩进向上找同级 name
    let owner = entryName;
    if (indent.length > 4) {
      for (let j = i - 1; j >= 0 && j > i - 60; j--) {
        const mm = new RegExp(`^ {${indent.length}}name: '([^']*)'`).exec(lines[j]);
        if (mm) { owner = mm[1]; break; }
        if (/^\s*\},?\s*$/.test(lines[j]) && j < i - 1) break;
      }
    }

    if (WHITELIST.some(re => re.test(value))) {
      report.skipped.push([label, value, '非本仓/三方，白名单']);
      continue;
    }

    const coord = parseCoord(value);
    if (!coord) {
      report.skipped.push([label, value, '非坐标（描述性文本/三方路径）']);
      continue;
    }
    const { file: oldFile, lines: lineNums, lineText, annot, isDir } = coord;
    const oldLine = lineNums.length ? lineNums[0] : null;
    // 多行引用（:71/90/91）无法判断该锚哪一行，只换文件路径、保留原行号列表
    const multiLine = lineNums.length > 1;

    let newFile = mapFile(oldFile);
    if (!newFile) {
      report.manual.push([label, value, '文件无法定位（规则+前缀+basename 都没找到）']);
      continue;
    }

    // 多行引用：只换文件路径，行号列表保留（无法判断该锚哪一行）
    if (multiLine) {
      if (newFile !== oldFile) {
        lines[i] = `${indent}path: '${newFile}:${lineText}${annot}'${comma}`;
        touched = true;
        report.changed.push([label, value, `${newFile}:${lineText}${annot}`, '多行引用：仅改文件路径']);
      } else {
        report.skipped.push([label, value, '多行引用：文件本就正确']);
      }
      continue;
    }

    // 无行号（含目录形态）：只更新文件名
    if (oldLine === null) {
      if (newFile !== oldFile) {
        lines[i] = `${indent}path: '${newFile}${annot}'${comma}`;
        touched = true;
        report.changed.push([label, value, `${newFile}${annot}`,
          isDir ? '目录重定位' : '文件重定位（原无行号）']);
      } else {
        report.skipped.push([label, value, isDir ? '目录本就正确' : '无行号且文件本就正确']);
      }
      continue;
    }

    // 行号重锚：强定位 → 弱定位 → 跨文件兜底
    const src = fs.readFileSync(path.join(REPO_ROOT, newFile), 'utf8');
    let newLine = null, hitSym = null, strong = true;
    const cands = owner ? extractSymbols(owner) : [];

    for (const s of cands) {
      const l = locate(src, s);
      if (l) { newLine = l; hitSym = s.sym; break; }
    }
    if (newLine === null) {
      for (const s of cands) {
        const l = locateWeak(src, s.sym);
        if (l) { newLine = l; hitSym = s.sym; strong = false; break; }
      }
    }
    if (newLine === null) {
      for (const s of cands) {
        const hit = locateCrossFile(s.sym, newFile);
        if (hit) { newFile = hit.file; newLine = hit.line; hitSym = s.sym; strong = false; break; }
      }
    }

    if (newLine === null) {
      // 文件能定位、符号定不了 → 保留行号，交人工
      if (newFile !== oldFile) {
        lines[i] = `${indent}path: '${newFile}:${oldLine}${annot}'${comma}`;
        touched = true;
      }
      report.manual.push([label, value, `符号未命中（name=${owner || '无'}）→ 已改文件、保留行号`]);
      continue;
    }

    const nv = `${newFile}:${newLine}`;
    const delta = newLine - oldLine;
    const moved = newFile !== mapFile(oldFile);
    lines[i] = `${indent}path: '${nv}${annot}'${comma}`;
    touched = true;
    report.changed.push([label, value, nv + annot,
      `${newLine !== oldLine ? `行号 ${delta > 0 ? '+' : ''}${delta}` : '行号未变'} · 符号 ${hitSym}`
      + (moved ? ' · 跨文件重定位（定义已不在原文件）' : '')
      + (!strong && !moved ? '（弱匹配，需抽查）' : '')]);
  }

  if (write && touched) fs.writeFileSync(abs, lines.join('\n'));
}

// ---------------------------------------------------------------------------
// 报告
// ---------------------------------------------------------------------------
fs.writeFileSync(reportPath,
  ['bucket\tloc\told\tnew\tnote',
   ...report.changed.map(r => ['changed', ...r].join('\t')),
   ...report.manual.map(r => ['manual', ...r].join('\t')),
   ...report.skipped.map(r => ['skipped', ...r].join('\t'))].join('\n'));

const w = s => process.stdout.write(s + '\n');
w(`模式: ${write ? '写入' : 'dry-run（加 --write 落盘）'}`);
w(`\n=== 已重定位 ${report.changed.length} 处 ===`);
for (const [l, o, n, why] of report.changed.slice(0, 20)) w(`  ${l}\n    - ${o}\n    + ${n}   [${why}]`);
if (report.changed.length > 20) w(`  ... 另有 ${report.changed.length - 20} 处（见报告）`);

w(`\n=== 需人工处理 ${report.manual.length} 处 ===`);
for (const [l, v, why] of report.manual) w(`  ${l}  ${v}\n      → ${why}`);

w(`\n=== 跳过 ${report.skipped.length} 处 ===`);
const byReason = {};
for (const [, , why] of report.skipped) byReason[why] = (byReason[why] || 0) + 1;
for (const [k, v] of Object.entries(byReason)) w(`  ${v} 处  ${k}`);

w(`\n报告: ${reportPath}`);
if (!write) w('未改动任何文件。确认无误后加 --write 重跑。');
