# -*- coding: utf-8 -*-
import json
import re
import subprocess
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape

REPO = Path(__file__).resolve().parents[4]
root = REPO / "crates" / "core" / "src"


def core_version():
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"],
        cwd=REPO,
        check=True,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    metadata = json.loads(result.stdout)
    core_manifest = (REPO / "crates" / "core" / "Cargo.toml").resolve()
    for package in metadata["packages"]:
        if Path(package["manifest_path"]).resolve() == core_manifest:
            return package["version"]
    raise SystemExit("cargo metadata 中找不到 openjiuwen-core")


def module_entry(name):
    rs = root / f"{name}.rs"
    mod = root / name / "mod.rs"
    if rs.exists():
        return rs
    if mod.exists():
        return mod
    raise SystemExit(f"public module {name} has no {rs} or {mod}")


def public_modules():
    text = (root / "lib.rs").read_text(encoding="utf-8")
    found = []
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("pub(crate)") or stripped.startswith("pub(super)"):
            continue
        match = re.match(r"pub mod ([A-Za-z0-9_]+)\s*;", stripped)
        if match:
            found.append(match.group(1))
    return found


TOP = [(name, module_entry(name)) for name in public_modules()]
FILES = {p: p.read_text(encoding="utf-8", errors="ignore") for p in root.rglob("*.rs")}

def strip_comments(text):
    out, i, n = [], 0, len(text)
    while i < n:
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            if j < 0:
                break
            out.append("\n" * text[i:j + 2].count("\n"))
            i = j + 2
            continue
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                j = n
            out.append("\n" * text[i:j].count("\n"))
            i = j
            continue
        if text[i] in "\"'":
            q = text[i]
            if text.startswith(q * 3, i):
                j = text.find(q * 3, i + 3)
                if j < 0:
                    break
                out.append("\n" * text[i:j + 3].count("\n"))
                i = j + 3
                continue
            j = i + 1
            while j < n and text[j] != q:
                if text[j] == "\\":
                    j += 2
                    continue
                j += 1
            out.append("\n" * text[i:min(n, j + 1)].count("\n"))
            i = j + 1
            continue
        out.append(text[i])
        i += 1
    return "".join(out)

def zero_spans(code):
    depth, start, out = 0, 0, []
    for i, ch in enumerate(code):
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                out.append(code[start:i + 1])
                start = i + 1
        elif ch == ";" and depth == 0:
            out.append(code[start:i + 1])
            start = i + 1
    return out

def feature_of(stmt):
    return "、".join(dict.fromkeys(re.findall(r'feature\s*=\s*"([^"]+)"', stmt[:600])))

def is_private(stmt):
    head = stmt.lstrip()[:40]
    return head.startswith("pub(crate)") or head.startswith("pub(super)")

def is_private(stmt):
    head = stmt.lstrip()[:40]
    return head.startswith("pub(crate)") or head.startswith("pub(super)")

def parse_use(expr):
    expr = re.sub(r"\s+", " ", expr).strip().rstrip(";")
    if "{" in expr:
        path, inner = expr.split("{", 1)
        path = path.strip().rstrip(":").strip()
        inner = inner.split("}")[0]
        names = []
        for part in inner.split(","):
            part = part.strip()
            if not part:
                continue
            if " as " in part:
                src, alias = [x.strip() for x in part.split(" as ", 1)]
                names.append((alias, f"{path}::{src}" if path else src))
            else:
                names.append((part.split("::")[-1], f"{path}::{part}" if path else part))
        return names
    if expr.endswith("::*"):
        return [("*", expr[:-3].strip())]
    if " as " in expr:
        src, alias = [x.strip() for x in expr.rsplit(" as ", 1)]
        return [(alias, src)]
    if "::" in expr:
        return [(expr.rsplit("::", 1)[1], expr)]
    return [(expr, expr)]

def mod_file(parent, name):
    base = (parent.parent if parent.name == "mod.rs" else parent.parent / parent.stem) / name
    if (base / "mod.rs").exists():
        return base / "mod.rs"
    if base.with_suffix(".rs").exists():
        return base.with_suffix(".rs")
    return None

def resolve_use_file(origin):
    origin = origin.replace("self::", "").replace("crate::", "")
    parts = [p for p in origin.split("::") if p and p != "*"]
    for cut in range(len(parts), 0, -1):
        rel = root.joinpath(*parts[:cut])
        if (rel / "mod.rs").exists():
            return rel / "mod.rs"
        if rel.with_suffix(".rs").exists():
            return rel.with_suffix(".rs")
    return None

