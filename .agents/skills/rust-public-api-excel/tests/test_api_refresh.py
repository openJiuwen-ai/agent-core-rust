"""验证接口独立升版、双产物一致及重复刷新无改动。"""

import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch


SCRIPTS = Path(__file__).resolve().parents[1] / "scripts"
sys.path.insert(0, str(SCRIPTS))
from api_snapshot import (  # noqa: E402
    DOC_NAME, STATE_NAME, prepare_snapshot, previous_rows, refresh, render_markdown, workbook_matches,
)

spec = importlib.util.spec_from_file_location("api_workbook_builder", SCRIPTS / "build_public_api_xlsx.py")
builder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder)


class ApiRefreshTests(unittest.TestCase):
    def setUp(self):
        temp = SCRIPTS.parents[3] / "temp"
        temp.mkdir(exist_ok=True)
        self.workspace = tempfile.TemporaryDirectory(prefix="api-version-test-", dir=temp)
        self.addCleanup(self.workspace.cleanup)
        self.repo = Path(self.workspace.name)
        self.root = self.repo / "crates/core/src"
        self.root.mkdir(parents=True)
        self.file = self.root / "sample.rs"
        self.directory = self.repo / "docs/zh/2.开发指南/API文档"
        self.directory.mkdir(parents=True)
        self.doc = self.directory / DOC_NAME
        self.doc.write_text("# API\n\n导航正文。\n\n", encoding="utf-8")
        self.items = [self.item("first"), self.item("second")]
        self.table = [self.row("1", "first"), self.row("2", "second")]
        self.source = 'pub fn first() -> u8 { 1 }\npub fn second() -> u8 { 2 }\n'

    def item(self, name, kind="fn"):
        return dict(module="sample", path="openjiuwen_core::sample::" + name,
                    kind=kind, feature="", doc="", file="crates/core/src/sample.rs")

    def row(self, number, name, kind="函数"):
        return (number, "sample", "openjiuwen_core::sample::" + name,
                kind, "测试接口。", "crates/core/src/sample.rs")

    def snapshot(self, version="0.1.0", state=None, text="", source=None):
        return prepare_snapshot(self.table, self.items, version, self.root,
                                {self.file: self.source if source is None else source}, text, state)

    def run_refresh(self, version="0.1.0"):
        return refresh(self.table, self.items, self.repo, self.root,
                       {self.file: self.source}, version, builder.write_xlsx)

    def test_only_changed_or_new_items_receive_current_version(self):
        _table, baseline, _counts = self.snapshot()
        self.source = self.source.replace("first() -> u8", "first() -> u16")
        self.items.append(self.item("third"))
        self.table.append(self.row("3", "third"))
        self.source += "pub fn third() {}\n"
        table, _state, counts = self.snapshot("0.2.0", baseline)
        self.assertEqual([row[-1] for row in table], ["0.2.0", "0.1.0", "0.2.0"])
        self.assertEqual(counts, dict(added=1, changed=1, removed=0, unchanged=1))

    def test_crate_bump_and_repeated_refresh_leave_all_artifacts_untouched(self):
        self.run_refresh()
        before = {p.name: (p.read_bytes(), p.stat().st_mtime_ns) for p in self.directory.iterdir()}
        self.run_refresh("0.2.0")
        self.run_refresh("0.2.0")
        after = {p.name: (p.read_bytes(), p.stat().st_mtime_ns) for p in self.directory.iterdir()}
        self.assertEqual(before, after)
        self.assertFalse((self.directory / "rust-api-0.2.0.xlsx").exists())

    def test_comments_formatting_unrelated_items_and_locations_do_not_bump(self):
        _table, baseline, _counts = self.snapshot()
        source = '// 无关注释\n/* 外层 /* 内层 */ 注释 */\npub fn first ( ) -> u8 { 1 }\npub fn second() -> u8 { 2 }\npub fn other() {}'
        _table, _state, counts = self.snapshot("0.2.0", baseline, source=source)
        self.assertEqual(counts["changed"], 0)
        for index, row in enumerate(self.table):
            self.table[index] = (str(index + 10), *row[1:5], "crates/core/src/moved.rs")
            self.items[index] = dict(self.items[index], file="crates/core/src/moved.rs")
        table, _state, counts = prepare_snapshot(self.table, self.items, "0.2.0", self.root,
                                               {self.root / "moved.rs": self.source}, "", baseline)
        self.assertEqual([row[-1] for row in table], ["0.1.0", "0.1.0"])
        self.assertEqual(counts["changed"], 0)

    def test_feature_and_summary_change_only_the_affected_item(self):
        _table, baseline, _counts = self.snapshot()
        self.items[0]["feature"] = "new_feature"
        self.table[1] = (*self.table[1][:4], "新的接口说明。", self.table[1][5])
        table, _state, counts = self.snapshot("0.2.0", baseline)
        self.assertEqual([row[-1] for row in table], ["0.2.0", "0.2.0"])
        self.assertEqual(counts["changed"], 2)

    def test_public_type_surface_and_function_behavior_are_detected(self):
        cases = [
            ("struct", "结构体", "pub struct Test { pub value: u8 }", "pub struct Test { pub value: u16 }"),
            ("enum", "枚举", "pub enum Test { A }", "pub enum Test { A, B }"),
            ("trait", "trait", "pub trait Test { fn get(&self); }", "pub trait Test { fn get(&mut self); }"),
            ("struct", "结构体", "pub struct Test; impl Test { pub fn get(&self) {} }", "pub struct Test; impl Test { pub fn get(&mut self) {} }"),
            ("struct", "结构体", "pub struct Test; impl Other for Test { fn get(&self) {} }", "pub struct Test; impl Other for Test { fn get(&mut self) {} }"),
            ("fn", "函数", "pub fn Test() -> u8 { 1 }", "pub fn Test() -> u8 { 2 }"),
            ("struct", "结构体", "#[derive(Clone)] pub struct Test;", "#[derive(Clone, Copy)] pub struct Test;"),
            ("struct", "结构体", "pub struct Test<T>(T); impl<T: Clone> Test<T> { pub fn get(&self) {} }", "pub struct Test<T>(T); impl<T: Copy> Test<T> { pub fn get(&self) {} }"),
            ("struct", "结构体", "pub struct Test; impl Test { pub fn get(&self) {} }", "pub struct Test; impl Test { #[cfg(feature = \"extra\")] pub fn get(&self) {} }"),
        ]
        for kind, label, before, after in cases:
            with self.subTest(kind=kind, before=before):
                self.items = [self.item("Test", kind)]
                self.table = [self.row("1", "Test", label)]
                _table, baseline, _counts = self.snapshot(source=before)
                table, _state, counts = self.snapshot("0.2.0", baseline, source=after)
                self.assertEqual(table[0][-1], "0.2.0")
                self.assertEqual(counts["changed"], 1)

    def test_private_and_other_type_methods_do_not_bump(self):
        self.items = [self.item("Test", "struct")]
        self.table = [self.row("1", "Test", "结构体")]
        before = "pub struct Test; impl Test { fn private() -> u8 { 1 } pub fn get(&self) {} } impl Other { pub fn get(&self) {} }"
        _table, baseline, _counts = self.snapshot(source=before)
        after = before.replace("{ 1 }", "{ 2 }").replace("impl Other { pub fn get(&self)", "impl Other { pub fn get(&mut self)")
        table, _state, counts = self.snapshot("0.2.0", baseline, source=after)
        self.assertEqual(table[0][-1], "0.1.0")
        self.assertEqual(counts["changed"], 0)

    def test_bootstrap_versions_markdown_preservation_and_workbook_parity(self):
        initial = [(*row, "0.0.9") for row in self.table]
        prefix = "# API\r\n\r\n导航正文。\r\n\r\n"
        suffix = "\r\n## 其他内容\r\n\r\n保留。\r\n"
        self.doc.write_bytes((render_markdown(prefix, initial) + suffix).encode("utf-8"))
        table, state, _counts = self.run_refresh("0.1.0")
        text = self.doc.read_bytes().decode("utf-8")
        self.assertTrue(text.startswith(prefix))
        self.assertTrue(text.endswith(suffix))
        self.assertNotIn("<table", text)
        self.assertEqual([row[-1] for row in table], ["0.0.9", "0.0.9"])
        self.assertEqual({r["版本"] for r in previous_rows(text).values()}, {"0.0.9"})
        self.assertTrue(workbook_matches(self.directory / "rust-api-0.1.0.xlsx", table))
        self.assertEqual(json.loads((self.directory / STATE_NAME).read_text(encoding="utf-8")), state)

    def test_removed_item_is_deleted_and_old_workbook_is_preserved(self):
        self.run_refresh()
        old_book = (self.directory / "rust-api-0.1.0.xlsx").read_bytes()
        self.table.pop()
        self.items.pop()
        table, state, counts = self.run_refresh("0.2.0")
        self.assertEqual(counts["removed"], 1)
        self.assertEqual(len(state["interfaces"]), 1)
        self.assertEqual(table[0][-1], "0.1.0")
        self.assertEqual((self.directory / "rust-api-0.1.0.xlsx").read_bytes(), old_book)
        self.assertTrue(workbook_matches(self.directory / "rust-api-0.2.0.xlsx", table))

    def test_failed_output_does_not_advance_baseline(self):
        self.run_refresh()
        baseline = (self.directory / STATE_NAME).read_bytes()
        self.source = self.source.replace("{ 1 }", "{ 3 }")
        with patch.object(Path, "replace", side_effect=PermissionError("occupied")):
            with self.assertRaises(PermissionError):
                self.run_refresh("0.2.0")
        self.assertEqual((self.directory / STATE_NAME).read_bytes(), baseline)

    def test_invalid_baseline_does_not_silently_reset_versions(self):
        with self.assertRaises(ValueError):
            self.snapshot("0.2.0", {"schema": 99, "interfaces": {}})


if __name__ == "__main__":
    unittest.main()
