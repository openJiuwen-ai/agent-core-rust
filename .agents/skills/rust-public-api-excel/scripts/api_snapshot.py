"""按接口保存版本基线，并同步 Excel 与原生 Markdown 表格。"""

import hashlib
import json
import re
import tempfile
import zipfile
from pathlib import Path
from xml.etree import ElementTree as ET


HEADERS = ["序号", "模块名称", "外部接口", "类型", "中文简要说明", "定义文件", "版本"]
STATE_NAME = "rust-api-state.json"
DOC_NAME = "OpenJiuwen Rust API 文档.md"

# 保留字符串、字符和生命周期；忽略注释、空白，避免排版导致接口版本变化。
TOKEN = re.compile(
    r'//[^\n]*|/\*.*?\*/|(?:br|cr|r)(?P<hashes>\#*)".*?"(?P=hashes)'
    r'|(?:b|c)?"(?:\\.|[^"\\])*"|b?\'(?:\\.|[^\'\\])\''
    r"|'[A-Za-z_][A-Za-z0-9_]*|[A-Za-z_][A-Za-z0-9_]*|[^\s]",
    re.S,
)
ITEM = re.compile(
    r"\bpub\s+(?:(?:async|unsafe|const|extern)\s+)*(?:\"[^\"]*\"\s+)?"
    r"(struct|enum|trait|fn|const|type|static|mod)\s+([A-Za-z_][A-Za-z0-9_]*)\b"
)


def rust_tokens(text):
    tokens = []
    cursor = 0
    while cursor < len(text):
        match = TOKEN.search(text, cursor)
        if match is None:
            break
        value = match.group()
        cursor = match.end()
        if value.startswith("/*"):
            # Rust 允许嵌套块注释，不能在内层的第一个 */ 处结束。
            cursor = match.start() + 2
            depth = 1
            while cursor < len(text) and depth:
                if text.startswith("/*", cursor):
                    depth += 1
                    cursor += 2
                elif text.startswith("*/", cursor):
                    depth -= 1
                    cursor += 2
                else:
                    cursor += 1
        elif not value.startswith("//"):
            tokens.append(value)
    return tokens


def declaration(tokens, start):
    """取单项完整定义；不把同文件其他定义混入摘要。"""
    depth = 0
    for index in range(start, len(tokens)):
        token = tokens[index]
        if token in ("{", "(", "["):
            depth += 1
        elif token in ("}", ")", "]"):
            depth -= 1
            if depth == 0 and token == "}":
                return tokens[start:index + 1]
        elif token == ";" and depth == 0:
            return tokens[start:index + 1]
    return tokens[start:]


def attributes_before(tokens, index):
    attributes = []
    before = index
    while before and tokens[before - 1] == "]":
        depth = 1
        opening = before - 2
        while opening >= 0 and depth:
            depth += (tokens[opening] == "]") - (tokens[opening] == "[")
            opening -= 1
        if opening < 0 or tokens[opening] != "#":
            break
        attributes = tokens[opening:before] + attributes
        before = opening
    return attributes


def definition_index(text):
    tokens = rust_tokens(text)
    result = {}
    for index, token in enumerate(tokens):
        if token != "pub":
            continue
        match = ITEM.match(" ".join(tokens[index:index + 9]))
        if match:
            kind, name = match.groups()
            result.setdefault((kind, name), []).append(attributes_before(tokens, index) + declaration(tokens, index))
    return result