ITEM_RE = re.compile(
    r"(?m)((?:^[ \t]*///[^\n]*\n)*)[ \t]*pub(?:\([^)]+\))?\s+(?:async\s+)?(struct|enum|trait|fn|const|type|static)\s+([A-Za-z0-9_]+)\b"
)
BY_FILE = {}
for path, text in FILES.items():
    found = {}
    for m in ITEM_RE.finditer(text):
        docs = [re.sub(r"^///\s?", "", ln).strip() for ln in m.group(1).splitlines()]
        docs = [d for d in docs if d and not d.startswith("#")]
        doc = re.sub(r"\s+", " ", " ".join(docs)).strip()
        found.setdefault(m.group(3), (m.group(2), doc))
    BY_FILE[path] = found

def lookup(name, origin, fallback_file):
    f = resolve_use_file(origin) if origin else None
    if f and name in BY_FILE.get(f, {}):
        kind, doc = BY_FILE[f][name]
        return kind, doc, f
    if fallback_file and name in BY_FILE.get(fallback_file, {}):
        kind, doc = BY_FILE[fallback_file][name]
        return kind, doc, fallback_file
    for path, items in BY_FILE.items():
        if name in items:
            kind, doc = items[name]
            return kind, doc, path
    return "", "", fallback_file

def collect(path):
    code = strip_comments(path.read_text(encoding="utf-8"))
    items = []
    for sp in zero_spans(code):
        s = sp.strip()
        if not s or "cfg(test)" in s[:100] or is_private(s):
            continue
        feat = feature_of(s)
        if re.search(r"\bpub\s+use\b", s):
            for name, origin in parse_use(s.split("pub use", 1)[1]):
                items.append(("use", name, origin, feat, sp))
        elif re.search(r"\bpub\s+mod\s+", s):
            m = re.search(r"\bpub\s+mod\s+([A-Za-z0-9_]+)", s)
            items.append(("mod", m.group(1), "", feat, sp))
        else:
            m = re.search(r"\bpub\s+(?:async\s+)?(struct|enum|trait|fn|const|type|static)\s+([A-Za-z0-9_]+)", s)
            if m:
                items.append((m.group(1), m.group(2), "", feat, sp))
    return items

rows, seen = [], set()

def add(module, path, kind, feature, doc, file):
    if not path or path.endswith("::") or path.endswith("::*"):
        return
    if (module, path) in seen:
        return
    seen.add((module, path))
    rel = ""
    if file:
        rel = "crates/core/src/" + file.relative_to(root).as_posix()
    rows.append({
        "module": module,
        "path": path,
        "kind": kind,
        "feature": feature,
        "doc": doc,
        "file": rel,
    })

def expand_glob(origin, module, prefix, feature, parent):
    f = resolve_use_file(origin)
    if not f:
        return
    for kind, name, origin2, feat, span in collect(f):
        if kind == "mod" or name == "*":
            continue
        real_kind, doc, src = lookup(name, origin2, f)
        add(module, f"{prefix}::{name}", real_kind or kind, feat or feature, doc, src or f)

def absorb(module, prefix, source, feature, depth):
    if isinstance(source, Path):
        items = collect(source)
        parent = source
    else:
        parent = None
        items = []
        code = strip_comments(source)
        for sp in zero_spans(code):
            s = sp.strip()
            if not s or is_private(s) or "cfg(test)" in s[:80]:
                continue
            feat = feature_of(s) or feature
            if re.search(r"\bpub\s+use\b", s):
                for name, origin in parse_use(s.split("pub use", 1)[1]):
                    items.append(("use", name, origin, feat, sp))
            elif re.search(r"\bpub\s+mod\s+", s):
                m = re.search(r"\bpub\s+mod\s+([A-Za-z0-9_]+)", s)
                items.append(("mod", m.group(1), "", feat, sp))
            else:
                m = re.search(r"\bpub\s+(?:async\s+)?(struct|enum|trait|fn|const|type|static)\s+([A-Za-z0-9_]+)", s)
                if m:
                    items.append((m.group(1), m.group(2), "", feat, sp))
    for kind, name, origin, feat, span in items:
        feat = feat or feature
        if kind == "mod":
            if depth >= 2:
                add(module, f"{prefix}::{name}", "mod", feat, "公开子模块", parent)
                continue
            if "{" in span:
                body = span[span.find("{") + 1:span.rfind("}")]
                absorb(module, f"{prefix}::{name}", body, feat, depth + 1)
            else:
                child = mod_file(parent, name) if parent else None
                if child:
                    absorb(module, f"{prefix}::{name}", child, feat, depth + 1)
                else:
                    add(module, f"{prefix}::{name}", "mod", feat, "公开子模块", parent)
        elif name == "*":
            expand_glob(origin, module, prefix, feat, parent)
        else:
            real_kind, doc, src = lookup(name, origin, parent if isinstance(parent, Path) else None)
            add(module, f"{prefix}::{name}", real_kind or ("" if kind == "use" else kind), feat, doc, src)

