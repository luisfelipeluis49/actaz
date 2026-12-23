import contextlib
import importlib.util
import io
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("check-test-modules.py")
spec = importlib.util.spec_from_file_location("check_test_modules", SCRIPT)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


def run(main_rs: str, areas: dict[str, str], files: list[str]) -> tuple[int, str]:
    with tempfile.TemporaryDirectory() as folder:
        tests = Path(folder) / "tests"
        (tests / "areas").mkdir(parents=True)
        (tests / "main.rs").write_text(main_rs)
        for name in files:
            (tests / name).parent.mkdir(exist_ok=True)
            (tests / name).write_text("")
        for name, text in areas.items():
            (tests / "areas" / name).write_text(text)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = guard.main(Path(folder))
        return code, out.getvalue()


class CheckTestModules(unittest.TestCase):
    files = ["common/mod.rs", "agenda.rs", "vault/mod.rs"]
    main_rs = "mod common;\nmod agenda;\nmod vault;\n"

    def test_every_module_in_one_area_passes(self):
        areas = {"law.rs": "mod common;\nmod agenda;\n", "platform.rs": "mod common;\nmod vault;\n"}
        self.assertEqual(run(self.main_rs, areas, self.files), (0, ""))

    def test_no_test_files_at_all_fail(self):
        code, out = run("", {}, [])
        self.assertEqual(code, 1)
        self.assertIn("found no test file", out)

    def test_a_file_missing_from_the_main_program_fails(self):
        areas = {"law.rs": "mod agenda;\nmod vault;\n"}
        code, out = run(self.main_rs, areas, [*self.files, "new.rs"])
        self.assertEqual(code, 1)
        self.assertIn("tests/new.rs is not declared", out)

    def test_a_module_in_no_area_or_in_two_fails(self):
        areas = {"law.rs": "mod agenda;\n", "crm.rs": "mod agenda;\nmod gone;\n"}
        code, out = run(self.main_rs, areas, self.files)
        self.assertEqual(code, 1)
        self.assertIn("tests/vault is in no file", out)
        self.assertIn("`mod agenda;` is in 2 files", out)
        self.assertIn("lists `mod gone;`", out)


if __name__ == "__main__":
    unittest.main()