def item_fingerprint(item, source_root, sources, indexes):
    """源码项、公开方法和 feature 参与比较；序号及文件位置不参与。"""
    kind = item["kind"] or "mod"
    name = item["path"].rsplit("::", 1)[-1]
    file = source_root.parents[2] / item["file"] if item["file"] else None
    definitions = indexes.get(file, {}).get((kind, name), [])
    payload = {"kind": kind, "feature": item["feature"], "definitions": definitions}
    # 类型的方法仍归属类型这一行；变更公开方法时更新该类型的版本。
    if kind in ("struct", "enum", "type") and file in sources:
        tokens = rust_tokens(sources[file])
        methods = []
        for index, token in enumerate(tokens):
            if token != "impl":
                continue
            block = declaration(tokens, index)
            if "{" not in block:
                continue
            opening = block.index("{")
            header = block[:opening]
            target = header[header.index("for") + 1:] if "for" in header else header[1:]
            target = target[:target.index("where")] if "where" in target else target
            # 跳过 impl 的泛型声明，仅比较实际目标类型名。
            if target and target[0] == "<":
                depth = 0
                for end, value in enumerate(target):
                    depth += (value == "<") - (value == ">")
                    if depth == 0:
                        target = target[end + 1:]
                        break
            target_name = target[:target.index("<")] if "<" in target else target
            if not target_name or target_name[-1] != name:
                continue
            if "for" in header:
                methods.append(attributes_before(tokens, index) + block)
            else:
                body = block[opening + 1:-1]
                public_items = []
                depth = 0
                for offset, value in enumerate(body):
                    if depth == 0 and value == "pub" and ITEM.match(" ".join(body[offset:offset + 9])):
                        public_items.append(attributes_before(body, offset) + declaration(body, offset))
                    depth += (value in ("{", "(", "[")) - (value in ("}", ")", "]"))
                if public_items:
                    public_tokens = [value for item_tokens in public_items for value in item_tokens]
                    methods.append(attributes_before(tokens, index) + header + ["{"] + public_tokens + ["}"])
        payload["methods"] = sorted(methods)
    encoded = json.dumps(payload, ensure_ascii=False, sort_keys=True).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def markdown_cells(line):
    return [v.strip().strip("`").replace(r"\|", "|").replace(r"\\", "\\")
            for v in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def find_table(text):
    lines = text.splitlines(keepends=True)
    start = 0
    for index, line in enumerate(lines):
        cells = markdown_cells(line) if line.lstrip().startswith("|") else []
        if cells[:6] == HEADERS[:6]:
            end = index + 1
            while end < len(lines) and lines[end].lstrip().startswith("|"):
                end += 1
            return start, start + sum(len(value) for value in lines[index:end]), lines[index:end]
        start += len(line)
    return len(text), len(text), []


def previous_rows(text):
    _start, _end, lines = find_table(text)
    headers = markdown_cells(lines[0]) if lines else []
    result = {}
    for line in lines[2:]:
        cells = markdown_cells(line)
        if len(cells) != len(headers):
            raise ValueError("原 Markdown 接口表列数不一致，请先修复")
        record = dict(zip(headers, cells))
        key = record["外部接口"]
        if key in result:
            raise ValueError(f"Markdown 接口表存在重复路径：{key}")
        result[key] = record
    return result


def render_markdown(text, table):
    newline = "\r\n" if "\r\n" in text else "\n"
    start, end, _lines = find_table(text)
    lines = ["| `序号` | `模块名称` | 外部接口 | `类型` | 中文简要说明 | 定义文件 | `版本` |",
             "| --- | --- | --- | --- | --- | --- | --- |"]
    for row in table:
        cells = []
        for index, value in enumerate(row):
            value = str(value).replace("\\", r"\\").replace("|", r"\|").replace("\r", " ").replace("\n", " ")
            cells.append(f"`{value}`" if index in (2, 3, 5) else value)
        lines.append("| " + " | ".join(cells) + " |")
    prefix = text[:start]
    if prefix and not prefix.endswith(newline * 2):
        prefix += newline * (1 if prefix.endswith(newline) else 2)
    return prefix + newline.join(lines) + newline + text[end:]


def prepare_snapshot(table, items, version, source_root, sources, doc_text, old_state=None):
    if len(table) != len(items) or len({row[2] for row in table}) != len(table):
        raise ValueError("接口明细与源码项数量不匹配，或存在重复公开路径")
    baseline = previous_rows(doc_text)
    if old_state is not None:
        if old_state.get("schema") != 1 or not isinstance(old_state.get("interfaces"), dict):
            raise ValueError("不支持的 API 版本基线格式")
    previous = old_state["interfaces"] if old_state is not None else {}
    for key, record in previous.items():
        if not all(field in record for field in ("fingerprint", "content", "version")) or not record["version"]:
            raise ValueError(f"接口版本基线缺少字段：{key}")
    indexes = {file: definition_index(text) for file, text in sources.items()}
    state = {"schema": 1, "interfaces": {}}
    versioned = []
    counts = dict(added=0, changed=0, removed=0, unchanged=0)
    for row, item in zip(table, items):
        key = row[2]
        fingerprint = item_fingerprint(item, source_root, sources, indexes)
        # 展示内容也参与比较，但源码移动、排序不改变接口版本。
        content = [row[1], row[2], row[3], row[4]]
        old = previous.get(key)
        if old is not None:
            if old["fingerprint"] == fingerprint and old["content"] == content:
                item_version = old["version"]
                counts["unchanged"] += 1
            else:
                item_version = version
                counts["changed"] += 1
        else:
            record = baseline.get(key) if old_state is None else None
            if record and [record[h] for h in HEADERS[1:5]] == content:
                item_version = record.get("版本") or version
                counts["unchanged"] += 1
            else:
                item_version = version
                counts["changed" if record else "added"] += 1
        state["interfaces"][key] = {"fingerprint": fingerprint, "content": content, "version": item_version}
        versioned.append((*row, item_version))
    counts["removed"] = len(set(previous if old_state is not None else baseline) - set(state["interfaces"]))
    return versioned, state, counts


def workbook_matches(path, table):
    """按列名读取旧工作簿，兼容共享字符串及手工调整后的列顺序。"""
    namespace = {"s": "http://schemas.openxmlformats.org/spreadsheetml/2006/main"}
    with zipfile.ZipFile(path) as book:
        shared = []
        if "xl/sharedStrings.xml" in book.namelist():
            strings = ET.fromstring(book.read("xl/sharedStrings.xml"))
            shared = ["".join(node.itertext()) for node in strings]
        sheet = ET.fromstring(book.read("xl/worksheets/sheet1.xml"))
        rows = []
        for row in sheet.findall("s:sheetData/s:row", namespace):
            values = {}
            for cell in row.findall("s:c", namespace):
                value = cell.findtext("s:v", "", namespace)
                if cell.get("t") == "s":
                    value = shared[int(value)]
                elif cell.get("t") == "inlineStr":
                    value = "".join(cell.find("s:is", namespace).itertext())
                values[re.sub(r"\d", "", cell.get("r"))] = value
            rows.append(values)
        if not rows:
            return False
        columns = {header: column for column, header in rows[0].items()}
        if not all(header in columns for header in HEADERS):
            return False
        return [[row.get(columns[header], "") for header in HEADERS] for row in rows[1:]] == [list(row) for row in table]


def refresh(table, items, repo, source_root, sources, version, write_xlsx):
    directory = repo / "docs/zh/2.开发指南/API文档"
    doc = directory / DOC_NAME
    # 原文必须已存在，防止路径错误时另建不完整入口文档。
    text = doc.read_bytes().decode("utf-8")
    state_file = directory / STATE_NAME
    old_state = json.loads(state_file.read_text(encoding="utf-8")) if state_file.exists() else None
    table, state, counts = prepare_snapshot(table, items, version, source_root, sources, text, old_state)
    markdown = render_markdown(text, table).encode("utf-8")
    state_bytes = (json.dumps(state, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    out = directory / f"rust-api-{version}.xlsx"
    changed = old_state is None or any(counts[key] for key in ("added", "changed", "removed"))
    candidates = [out, directory / "rust-api.xlsx", *sorted(directory.glob("rust-api-*.xlsx"))]
    matching_book = any(workbook_matches(path, table) for path in dict.fromkeys(candidates) if path.is_file())
    if not changed and markdown == doc.read_bytes() and matching_book:
        print(f"接口无变化，保留各接口原版本（当前 crate {version}）")
        return table, state, counts
    temp_root = repo / "temp"
    temp_root.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="rust-api-refresh-", dir=temp_root) as temp:
        staging = Path(temp)
        write_xlsx(table, staging / out.name)
        (staging / doc.name).write_bytes(markdown)
        (staging / state_file.name).write_bytes(state_bytes)
        # 最后替换基线；中途失败时，下次仍能按上次成功基线重试。
        for destination in (out, doc, state_file):
            staged = staging / destination.name
            if not destination.exists() or staged.read_bytes() != destination.read_bytes():
                staged.replace(destination)
    print(f"接口 {len(table)}：新增 {counts['added']}，变更 {counts['changed']}，删除 {counts['removed']}，未变 {counts['unchanged']}")
    print(out)
    print(doc)
    return table, state, counts
