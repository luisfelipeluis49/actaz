import contextlib
import importlib.util
import io
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check-layers.py")
spec = importlib.util.spec_from_file_location("check_layers", SCRIPT)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


CORE = "".join(
    f'#[path = "../../../src/{name}/mod.rs"]\npub mod {name};\n'
    for name in ("config", "events", "mail", "models", "services", "support")
)


def run(files: dict[str, str], core: str = CORE) -> tuple[int, str]:
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder) / guard.CORE_ROOT
        root.parent.mkdir(parents=True)
        root.write_text(core)
        for name, text in files.items():
            file = Path(folder) / "src" / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(text)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = guard.main(Path(folder))
        return code, out.getvalue()


class CheckLayers(unittest.TestCase):
    def assert_fails(self, name: str, text: str, line: int, link: str):
        code, out = run({name: text})
        self.assertEqual(code, 1, text)
        self.assertEqual(out.count("FAIL"), 1, out)
        self.assertIn(f"FAIL src/{name}:{line}: ", out)
        self.assertIn(f"`{link}`", out)

    def assert_passes(self, name: str, text: str):
        self.assertEqual(run({name: text}), (0, ""))

    def test_the_repository_passes(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = guard.main(SCRIPT.parent.parent)
        self.assertEqual((code, out.getvalue()), (0, ""))

    def test_no_files_at_all_fail(self):
        code, out = run({})
        self.assertEqual(code, 1)
        self.assertIn("found no Rust file", out)

    def test_the_core_crate_holds_exactly_the_lower_layers(self):
        listener = '#[path = "../../../src/listeners/mod.rs"]\npub mod listeners;\n'
        other_file = CORE.replace("src/mail/mod.rs", "src/http/mod.rs")
        for core in (CORE + listener, CORE.replace("pub mod mail;", ""), other_file, ""):
            code, out = run({"support/a.rs": ""}, core)
            self.assertEqual((code, out.count("FAIL")), (1, 1), core)
            self.assertIn("crates/core/src/lib.rs", out)

    def test_code_in_the_crates_folder_fails(self):
        code, out = run({"support/a.rs": "", "../crates/core/src/extra.rs": ""})
        self.assertEqual((code, out.count("FAIL")), (1, 1))
        self.assertIn("FAIL crates/core/src/extra.rs:1: code belongs in src/", out)

    def test_a_job_without_a_name_fails(self):
        for attribute in ("#[job]", "#[job(queue = \"mail\")]", "#[laravel::job(\n    tries = 3,\n)]", "#[queue::job]"):
            code, out = run({"services/a.rs": f"\n{attribute}\nasync fn send() {{}}\n"})
            self.assertEqual((code, out.count("FAIL")), (1, 1), attribute)
            self.assertIn("FAIL src/services/a.rs:2: this `#[job]` has no `name`", out)

    def test_a_named_job_and_other_attributes_pass(self):
        self.assert_passes("services/a.rs", '#[job(\n    queue = "a",\n    name = "app::x",\n)]\nasync fn x() {}\n')
        self.assert_passes("services/a.rs", "// #[job]\n#[derive(Clone)]\nstruct Job { job: [u8; 2] }\n")

    def test_the_own_layer_and_lower_ones_pass(self):
        self.assert_passes("services/a.rs", "use crate::models::User;\nuse crate::services::b;\nuse crate::support::c;\n")
        self.assert_passes("http/a.rs", "use crate::{jobs::A, services::{b, c}};\n")

    def test_each_layer_fails_on_the_next_one(self):
        layers = [sorted(names)[0] for names in guard.LAYERS]
        for low, high in zip(layers, layers[1:]):
            self.assert_fails(f"{low}/a.rs", f"use crate::{high}::X;\n", 1, f"crate::{high}::X")

    def test_a_grouped_use_names_the_line_of_the_link(self):
        text = "use crate::{\n    config::A,\n    services::{\n        b,\n    },\n};\n"
        self.assert_fails("models/a.rs", text, 4, "crate::services::b")

    def test_two_links_in_one_group_are_two_failures(self):
        code, out = run({"models/a.rs": "use crate::{http::A, jobs::{B as C}, support::D};\n"})
        self.assertEqual((code, out.count("FAIL")), (1, 2))

    def test_super_paths_are_followed(self):
        self.assert_fails("services/a.rs", "use super::super::http::X;\n", 1, "crate::http::X")
        self.assert_fails("services/a/mod.rs", "use super::super::http::X;\n", 1, "crate::http::X")
        self.assert_fails("services/a/b.rs", "use super::super::super::http::X;\n", 1, "crate::http::X")
        self.assert_passes("services/a/b.rs", "use super::super::http::X;\n")

    def test_super_in_an_inline_module_starts_there(self):
        self.assert_passes("services/a.rs", "mod tests {\n    use super::super::http::X;\n}\n")
        text = "mod tests {\n    fn f() { if a { b } }\n}\nuse super::super::http::X;\n"
        self.assert_fails("services/a.rs", text, 4, "crate::http::X")

    def test_paths_in_code_macros_and_attributes_count(self):
        self.assert_fails("models/a.rs", "fn f() {\n    crate::services::b::c(1);\n}\n", 2, "crate::services::b::c")
        self.assert_fails("models/a.rs", 'fn f() { json!({"a": crate::services::B}) }\n', 1, "crate::services::B")
        self.assert_fails("models/a.rs", '#[serde(with = "crate::http::x")]\n', 1, "crate::http::x")

    def test_the_crate_root_is_not_a_way_around(self):
        self.assert_fails("models/a.rs", "use crate as root;\n", 1, "crate")
        self.assert_fails("models/a.rs", "use crate::*;\n", 1, "crate::*")
        self.assert_fails("models/a.rs", "use crate::Thing;\n", 1, "crate::Thing")
        self.assert_fails("models/a.rs", "use crate::{self as root};\n", 1, "crate")
        self.assert_fails("models/a.rs", "use super::super::{self as root};\n", 1, "crate")
        self.assert_fails("models/mod.rs", "use super as root;\n", 1, "crate")

    def test_a_second_name_for_the_crate_fails(self):
        for name in ("models/a.rs", "lib.rs"):
            code, out = run({name: "// extern crate self\nextern crate self as root;\nextern crate alloc;\n"})
            self.assertEqual((code, out.count("FAIL")), (1, 1), out)
            self.assertIn(f"FAIL src/{name}:2: `extern crate self`", out)

    def test_the_own_module_under_another_name_passes(self):
        self.assert_passes("models/a.rs", "use super as models;\nuse self::b::{self as c};\nfn f() { self as i64 }\n")

    def test_comments_text_and_visibility_do_not_count(self):
        text = (
            "// crate::http::x\n/* a /* crate::http::x */ crate::http::x */\n"
            'const A: &str = "see crate::http::x";\nconst B: &str = r#"" crate::http::x"#;\n'
            "const C: char = '\"';\npub(crate) fn f<'a>(self) { self.http }\n"
        )
        self.assert_passes("models/a.rs", text)

    def test_lines_are_right_after_text_over_several_lines(self):
        self.assert_fails("models/a.rs", 'const A: &str = "\n\n";\nuse crate::jobs::X;\n', 4, "crate::jobs::X")

    def test_a_new_top_level_folder_or_file_needs_a_layer(self):
        for name in ("workers/mod.rs", "workers.rs"):
            code, out = run({name: ""})
            self.assertEqual(code, 1)
            self.assertIn("no layer", out)


if __name__ == "__main__":
    unittest.main()
