# Official Sistema Nacional NFS-e XSD Schemas (v1.01)

- **Source:** Portal da Nota Fiscal de Serviço Eletrônica (`https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual`)
- **Archive:** `esquemas-xsd-v1.01-20260209.zip` (`https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual/esquemas-xsd-v1.01-20260209.zip`)
- **Downloaded:** `2026-12-22`
- **Licensing / Terms:** The Brazilian NFS-e schemas (`DPS_v1.01.xsd`, `NFSe_v1.01.xsd`, `pedRegEvento_v1.01.xsd`, `evento_v1.01.xsd`, `tiposComplexos_v1.01.xsd`, `tiposSimples_v1.01.xsd`, `tiposEventos_v1.01.xsd`, `CNC_v1.00.xsd`, `tiposCnc_v1.00.xsd`) carry no restrictive copyright header and are official public Brazilian federal technical specifications (Lei nº 9.610/1998, Art. 8º, IV). `xmldsig-core-schema.xsd` is governed by the permissive W3C Software License (`http://www.w3.org/Consortium/Legal/copyright-software-19980720`).

## SHA-256 Checksums

- `DPS_v1.01.xsd`: `fe45e5250a48e519aba89fc6a472863b8e602ed957778fb64692804933a00d0c`
- `NFSe_v1.01.xsd`: `af0bd2d8c50acba3d9c3f3f515426eca083b3f66e3211ce8dd48a7cf101818b8`
- `pedRegEvento_v1.01.xsd`: `e90b6816d29cca0bd5ed8f86ad98d3b7b0d8bbfc11a7583e6ff8f98170fd4009`
- `evento_v1.01.xsd`: `986d0a1c4d27454f712169849aa7c2380aaa4560bd9c920e0ff03ba6599ae28b`
- `tiposComplexos_v1.01.xsd`: `e8e09d525574cc224ca6d1f8d8eb0366043ab2a3aa8d0d234058e6244d60e371`
- `tiposSimples_v1.01.xsd`: `830ea116c34d7310699e34b214b7214a65f7e5d3b1f09aeaa702f7e3f4283b17`
- `tiposEventos_v1.01.xsd`: `1b32bea21089dc232d78b62d805e9c07382f440d4e0ea2cb3fb6b82ebde68c11`
- `CNC_v1.00.xsd`: `7032188bb6f137d52b16512583b739a361e6b1434c42cb539a29b8efa32f8321`
- `tiposCnc_v1.00.xsd`: `af606b7317824fa8fa7ad8e44bac2ad8530cd5d162ebcdec647205473c41d525`
- `xmldsig-core-schema.xsd`: `49848f732663aecb618d72ad6130c5c3240f0a10f3a1a8544b7d48a6c726046f`


## Known Upstream v1.01 Schema Quirk

Line 161 of `tiposSimples_v1.01.xsd` defines `TSSerieDPS` with `xs:pattern value="^0{0,4}\d{1,5}$"` (PCRE anchors accepted by .NET `XmlSchema`, but treated as literal `^`/`$` by strict W3C XSD 1.0 validators such as `libxml2`; Receita Federal fixed this in v1.02 to `[0-9]{1,4}|[0-8][0-9]{4}`). The committed file stays verbatim matching its SHA-256 above, and `tests/nfse_issuance/routing_and_xsd.rs` normalizes only that single pattern in memory via an `lxml.etree.Resolver`.
