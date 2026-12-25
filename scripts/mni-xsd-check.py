#!/usr/bin/env python3
"""Validate our MNI 2.2.2 petition against the official schema of the CNJ (#457, ADR 0079).

Usage:
    python3 -I scripts/mni-xsd-check.py <intercomunicacao-2.2.2.zip> [petition.xml]

Download the archive by hand, to a folder outside the repository, from the public page of the CNJ
https://www.cnj.jus.br/versao-2-2-2-07-07-2014/ (link to
https://www.cnj.jus.br/wp-content/uploads/2019/10/intercomunicacao-2.2.2.zip). The CNJ publishes it without a
licence, so it is never committed. The script makes no request and writes nothing. The archive must match the
SHA-256 seen on 2026-12-25; a difference means that the CNJ changed it, and then the layout has to be compared
again before the value here is updated.

Without a second argument it validates tests/fixtures/mni/entregar-manifestacao-2.2.2.xml. A Rust test in
`mni_contract.rs` proves that this file is exactly what the product sends. Needs lxml.
"""
import hashlib
import sys
import zipfile
from pathlib import Path

from lxml import etree

ARCHIVE_SHA256 = "929b39b92521d78dc16fb7abf19990063f3ad095c4f46305f6898321a6ea630a"
FIXTURE = Path(__file__).resolve().parent.parent / "tests/fixtures/mni/entregar-manifestacao-2.2.2.xml"
XSD = "{http://www.w3.org/2001/XMLSchema}"
SOAP = "{http://schemas.xmlsoap.org/soap/envelope/}"
SERVICE = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/"
TYPES = "http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2"
CORE_FILE = "intercomunicacao-2.2.2.xsd"
TYPES_FILE = "tipos-servico-intercomunicacao-2.2.2.xsd"

# The WSDL declares the operation element with this type; an XSD validator cannot read a WSDL.
OPERATION = f"""<schema xmlns="http://www.w3.org/2001/XMLSchema" xmlns:tip="{TYPES}" targetNamespace="{SERVICE}">
  <import namespace="{TYPES}" schemaLocation="{TYPES_FILE}"/>
  <element name="entregarManifestacaoProcessual" type="tip:tipoEntregarManifestacaoProcessual"/>
</schema>"""


class ArchiveOnly(etree.Resolver):
    """Answer every import from the archive. Anything else is an error, never a file or a request."""

    def __init__(self, files: dict[str, bytes]):
        super().__init__()
        self.files = files

    def resolve(self, url, public_id, context):
        name = url.rsplit("/", 1)[-1]
        if name not in self.files:
            raise SystemExit(f"FAIL the schema asks for an unknown file: {url}")
        return self.resolve_string(self.files[name], context, base_url=name)


def parser(files: dict[str, bytes]) -> etree.XMLParser:
    strict = etree.XMLParser(no_network=True, resolve_entities=False)
    strict.resolvers.add(ArchiveOnly(files))
    return strict


def read_archive(path: Path) -> dict[str, bytes]:
    found = hashlib.sha256(path.read_bytes()).hexdigest()
    if found != ARCHIVE_SHA256:
        raise SystemExit(f"FAIL {path.name}: SHA-256 {found}, expected {ARCHIVE_SHA256}")
    with zipfile.ZipFile(path) as archive:
        return {Path(name).name: archive.read(name) for name in archive.namelist() if name.endswith(".xsd")}


def without_foreign_element(core: bytes) -> bytes:
    """`tipoDocumento` asks for exactly one element of another namespace and never says which one. No example of
    the CNJ has it, so we do not invent it: only this one particle becomes optional, in memory."""
    root = etree.fromstring(core, parser({}))
    particles = root.findall(f"{XSD}complexType[@name='tipoDocumento']//{XSD}any")
    if len(particles) != 1:
        raise SystemExit(f"FAIL expected one open element in tipoDocumento, found {len(particles)}")
    particles[0].set("minOccurs", "0")
    return etree.tostring(root)


def errors_of(files: dict[str, bytes], request: bytes) -> list[str]:
    schema = etree.XMLSchema(etree.fromstring(OPERATION.encode(), parser(files), base_url="operation.xsd"))
    envelope = etree.fromstring(request, parser({}))
    body = envelope.find(f"{SOAP}Body")
    if body is None or len(body) != 1:
        raise SystemExit("FAIL the request is not a SOAP envelope with one operation")
    schema.validate(body[0])
    return [f"line {e.line}: {e.message}" for e in schema.error_log]


def main() -> None:
    if len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    files = read_archive(Path(sys.argv[1]))
    request = Path(sys.argv[2] if len(sys.argv) == 3 else FIXTURE).read_bytes()
    strict = errors_of(files, request)
    print(f"As published: {len(strict)} difference(s)")
    for line in strict:
        print(f"  {line[:300]}")
    relaxed = errors_of({**files, CORE_FILE: without_foreign_element(files[CORE_FILE])}, request)
    if relaxed:
        raise SystemExit("FAIL without the open element:\n  " + "\n  ".join(line[:300] for line in relaxed))
    print("OK without the open element of tipoDocumento: order, names, namespaces and types are the official ones")


if __name__ == "__main__":
    main()