for mod, f in TOP:
    absorb(mod, f"openjiuwen_core::{mod}", f, "", 0)

KIND = {
    "struct": "结构体",
    "enum": "枚举",
    "trait": "trait",
    "fn": "函数",
    "const": "常量",
    "type": "类型别名",
    "static": "静态值",
    "mod": "模块",
    "": "模块",
}
GLOSS = {
    "agent": "智能体", "memory": "记忆", "task": "任务", "terminal": "终态",
    "session": "会话", "config": "配置", "client": "客户端", "server": "服务端",
    "event": "事件", "message": "消息", "tool": "工具", "workflow": "工作流",
    "stream": "流", "request": "请求", "response": "响应", "card": "卡片",
    "error": "错误", "result": "结果", "state": "状态", "user": "用户",
    "scope": "作用域", "store": "存储", "index": "索引", "vector": "向量",
    "model": "模型", "prompt": "提示词", "context": "上下文", "runner": "运行器",
    "team": "团队", "graph": "图", "node": "节点", "edge": "边", "plugin": "插件",
    "remote": "远程", "output": "输出", "input": "输入", "manager": "管理器",
    "factory": "工厂", "provider": "提供者", "builder": "构建器", "registry": "注册表",
    "handler": "处理器", "scheduler": "调度器", "executor": "执行器",
    "component": "组件", "mode": "模式", "type": "类型", "react": "ReAct",
    "new": "新建", "is": "是否", "get": "获取", "set": "设置", "create": "创建",
    "build": "构建", "parse": "解析", "validate": "校验", "register": "注册",
    "delete": "删除", "update": "更新", "add": "添加", "remove": "移除",
    "merge": "合并", "search": "检索", "callback": "回调", "rail": "rail",
}


def split_name(name):
    name = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", name)
    name = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", name)
    return [w.lower() for w in name.split("_") if w]


def gloss_words(words):
    return "".join(GLOSS.get(w, w) for w in words)


def zh_from_name(kind, name):
    if name.startswith("ReAct") and len(name) > 5:
        return "ReAct" + zh_from_name(kind, name[5:])
    words = split_name(name)
    if kind == "fn" and words == ["new"]:
        return "构造一个新实例。"
    prefixes = {
        "is": "判断{}是否成立。",
        "has": "判断是否拥有{}。",
        "get": "获取{}。",
        "set": "设置{}。",
        "create": "创建{}。",
        "build": "创建{}。",
        "make": "创建{}。",
        "parse": "解析{}。",
        "validate": "校验{}。",
        "register": "注册{}。",
        "delete": "删除{}。",
        "update": "更新{}。",
        "add": "添加{}。",
        "remove": "移除{}。",
        "merge": "合并{}。",
        "search": "检索{}。",
    }
    if kind == "fn" and words and words[0] in prefixes:
        return prefixes[words[0]].format(gloss_words(words[1:]))
    if kind == "fn":
        return gloss_words(words) + "。"
    if kind == "mod":
        return gloss_words(words) + "模块。"
    return gloss_words(words) + KIND.get(kind, "接口") + "。"


def first_sentence(doc):
    sentence = re.split(r"[。\n]", doc)[0]
    sentence = re.sub(r"`([^`]+)`", r"\1", sentence)
    sentence = re.sub(r"\s+", " ", sentence).strip(" -*")
    return sentence


def zh(kind, name, doc, feature):
    if doc and re.search(r"[\u4e00-\u9fff]", doc):
        text = first_sentence(doc)
    else:
        text = zh_from_name(kind, name)
    if text and not text.endswith(("。", "！", "？")):
        text += "。"
    if feature:
        text += f"需启用 feature：{feature}。"
    return text[:160]


def col_name(n):
    s = ""
    while n:
        n, r = divmod(n - 1, 26)
        s = chr(65 + r) + s
    return s


