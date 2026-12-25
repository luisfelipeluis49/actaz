"""Tests for nfse-sao-paulo-schemas.py. No test reaches the network."""
import http.client
import importlib.util
import io
import tempfile
import unittest
import urllib.error
import zipfile
from pathlib import Path
from unittest import mock

spec = importlib.util.spec_from_file_location("schemas", Path(__file__).with_name("nfse-sao-paulo-schemas.py"))
schemas = importlib.util.module_from_spec(spec)
spec.loader.exec_module(schemas)


def another_archive() -> bytes:
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as archive:
        archive.writestr("PedidoEnvioLoteRPS_v02.xsd", "<other/>")
    return data.getvalue()


class ExitCodes(unittest.TestCase):
    def run_with(self, answer) -> tuple[int, list[Path]]:
        """Runs the script against an opener that returns bytes or raises."""
        opener = mock.Mock()
        if isinstance(answer, bytes):
            opener.open.return_value = io.BytesIO(answer)
        else:
            opener.open.side_effect = answer
        with (
            tempfile.TemporaryDirectory() as folder,
            mock.patch.object(schemas.urllib.request, "build_opener", return_value=opener),
            mock.patch("sys.stderr", io.StringIO()),
        ):
            code = schemas.main(["script", folder])
            return code, list(Path(folder).iterdir())

    def test_a_site_without_an_archive_is_unavailable(self):
        refused = urllib.error.HTTPError(schemas.URL, 403, "Forbidden", http.client.HTTPMessage(), None)
        for answer in [refused, urllib.error.URLError("no route"), TimeoutError(), b"<html>blocked</html>", b""]:
            with self.subTest(answer=answer):
                self.assertEqual(self.run_with(answer), (schemas.UNAVAILABLE, []))

    def test_a_redirect_to_another_site_is_unavailable(self):
        handler = schemas.SameSiteOnly()
        with self.assertRaises(schemas.Unavailable):
            handler.redirect_request(None, None, 302, "Found", {}, "https://example.test/archive.zip")

    def test_another_archive_fails(self):
        with self.assertRaises(SystemExit) as failure:
            self.run_with(another_archive())
        self.assertIn("SHA-256", str(failure.exception))


if __name__ == "__main__":
    unittest.main()
