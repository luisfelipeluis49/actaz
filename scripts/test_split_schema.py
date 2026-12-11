"""Unit tests for scripts/migration/split_schema.py (python3 -m unittest discover scripts)."""
import importlib.util
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "split_schema", Path(__file__).resolve().parent / "migration" / "split_schema.py")
split = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(split)

CORE, CRM, LAW = (split.MIGRATIONS[i][0] for i in (2, 3, 5))
DUMP = """--
-- Name: firms; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.firms (id bigint);


--
-- Name: contacts contacts_firm_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.contacts
    ADD CONSTRAINT contacts_firm_id_fkey FOREIGN KEY (firm_id) REFERENCES public.firms(id);


--
-- PostgreSQL database dump complete
--
"""


def fk(table, ref):
    return f"ALTER TABLE ONLY public.{table}\n    ADD CONSTRAINT x FOREIGN KEY (a) REFERENCES public.{ref}(id);"


class PlaceTests(unittest.TestCase):
    def test_framework_table_is_skipped(self):
        body = "CREATE TABLE public.sessions (id text);"
        self.assertIsNone(split.place("TABLE", "sessions", body, {}))

    def test_fk_goes_to_the_later_migration(self):
        self.assertEqual(split.place("FK CONSTRAINT", "x", fk("contacts", "firms"), {}), CRM)
        self.assertEqual(split.place("FK CONSTRAINT", "x", fk("firms", "legal_cases"), {}), LAW)

    def test_table_goes_to_its_domain(self):
        self.assertEqual(split.place("TABLE", "firms", "CREATE TABLE public.firms ();", {}), CORE)

    def test_unknown_table_names_the_table_and_the_fix(self):
        with self.assertRaisesRegex(ValueError, r"'brand_new'.*DOMAINS"):
            split.place("TABLE", "brand_new", "CREATE TABLE public.brand_new ();", {})

    def test_unknown_fk_target_names_the_target(self):
        with self.assertRaisesRegex(ValueError, r"'ghost'.*DOMAINS"):
            split.place("FK CONSTRAINT", "x", fk("contacts", "ghost"), {})


class BlockTests(unittest.TestCase):
    def test_block_regex_cuts_a_dump_into_objects(self):
        blocks = [(m["kind"], m["name"]) for m in split.BLOCK.finditer(DUMP)]
        self.assertEqual(blocks, [("TABLE", "firms"), ("FK CONSTRAINT", "contacts contacts_firm_id_fkey")])

    def test_every_snapshot_table_has_a_domain(self):
        text = (Path(__file__).resolve().parents[1] / "docs/migration/contract/schema.sql").read_text()
        owners = split.seq_owners(text)
        for m in split.BLOCK.finditer(text):
            split.place(m["kind"], m["name"], m["body"], owners)


if __name__ == "__main__":
    unittest.main()