def inline_row(values, row_no):
    cells = []
    for c_i, val in enumerate(values, 1):
        ref = f"{col_name(c_i)}{row_no}"
        if isinstance(val, int):
            cells.append(f'<c r="{ref}"><v>{val}</v></c>')
        else:
            cells.append(
                f'<c r="{ref}" t="inlineStr"><is><t xml:space="preserve">{escape(str(val))}</t></is></c>'
            )
    return f'<row r="{row_no}">{"".join(cells)}</row>'


def worksheet(headers, data, drawing=False):
    body = [inline_row(headers, 1)]
    body.extend(inline_row(list(row), i) for i, row in enumerate(data, 2))
    last = len(data) + 1
    draw = '<drawing r:id="rId1"/>' if drawing else ""
    return f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheetData>{"".join(body)}</sheetData>
<autoFilter ref="A1:{col_name(len(headers))}{last}"/>
{draw}
</worksheet>'''


def chart_xml(sheet_name, title, last_data_row):
    return f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<c:chart>
<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="zh-CN" sz="1400" b="1"/><a:t>{escape(title)}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>
<c:plotArea><c:layout/>
<c:barChart>
<c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="1"/>
<c:ser>
<c:idx val="0"/><c:order val="0"/>
<c:tx><c:v>接口数</c:v></c:tx>
<c:cat><c:strRef><c:f>'{sheet_name}'!$A$2:$A${last_data_row}</c:f></c:strRef></c:cat>
<c:val><c:numRef><c:f>'{sheet_name}'!$B$2:$B${last_data_row}</c:f></c:numRef></c:val>
</c:ser>
<c:dLbls><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/></c:dLbls>
<c:axId val="1"/><c:axId val="2"/>
</c:barChart>
<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="2"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/></c:catAx>
<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="b"/></c:legend>
<c:plotVisOnly val="1"/>
</c:chart>
</c:chartSpace>'''


def grouped_chart_xml(sheet_name, title, last_data_row, series_count):
    series = []
    for index in range(series_count):
        column = col_name(index + 2)
        series.append(f'''<c:ser>
<c:idx val="{index}"/><c:order val="{index}"/>
<c:tx><c:strRef><c:f>'{sheet_name}'!${column}$1</c:f></c:strRef></c:tx>
<c:cat><c:strRef><c:f>'{sheet_name}'!$A$2:$A${last_data_row}</c:f></c:strRef></c:cat>
<c:val><c:numRef><c:f>'{sheet_name}'!${column}$2:${column}${last_data_row}</c:f></c:numRef></c:val>
</c:ser>''')
    return f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<c:chart>
<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="zh-CN" sz="1400" b="1"/><a:t>{escape(title)}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>
<c:plotArea><c:layout/>
<c:barChart>
<c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>
{"".join(series)}
<c:dLbls><c:showVal val="0"/><c:showCatName val="0"/><c:showSerName val="0"/></c:dLbls>
<c:axId val="1"/><c:axId val="2"/>
</c:barChart>
<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="2"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/></c:catAx>
<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>
</c:plotArea>
<c:legend><c:legendPos val="b"/></c:legend>
<c:plotVisOnly val="1"/>
</c:chart>
</c:chartSpace>'''


def drawing_xml(from_col=3, to_col=14, from_row=1, to_row=18):
    return f'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<xdr:twoCellAnchor>
<xdr:from><xdr:col>{from_col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{from_row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
<xdr:to><xdr:col>{to_col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{to_row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
<xdr:graphicFrame macro="">
<xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart"/><xdr:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></xdr:cNvGraphicFramePr></xdr:nvGraphicFramePr>
<xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1"/>
</a:graphicData></a:graphic>
</xdr:graphicFrame><xdr:clientData/>
</xdr:twoCellAnchor></xdr:wsDr>'''


