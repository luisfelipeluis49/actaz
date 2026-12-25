#!/usr/bin/env python3
"""Download the XML schemas of the São Paulo city NFS-e (layout v2) for a local check (#439).

Usage:
    python3 -I scripts/nfse-sao-paulo-schemas.py <new or empty folder outside the repository>
    SP_NFSE_SCHEMAS_DIR=<that folder> cargo test --test integration nfse_issuance::sao_paulo

The city publishes the schemas without a licence, so they are never committed. The script reads only the
public documentation site, never the web service. The archive and every file must match the SHA-256 seen
on 2026-12-22; a difference means that the city changed them, and then the layout has to be compared
again before the values here are updated. Python stdlib only.

Exit code 1: the files are not the expected ones. Exit code 3: the site did not answer with an archive, so
nothing is known about the files; CI then runs without this check.
"""
import hashlib
import http.client
import io
import sys
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

SITE = "notadomilhao.sf.prefeitura.sp.gov.br"
URL = f"https://{SITE}/schemas-reformatributaria-v02-9"
ARCHIVE_SHA256 = "4e699915cbec2c5ac4c507f7fd28106edf620a959481cf8f69e634cbc90752e6"
FILES = {
    "PedidoEnvioLoteRPS_v02.xsd": "a3317ef2e2a82b7a484b5c8681543f34fa7c9069e3866a408cc6b267fbd8699c",
    "PedidoConsultaNFe_v02.xsd": "8c8d783fa6cf6e12998a47ddb865cb2e9bf9df4e3d5d9d25be9aa7da94553f6a",
    "PedidoCancelamentoNFe_v02.xsd": "fb14e8efed486f01c32c15571c32d3191a35549089877df8763091741b442a53",
    "RetornoEnvioLoteRPS_v02.xsd": "6d34e9944281dce594d6c6be2be7e51ea8b277fe3109532b2a78bce455120d9e",
    "RetornoConsulta_v02.xsd": "886e7c24fee43bcec1d06a5de6e6d5eab07e047f7dad8859c72e54cc644a7d53",
    "RetornoCancelamentoNFe_v02.xsd": "9ce6abb433a5c3aa90abde1b32669acd9abb85f4a8f6bae2907dbb3824011421",
    "TiposNFe_v02.xsd": "2353253b59b666e1764f937baa050e94baa42ac3a83d16c4a50698daf5f5933a",
    "xmldsig-core-schema_v02.xsd": "a4d2873908765c0d856ba94f549524e70eefb0e2d1a7d28a691ab3a9b0a7f60c",
}
MAX_BYTES = 2 * 1024 * 1024
UNAVAILABLE = 3


class Unavailable(Exception):
    """The site gave no archive."""


class SameSiteOnly(urllib.request.HTTPRedirectHandler):
    """Follow a redirect only inside the documentation site."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        target = urllib.parse.urlsplit(newurl)
        if (target.scheme, target.hostname) != ("https", SITE):
            raise Unavailable(f"unexpected redirect to {newurl}")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def checked(name: str, data: bytes, expected: str) -> bytes:
    found = hashlib.sha256(data).hexdigest()
    if len(data) > MAX_BYTES or found != expected:
        raise SystemExit(f"FAIL {name}: SHA-256 {found}, expected {expected}")
    return data


def download() -> bytes:
    request = urllib.request.Request(URL, headers={"User-Agent": "schema-check"})
    opener = urllib.request.build_opener(SameSiteOnly)
    try:
        with opener.open(request, timeout=60) as reply:
            data = reply.read(MAX_BYTES + 1)
    except (OSError, http.client.HTTPException) as error:
        raise Unavailable(str(error)) from error
    if not data.startswith(b"PK"):
        raise Unavailable("the answer is not a ZIP archive")
    return checked("archive", data, ARCHIVE_SHA256)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__)
        return 2
    folder = Path(argv[1]).resolve()
    if folder.is_relative_to(Path(__file__).resolve().parent.parent):
        raise SystemExit("FAIL choose a folder outside the repository: the schemas are never committed")
    if folder.exists() and any(folder.iterdir()):
        raise SystemExit(f"FAIL {folder} is not empty")
    try:
        archive = zipfile.ZipFile(io.BytesIO(download()))
    except Unavailable as reason:
        print(f"UNAVAILABLE {SITE}: {reason}", file=sys.stderr)
        return UNAVAILABLE
    # Every file is checked before the first one is written, and only names listed above are used.
    schemas = {name: checked(name, archive.read(name), expected) for name, expected in FILES.items()}
    folder.mkdir(parents=True, exist_ok=True)
    for name, data in schemas.items():
        (folder / name).write_bytes(data)
    print(f"OK {len(schemas)} schemas in {folder}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
