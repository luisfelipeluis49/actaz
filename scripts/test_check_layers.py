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


def run(files: dict[str, str]) -> tuple[int, str]:
    with tempfile.TemporaryDirectory() as folder:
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