def write_xlsx(table):
    from collections import Counter
    modules = Counter(row[1] for row in table)
    kinds = Counter(row[3] for row in table)
    mod_rows = sorted(modules.items(), key=lambda item: (-item[1], item[0]))
    order = ["结构体", "枚举", "trait", "函数", "常量", "类型别名", "静态值", "模块"]
    kind_rows = [(name, kinds[name]) for name in order if kinds.get(name)]
    total = len(table)
    order = [name for name in order if kinds.get(name)]
    cross = {name: Counter() for name in modules}
    for row in table:
        cross[row[1]][row[3]] += 1
    module_order = [name for name, _count in mod_rows]
    cross_rows = []
    for name in module_order:
        counts = [cross[name].get(kind, 0) for kind in order]
        cross_rows.append([name, *counts, sum(counts)])
    cross_rows.append(["合计", *[sum(item[index] for item in cross_rows) for index in range(1, len(order) + 2)]])
    mod_rows.append(("合计", total))
    kind_rows.append(("合计", total))
    detail = worksheet(
        ["序号", "模块名称", "外部接口", "类型", "中文简要说明", "定义文件"],
        table,
    )
    mod_sheet = worksheet(["模块名称", "接口数"], mod_rows, drawing=True)
    kind_sheet = worksheet(["类型", "接口数"], kind_rows, drawing=True)
    cross_sheet = worksheet(["模块名称", *order, "合计"], cross_rows, drawing=True)
    out = REPO / "docs" / "zh" / "2.开发指南" / "API文档" / f"rust-api-{core_version()}.xlsx"
    out.parent.mkdir(parents=True, exist_ok=True)
    content_types = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet3.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet4.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
<Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>
<Override PartName="/xl/charts/chart2.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>
<Override PartName="/xl/charts/chart3.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>
<Override PartName="/xl/drawings/drawing1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>
<Override PartName="/xl/drawings/drawing2.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>
<Override PartName="/xl/drawings/drawing3.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>
</Types>"""
    styles = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs></styleSheet>"""
    empty_rels = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"""
    tmp = out.with_suffix(".tmp.xlsx")
    with zipfile.ZipFile(tmp, "w", compression=zipfile.ZIP_DEFLATED) as book:
        book.writestr("[Content_Types].xml", content_types)
        book.writestr("_rels/.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>""")
        book.writestr("xl/workbook.xml", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets>
<sheet name="对外接口" sheetId="1" r:id="rId1"/>
<sheet name="模块统计" sheetId="2" r:id="rId2"/>
<sheet name="类型统计" sheetId="3" r:id="rId3"/>
<sheet name="模块类型统计" sheetId="4" r:id="rId5"/>
</sheets></workbook>""")
        book.writestr("xl/_rels/workbook.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet3.xml"/>
<Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet4.xml"/>
</Relationships>""")
        book.writestr("xl/styles.xml", styles)
        book.writestr("xl/worksheets/sheet1.xml", detail)
        book.writestr("xl/worksheets/sheet2.xml", mod_sheet)
        book.writestr("xl/worksheets/sheet3.xml", kind_sheet)
        book.writestr("xl/worksheets/sheet4.xml", cross_sheet)
        book.writestr("xl/worksheets/_rels/sheet1.xml.rels", empty_rels)
        book.writestr("xl/worksheets/_rels/sheet2.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/>
</Relationships>""")
        book.writestr("xl/worksheets/_rels/sheet3.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing2.xml"/>
</Relationships>""")
        book.writestr("xl/worksheets/_rels/sheet4.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing3.xml"/>
</Relationships>""")
        book.writestr("xl/charts/chart1.xml", chart_xml("模块统计", "各模块接口数", len(mod_rows)))
        book.writestr("xl/charts/chart2.xml", chart_xml("类型统计", "各类型接口数", len(kind_rows)))
        book.writestr("xl/charts/chart3.xml", grouped_chart_xml("模块类型统计", "各模块的接口类型", len(module_order) + 1, len(order)))
        book.writestr("xl/drawings/drawing1.xml", drawing_xml())
        book.writestr("xl/drawings/drawing2.xml", drawing_xml())
        book.writestr("xl/drawings/drawing3.xml", drawing_xml(0, 16, len(cross_rows) + 2, len(cross_rows) + 22))
        book.writestr("xl/drawings/_rels/drawing1.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/>
</Relationships>""")
        book.writestr("xl/drawings/_rels/drawing2.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart2.xml"/>
</Relationships>""")
        book.writestr("xl/drawings/_rels/drawing3.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart3.xml"/>
</Relationships>""")
    try:
        tmp.replace(out)
    except PermissionError:
        raise SystemExit(f"目标文件被占用，请先关闭 Excel。结果已写到 {tmp}")
    print(f"rows {total}")
    print(f"modules {len(mod_rows)} kinds {len(kind_rows)}")
    print(out)


table = []
for index, row in enumerate(rows, 1):
    kind = row["kind"] or "mod"
    name = row["path"].rsplit("::", 1)[-1]
    table.append((
        str(index),
        row["module"],
        row["path"],
        KIND.get(kind, "模块"),
        zh(kind, name, row["doc"], row["feature"]),
        row["file"],
    ))
write_xlsx(table)
