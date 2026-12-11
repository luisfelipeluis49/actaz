"""Unit tests for scripts/stylus-guard.py (python3 -m unittest discover scripts)."""
import contextlib
import importlib.util
import io
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "stylus_guard", Path(__file__).resolve().parent / "stylus-guard.py")
guard = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(guard)

BODY = "    let x = 1;\n" * 18


def rust_fn(name, extra=0):
    return f"fn {name}() {{\n{BODY}{'    let y = 2;' + chr(10) if extra else ''}}}\n"


def long_rust_fn(name="big"):
    return rust_fn(name, extra=1)


def filler(n):
    return "// filler\n" * n


class CounterTests(unittest.TestCase):
    def long_count(self, text, ext=".rs"):
        return guard.count_long_functions(text, ext)

    def test_threshold_is_twenty_lines(self):
        self.assertEqual(self.long_count(rust_fn("ok")), 0)
        self.assertEqual(self.long_count(long_rust_fn()), 1)

    def test_braces_in_strings_and_comments_are_ignored(self):
        text = 'fn a() {\n let s = "}}}";\n // }\n /* } /* } */ } */\n let c = \'}\';\n}\n' + long_rust_fn()
        self.assertEqual(self.long_count(text), 1)

    def test_raw_strings_and_lifetimes(self):
        text = 'fn a<\'x>(v: &\'x str) {\n let s = r#"} "quoted" }"#;\n}\n' + long_rust_fn()
        self.assertEqual(self.long_count(text), 1)

    def test_nested_braces_and_closures_stay_in_one_function(self):
        body = "    let f = |v| {\n        if v { 1 } else { 2 }\n    };\n" * 7
        self.assertEqual(self.long_count("fn a() {\n" + body + "}\n"), 1)

    def test_declarations_without_body_are_skipped(self):
        text = "trait T {\n    fn a(&self, v: [u8; 4]) -> u8;\n}\n"
        self.assertEqual(self.long_count(text), 0)

    def test_multiline_signature_counts_from_fn_line(self):
        sig = "fn a(\n    x: u8,\n    y: u8,\n) -> u8\nwhere\n    u8: Copy,\n{\n"
        self.assertEqual(self.long_count(sig + BODY + "}\n"), 1)

    def test_typescript_function_and_arrow(self):
        body = "  const a = 1;\n" * 19
        fn = "function big(): { a: number } {\n" + body + "  return { a: 1 };\n}\n"
        arrow = "const Big = async (p: P): Promise<void> => {\n" + body + "  go();\n};\n"
        self.assertEqual(self.long_count(fn, ".ts"), 1)
        self.assertEqual(self.long_count(arrow, ".tsx"), 1)

    def test_typescript_strings_and_jsx_apostrophes(self):
        text = "const a = () => {\n  return <p>Don't {x}</p>;\n};\n" + "const s = '}';\n"
        self.assertEqual(self.long_count(text, ".tsx"), 0)

    def test_non_arrow_assignment_is_not_a_function(self):
        self.assertEqual(self.long_count("const a = (1 + 2) * 3;\n", ".ts"), 0)

    def test_go_functions_and_methods(self):
        body = "\tx := 1\n" * 19
        fn = "func Big() {\n" + body + "}\n"
        method = "func (s *S) Big() error {\n" + body + "\treturn nil\n}\n"
        ok = "func Ok() {\n" + "\tx := 1\n" * 18 + "}\n"
        self.assertEqual(self.long_count(fn, ".go"), 1)
        self.assertEqual(self.long_count(method, ".go"), 1)
        self.assertEqual(self.long_count(ok, ".go"), 0)

    def test_go_braces_in_strings_runes_and_comments_are_ignored(self):
        text = ('func a() {\n\ts := "}}}"\n\tr := \'}\'\n\tq := `}\n}`\n'
                '\t// }\n\t/* } */\n}\n' + "func big() {\n" + "\tx := 1\n" * 19 + "}\n")
        self.assertEqual(self.long_count(text, ".go"), 1)

    def test_go_signature_types_and_literals(self):
        sig = "func a(m map[string]struct{}) interface{ M() } {\n"
        lit = "\tf := func() {\n\t\tg()\n\t}\n" * 7
        self.assertEqual(self.long_count(sig + lit + "\treturn nil\n}\n", ".go"), 1)
        self.assertEqual(self.long_count("func a[T any](v []T) {\n\tg(v)\n}\n", ".go"), 0)

    def test_go_generic_method_and_generic_signatures(self):
        body = "\tx := 1\n" * 19
        method = "func (s *S[T]) M() {\n" + body + "}\n"
        ret_map = "func f[K comparable, V any](m map[K]V) map[string]interface{} {\n" + body + "}\n"
        self.assertEqual(self.long_count(method, ".go"), 1)
        self.assertEqual(self.long_count(ret_map, ".go"), 1)

    def test_go_function_returning_a_func_type(self):
        text = "func f() func() {\n" + "\tx := 1\n" * 19 + "}\n"
        self.assertEqual(self.long_count(text, ".go"), 1)
        self.assertEqual(self.long_count("func g() func() {\n\treturn nil\n}\n", ".go"), 0)

    def test_go_declaration_without_body_is_skipped(self):
        self.assertEqual(self.long_count("func asm(x int) int\n" + "var y = 1\n" * 30, ".go"), 0)

    def test_go_files_are_scanned_but_dependency_dirs_are_not(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("main.go", "pkg/a.go", "node_modules/x/y.go", "target/z.go"):
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text("package p\n")
            self.assertEqual(sorted(guard.scan_repo(root)), ["main.go", "pkg/a.go"])

    def test_line_count(self):
        self.assertEqual(guard.count_lines("a\nb\n"), 2)
        self.assertEqual(guard.count_lines("a\nb"), 2)
        self.assertEqual(guard.count_lines(""), 0)


def baseline(files=None, exemptions=None):
    return {"exemptions": exemptions or {}, "files": files or {}}


class CheckTests(unittest.TestCase):
    def problems(self, scan, base):
        return guard.check(scan, base)

    def test_clean_repo_passes(self):
        self.assertEqual(self.problems({"a.rs": (10, 0)}, baseline()), [])

    def test_growing_a_capped_file_fails(self):
        out = self.problems({"a.rs": (601, 0)}, baseline({"a.rs": {"max_lines": 600}}))
        self.assertEqual(len(out), 1)
        self.assertIn("601 lines, cap is 600", out[0])

    def test_new_file_over_500_fails(self):
        out = self.problems({"a.rs": (501, 0)}, baseline())
        self.assertIn("cap is 500", out[0])

    def test_new_long_function_fails(self):
        out = self.problems({"a.rs": (50, 1)}, baseline())
        self.assertIn("allowed 0", out[0])

    def test_long_function_growth_fails(self):
        out = self.problems({"a.rs": (50, 3)}, baseline({"a.rs": {"long_fns": 2}}))
        self.assertIn("allowed 2", out[0])

    def test_shrunk_below_500_but_listed_fails(self):
        out = self.problems({"a.rs": (480, 0)}, baseline({"a.rs": {"max_lines": 600}}))
        self.assertEqual(len(out), 1)
        self.assertTrue(out[0].startswith("STALE"))

    def test_shrunk_but_cap_not_lowered_fails(self):
        out = self.problems({"a.rs": (550, 0)}, baseline({"a.rs": {"max_lines": 600}}))
        self.assertTrue(out and out[0].startswith("STALE"))

    def test_fewer_long_functions_than_baseline_fails(self):
        out = self.problems({"a.rs": (50, 1)}, baseline({"a.rs": {"long_fns": 2}}))
        self.assertTrue(out and out[0].startswith("STALE"))

    def test_deleted_file_entry_fails(self):
        out = self.problems({}, baseline({"gone.rs": {"long_fns": 1}}))
        self.assertIn("no longer exists", out[0])

    def test_exemptions_are_not_violations(self):
        base = baseline(exemptions={"db/seeders/*": "data", "x.rs": "sealed"})
        scan = {"db/seeders/a/b.rs": (9000, 40), "x.rs": (700, 3)}
        self.assertEqual(self.problems(scan, base), [])


class UpdateTests(unittest.TestCase):
    def test_update_lowers_and_removes_entries(self):
        base = baseline({"a.rs": {"max_lines": 700, "long_fns": 4}, "b.rs": {"long_fns": 1}})
        scan = {"a.rs": (650, 2), "b.rs": (40, 0)}
        out = guard.lower_baseline(base, scan)
        self.assertEqual(out["files"], {"a.rs": {"max_lines": 650, "long_fns": 2}})

    def test_update_never_raises_or_adds(self):
        base = baseline({"a.rs": {"max_lines": 600, "long_fns": 1}})
        scan = {"a.rs": (900, 5), "new.rs": (900, 5)}
        out = guard.lower_baseline(base, scan)
        self.assertEqual(out["files"], {"a.rs": {"max_lines": 600, "long_fns": 1}})

    def test_update_drops_max_lines_at_or_below_500(self):
        base = baseline({"a.rs": {"max_lines": 600, "long_fns": 1}})
        out = guard.lower_baseline(base, {"a.rs": (500, 1)})
        self.assertEqual(out["files"], {"a.rs": {"long_fns": 1}})


class EndToEndTests(unittest.TestCase):
    def make_repo(self, files):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        for name, text in files.items():
            path = Path(tmp.name) / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return tmp.name

    def run_guard(self, root, *flags):
        with contextlib.redirect_stderr(io.StringIO()):
            return guard.main(["--root", root, *flags])

    def write_baseline(self, root, files):
        data = {"exemptions": {}, "files": files}
        Path(root, ".stylus-baseline.json").write_text(guard.format_baseline(data))

    def test_check_then_regress(self):
        root = self.make_repo({"src/big.rs": filler(520), "src/a.rs": long_rust_fn()})
        self.write_baseline(root, {"src/big.rs": {"max_lines": 520},
                                   "src/a.rs": {"long_fns": 1}})
        self.assertEqual(self.run_guard(root), 0)
        Path(root, "src/big.rs").write_text(filler(521))
        self.assertEqual(self.run_guard(root), 1)

    def test_update_after_refactor_makes_check_pass(self):
        root = self.make_repo({"src/big.rs": filler(520)})
        self.write_baseline(root, {"src/big.rs": {"max_lines": 520}})
        Path(root, "src/big.rs").write_text(filler(400))
        self.assertEqual(self.run_guard(root), 1)
        self.assertEqual(self.run_guard(root, "--update"), 0)
        self.assertEqual(self.run_guard(root), 0)

    def test_update_does_not_hide_a_new_violation(self):
        root = self.make_repo({"src/a.rs": rust_fn("a")})
        self.write_baseline(root, {})
        Path(root, "src/a.rs").write_text(long_rust_fn())
        self.assertEqual(self.run_guard(root, "--update"), 1)


if __name__ == "__main__":
    unittest.main()
