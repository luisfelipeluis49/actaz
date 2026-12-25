# ADR 0086: NFS-e Issuance from ActaZ Invoices

- **Status:** Accepted
- **Date:** 2026-12-22
- **Issue:** [#439](https://github.com/luisfelipeluis49/actaz/issues/439); national tax rules and layout 1.02: [#459](https://github.com/luisfelipeluis49/actaz/issues/459) (2026-12-23); start date and one split for invoice and note: [#473](https://github.com/luisfelipeluis49/actaz/issues/473) (2026-12-23); São Paulo under the new taxes, with fixed ISS and services of an earlier month: #459 (2026-12-25)
- **Amends:** [ADR 0039 (Consolidated invoicing)](0039-consolidated-invoicing.md)
- **Related:** [ADR 0008 (Money integer cents)](0008-money-integer-cents.md), [ADR 0079 (Court filing automation — certificate custody)](0079-court-filing-automation.md), [#45](https://github.com/luisfelipeluis49/actaz/issues/45), [#436](https://github.com/luisfelipeluis49/actaz/issues/436), [#440](https://github.com/luisfelipeluis49/actaz/issues/440)

---

## Context

Today, ActaZ records only the number, issue date, and optional XML of an NFS-e (*Nota Fiscal de Serviços Eletrônica*) issued externally, and blocks mutating those fields once recorded ([ADR 0039](0039-consolidated-invoicing.md)). Brazilian law firms using ActaZ want to issue NFS-e directly from an emitted ActaZ invoice without re-typing invoice data into a government portal, while keeping strict legal safety, human approval, idempotency across network timeouts, and e-CNPJ A1 custody isolation.

Because Brazilian municipal tax-note infrastructure changed materially in 2025–2026 under the Consumption Tax Reform (*Reforma Tributária do Consumo* — LC 214/2025) and Simples Nacional resolutions, this ADR documents the verified regulatory and technical landscape for a Brazilian law firm as of **December 2026** before choosing the first provider.

---

## Regulatory & Technical Research (December 2026)

Every claim below cites its official source, URL, and access date (`2026-12-22`). Items that could not be verified directly against an official primary text or live endpoint (remembering ActaZ never calls tax authorities during development) are explicitly marked **Unverified**.

### 1. When Is the National System Required vs. a Municipal Web Service?

1. **Municipal obligation under LC 214/2025, Art. 62 (effective 2026-01-01):**
   - LC 214/2025 (enacted 2025-01-16) requires all Municipalities and the Federal District, from **1 January 2026**, to either (a) authorize taxpayers to issue the national-standard NFS-e directly via the **Emissor Público Nacional (Sefin Nacional)**, or (b) keep their own municipal issuing system while adapting its layout to the national IBS/CBS fields and sharing all generated documents with the **Ambiente de Dados Nacional (ADN)**.
   - *Sources:* Prefeitura de São Paulo, *Legislação Reforma Tributária* (`https://notadomilhao.sf.prefeitura.sp.gov.br/legislacao-reforma-tributaria/`, accessed 2026-12-22); LC 214/2025 (`https://www.planalto.gov.br/ccivil_03/leis/lcp/Lcp214.htm`, accessed 2026-12-22 — **Unverified verbatim**: `planalto.gov.br` closed connections from this environment; Art. 62 §1º obligation corroborated via `normas.leg.br` and municipal/federal portals).

2. **Simples Nacional law firms — mandatory Emissor Nacional nationwide (effective 2026-11-01):**
   - Law firms (*sociedade de advogados* and *sociedade unipessoal de advocacia*) cannot be MEI, so Resolução CGSN nº 169/2022 (MEI mandate since 2023-09-01) did not apply to them.
   - However, **Resolução CGSN nº 191/2026** (published 2026-08-04, amending Resolução CGSN nº 140/2018) made emission exclusively through the **Emissor Público Nacional** mandatory for **all ME and EPP opted into Simples Nacional** starting **1 November 2026**, regardless of whether the municipality operates its own system.
   - *Sources:* Portal da NFS-e (`https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/atualizacoes-e-implantacoes`, modified 2026-12-18, accessed 2026-12-22); Prefeitura de São Paulo (`https://notadomilhao.sf.prefeitura.sp.gov.br/categoria_prestador/pessoa-juridica/` and `https://notadomilhao.sf.prefeitura.sp.gov.br/categoria_prestador/simples-nacional/`, accessed 2026-12-22). **Unverified verbatim:** exact article numbering of Resolução CGSN nº 191/2026 in the DOU (`in.gov.br`) was confirmed through official summaries and municipal normative acts implementing it, not raw DOU HTML.

3. **Explicit Case — Municipality of São Paulo (IBGE `3550308`) in December 2026:**
   - Implemented locally by **IN SF/SUREM nº 13, de 4 de novembro de 2026**, amending **IN SF/SUREM nº 10/2011 (Art. 1º-A and Art. 10)**:
     - **MUST use Emissor Nacional (Sefin Nacional) — municipal emitter blocked:**
       - ME and EPP opted into **Simples Nacional** (including pending option or impediment under Res. CGSN 140/2018 Art. 12) — blocked in Nota Fiscal Paulistana since **2026-11-01**;
       - **Sociedades Uniprofissionais (SUP) opted into Simples Nacional** — blocked since **2026-11-01**;
       - **ME/EPP/SUP subsequently excluded from Simples Nacional** after migrating must remain on the Emissor Nacional (city notice of 2026-12-18; IN SF/SUREM nº 10/2011, Art. 1º, § 2º, as amended by IN SF/SUREM nº 13/2026);
       - **Autonomous lawyers / liberal professionals** exempt under Lei Municipal nº 14.864/2008 Art. 1º — blocked in Nota Fiscal Paulistana since **2026-08-01**.
     - **MUST use São Paulo's own municipal Web Service (Nota Fiscal Paulistana):**
       - Non-Simples **Lucro Presumido**, **Lucro Real**, and **non-Simples Sociedades Uniprofissionais (SUP)** established in São Paulo continue issuing via São Paulo's own municipal system (which shares documents to ADN).
     - Nota Fiscal Paulistana remains available to Simples Nacional taxpayers only for querying historical notes and retroactive issuance for taxable events up to 2026-10-31.
   - *Sources:* Prefeitura de São Paulo — *Pessoa Jurídica* (`https://notadomilhao.sf.prefeitura.sp.gov.br/categoria_prestador/pessoa-juridica/`, accessed 2026-12-22), *Simples Nacional* (`https://notadomilhao.sf.prefeitura.sp.gov.br/categoria_prestador/simples-nacional/`, accessed 2026-12-22), and *Atualizações e Implantações da Reforma Tributária* (`https://notadomilhao.sf.prefeitura.sp.gov.br/atualizacoes-e-implantacoes-reforma-tributaria/`, accessed 2026-12-22).

4. **General National Case (Rest of Brazil) in December 2026:**
   - **Simples Nacional law firms (Anexo IV):** MUST use **Sefin Nacional** in **every** Brazilian municipality as of 2026-11-01.
   - **Lucro Presumido / Lucro Real / non-Simples SUP law firms:**
     - If their municipality's convênio opted into the **Emissor Público Nacional** (discoverable via `GET /parametros_municipais/{codigoMunicipio}/convenio`), they issue through **Sefin Nacional**.
     - If their municipality kept an **Emissor Próprio + ADN** (such as São Paulo and several other state capitals/large municipalities), they issue through that municipality's own web service (e.g., Nota Fiscal Paulistana SOAP, ABRASF 2.04, Ginfes, ISSNet, etc.).
   - *Source:* Portal da NFS-e — *Manual dos Contribuintes: Guia para utilização das APIs do Emissor Público Nacional* (`https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual/manual-contribuintes-emissor-publico-api-snnfse-v1.0-20250317.pdf` and SP mirror v1.2 `https://notadomilhao.sf.prefeitura.sp.gov.br/wp-content/uploads/2026/08/manual-contribuintes-emissor-publico-api-sistema-nacional-nfs-e-v1-2-out2025.pdf`, accessed 2026-12-22).

---

### 2. Technical Requirements Comparison

| Dimension | Sistema Nacional NFS-e (Sefin Nacional API) | São Paulo Municipal Web Service (Nota Fiscal Paulistana) |
| --- | --- | --- |
| **Protocol & Endpoints** | REST + JSON wrapping GZip+Base64 XML. **Produção Restrita:** `https://sefin.producaorestrita.nfse.gov.br/API/SefinNacional`. **Produção v1.01 (NT004+NT007):** `https://sefin.nfse.gov.br/SefinNacional`. **Produção v1.02 (NT009):** `https://sefin.nfse.gov.br/v2`. | SOAP 1.2 Document/Literal wrapped. Sync WSDL: `https://nfews.prefeitura.sp.gov.br/lotenfe.asmx?WSDL` (v1 & v2). Async WSDL: `https://nfews.prefeitura.sp.gov.br/lotenfeasync.asmx?WSDL`. Legacy `nfe.prefeitura.sp.gov.br/ws/lotenfe.asmx` does not accept v2. |
| **Transport Auth** | HTTPS with **mTLS** using ICP-Brasil e-CNPJ (or e-CPF / electronic power of attorney registered at RFB). | TLS 1.2 with **mTLS** using ICP-Brasil e-CNPJ A1/A3/A4 matching `CPFCNPJRemetente`. |
| **Certificate Rules** | X.509 v3, non-CA (`BasicConstraints.ca = false`), `KeyUsage` Digital Signature, ICP-Brasil SAN OtherName OID `2.16.76.1.3.3` (CNPJ) or `2.16.76.1.3.1` (CPF). ActaZ checks certificate shape, private-key-to-SPKI match, owner tax ID, and validity dates; the tax authority verifies the ICP-Brasil trust chain and revocation (CRL/OCSP). | X.509 v3, ICP-Brasil A1/A3/A4, `KeyUsage` Digital Signature (type A, never type S), containing issuer CNPJ; `EndCertOnly` in XMLDSig. |
| **XML Signature** | Enveloped XMLDSig on `<infDPS Id="DPS...">` (and `<infPedReg Id="PRE...">` for events), no namespace prefix (`<Signature xmlns="...">`, avoiding `E1228`), Transforms `enveloped-signature` + `c14n-20010315`, `KeyInfo`/`X509Data` EndCertOnly. Uses RSA-SHA256 / SHA-256 (**Unverified** against live Sefin Nacional whether `rsa-sha1` is still accepted alongside `rsa-sha256`). | Enveloped XMLDSig (`c14n-20010315`, **RSA-SHA1**, **SHA-1**) on outer request message PLUS per-RPS custom RSA-SHA1 signature over fixed-width ASCII string (`Assinatura` / `AssinaturaCancelamento`: 8-digit CCM + 12-digit NFe). |
| **Registration** | Active CNPJ, municipal enrollment (`IM` when required by municipality), active municipal convênio or mandatory Simples Nacional status; initial setup on Portal Nacional (`nfse.gov.br`). | Active **CCM** (*Cadastro de Contribuintes Mobiliários*), valid SP municipal service code linked to CCM, and emission authorization enabled in Nota Fiscal Paulistana. |
| **Key Law-Firm Fields** | `cLocEmi` / `cLocPrestacao` (7-digit IBGE), `opSimpNac` (`1`=Não Optante, `3`=ME/EPP), `regApTribSN` (`1`/`2`/`3` when SN), `regEspTrib` (`0`=Nenhum, `6`=Sociedade de Profissionais — forbids `pAliq` (`E0604`) and ISS retention (`E0588`)), `cTribNac` (`171401` Advocacia), optional `cNBS` (9 digits), `cTribMun`, `vServ`, `tribISSQN`, `tpRetISSQN`, `tribFed` (IRRF/PIS/COFINS/CSLL), `totTrib`. | 8-digit CCM, SP 4–5 digit municipal service code, RPS series/number, `TributacaoRPS`, `CodigoServico`, `ValorServicos` (v1) / v2 RTC fields (`vAjusteBC`, IBS/CBS groups per Manual v3.4.2). |
| **Test Environment** | Dedicated official sandbox (**Produção Restrita** `sefin.producaorestrita.nfse.gov.br`, `tpAmb = 2`) with zero legal validity. | **No separate sandbox.** Uses `TesteEnvioLoteRPS` / `TesteEnvioLoteRpsAsync` against production endpoint (validates without issuing). |
| **Idempotency** | Deterministic 45-char `infDPS/@Id`: `"DPS" + IBGE(7) + tipoInsc(1) + CNPJ(14) + serie(5) + nDPS(15)`. After a timeout, `GET /dps/{id}` recovers `chaveAcesso` and `GET /nfse/{chaveAcesso}` fetches the authorized XML. | Deterministic `(SerieRPS, NumeroRPS)` queried via `ConsultaNFe` with `ChaveRPS`. |
| **Cancellation & Replacement** | Signed event `pedRegEvento` with `e101101` (`POST /nfse/{chaveAcesso}/eventos`): `cMotivo` ∈ `{1: Erro na Emissão, 2: Serviço não Prestado, 9: Outros}` + `xMotivo` (15–255 chars). Deadline is parameterized per municipality (`E0822`; default system cap 730 days if unset; expired deadline requires Fiscal Analysis request `e101103`). Replacement uses a new DPS with `<subst>` generating event `e105102`. | `CancelamentoNFe` SOAP call with `ChaveNFe` + RSA-SHA1 `AssinaturaCancelamento` (up to 50 notes/batch); municipal statutory deadline and unpaid-ISS restrictions apply. |
| **Printable PDF (DANFSe)** | **API suspended on 2026-08-03** (`adn.nfse.gov.br/danfse` deactivated per **NT 008 v1.03.01, 2026-12-15, §1**). ERPs must render DANFSe locally per NT 008, including mandatory `"NFS-e SEM VALIDADE JURÍDICA"` banner when `tpAmb = 2`. | No PDF returned by SOAP API; ERP renders from XML or links to municipal verification page. |

*Sources (all accessed 2026-12-22):*
- Portal da NFS-e, *APIs — Produção e Produção Restrita*: `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/apis-prod-restrita-e-producao` (modified 2026-12-18).
- Portal da NFS-e, *Documentação Atual (Produção)*: `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual` (modified 2026-12-18).
- Portal da NFS-e, *Esquemas XSD v1.01* (`esquemas-xsd-v1.01-20260209.zip`) and *v1.02* (`esquemas-xsd-v1.02-20261208.zip`): `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual/esquemas-xsd-v1.01-20260209.zip` and `.../esquemas-xsd-v1.02-20261208.zip`.
- Portal da NFS-e, *Anexo I (DPS/NFS-e v1.01)*, *Anexo II (Eventos v1.01)*, *Anexo B (NBS2/Lista Nacional v1.01)*: `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual/`.
- SE/CGNFS-e, *Nota Técnica nº 007 — Reforma Tributária / PIS, COFINS, CSLL e IBS/CBS, v1.0 (2026-02-07)*: `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/rtc/nt-007-se-cgnfse-v1-0.pdf/@@download/file` (accessed 2026-12-22) — governs withheld federal contributions (`<vRetCSLL>` holds the summed withheld PIS/COFINS/CSLL when paired with `<piscofins><CST>00</CST><tpRetPisCofins>3</tpRetPisCofins></piscofins>`; `<vPis>`/`<vCofins>` are strictly own-tax debits and must never carry withheld taxes). Per official `Anexo I v1.01` (`LEIAUTE DPS_NFS-e` R313–R321, `RN DPS_NFS-e` R517–R530), `tribFed` (`0-1`), `piscofins` (`0-1`), and own-tax `vBCPisCofins`/`pAliqPis`/`pAliqCofins`/`vPis`/`vCofins` (`0-1`) are schema-optional and every validation rule (`E0677`, `E0686`, `E0692`, `E0694`, `E0696`) is conditional (`"Se ... for informado"`).
- SE/CGNFS-e, *Anexo I v1.01 (`RN DPS_NFS-e` R538–R542)* — governs `<totTrib>` (mandatory `1-1` choice): **E0712** (*"Se a situação do emitente da DPS perante o Simples Nacional na data de competência informada for ME/EPP, o choice indTotTrib nunca poderá ser informado."*), **E0713** (*"Se a situação do emitente da DPS perante o Simples Nacional na data de competência informada for Não Optante, indTotTrib e pTotTribSN nunca poderá ser informado."*). Because `indTotTrib=0` ("not informed") is permitted only for MEI (which law firms cannot be), the first version sent `<pTotTrib>` with `0.00%`. Since #459 the firm enters the percentages; see "National provider: layout 1.02 and tax rules".
- SE/CGNFS-e, *Nota Técnica nº 009 — Layout v1.02 / IBS-CBS (2026)*: `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual` (accessed 2026-12-22) — together with `Anexo I` rules `E0959` (`cClassTrib` prefix matches `CST`) and `E0903` (government purchases require `tpEnteGov`/`tpOper`).
- SE/CGNFS-e, *Nota Técnica nº 008 — Especificações Técnicas do DANFSe, v1.03.01 (2026-12-15)*: `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/rtc/nt-008-se-cgnfse-danfse-20261215-v-1-03-01.pdf`.
- Portal da NFS-e, *Manual dos Contribuintes — API ADN v1.1 (2026-11-03)*: `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica/documentacao-atual/manual-contribuintes-api-adn-snnfse-v1-1-20261103.pdf`.
- Prefeitura de São Paulo, *Manual de Utilização Web Service NFS-e, Versão 3.4.2 (2026-12-18)*: `https://notadomilhao.sf.prefeitura.sp.gov.br/manuais-reforma-tributaria/` (`https://notadomilhao.sf.prefeitura.sp.gov.br/wp-content/uploads/2026/12/NFe_Web_Service-1.pdf`).

### 3. Explicitly Unverified Items (Require Live Homologation or Legal Review)

1. **XMLDSig digest acceptance in live Sefin Nacional:** Official portal guidance and ITI/ICP-Brasil profiles specify RSA-SHA256 (`http://www.w3.org/2001/04/xmldsig-more#rsa-sha256` + `http://www.w3.org/2001/04/xmlenc#sha256`), whereas `xmldsig-core-schema.xsd` leaves `Algorithm` as `xs:anyURI`. Whether live Sefin Nacional Produção Restrita / Produção accepts only `rsa-sha256` or also `rsa-sha1` is **Unverified** until a firm performs a real homologation test outside automated CI.
2. **Layout 1.01 vs 1.02:** settled by #459: ActaZ uses 1.02 only. What is still open is listed under "National provider: layout 1.02 and tax rules".
3. **Exact per-municipality cancellation window:** windows vary per municipality (`E0822`). Fixed ISS together with Simples Nacional is refused since #459 (`E0175`).
4. **Live Swagger JSON contract details of Sefin Nacional (`POST /nfse`, `GET /dps/{id}`, `POST /nfse/{chaveAcesso}/eventos`):** Because ActaZ agents never contact tax authority hosts (`sefin.*.nfse.gov.br`), field casing (`chaveAcesso`, `nfseXmlGZipB64`, `dpsXmlGZipB64`, `pedidoRegistroEventoXmlGZipB64`, `erros`) is verified from the official manuals and public Swagger mirrors, and exact live HTTP status codes for every rejection edge case remain **Unverified** until firm-operated homologation testing.
5. **Alphanumeric CNPJ encoding inside real ICP-Brasil certificates:** ActaZ accepts both legacy numeric and alphanumeric CNPJs (12 uppercase ASCII alphanumeric + 2 modulo-11 check digits per ADR 0042 / Receita Federal manual) when decoding ICP-Brasil SAN OtherName OID `2.16.76.1.3.3`, but the exact ASN.1 string encoding used by Brazilian CAs in production alphanumeric e-CNPJ certificates is **Unverified** until real alphanumeric certificates are issued and observed.

---

## Decision

### 1. Agnostic Multi-Provider Architecture & Per-Firm Routing

ActaZ serves law firms across all Brazilian municipalities and tax regimes. No municipality, IBGE code, municipal registration (IM/CCM), tax regime, service code, or tax rate is hardcoded as a default in application code; every value is configured per firm in `firm_nfse_settings`.

A single pure routing function (`src/services/nfse/routing.rs::resolve_provider`) selects the provider from the firm's own settings (`municipality_ibge`, `op_simp_nac`, `municipality_convenio`, `legal_form`, and prior Simples migration status):
- **Simples Nacional ME/EPP (`op_simp_nac = 3`) in any municipality:** routes to **`SefinNacionalProvider`** (mandatory nationwide since 2026-11-01 under Resolução CGSN nº 191/2026, including São Paulo under IN SF/SUREM nº 13/2026).
- **Non-Simples firm (`op_simp_nac = 1`) in São Paulo (`3550308`):** São Paulo is decided **before** the convênio setting, because the city signed the national convênio and still issues for everyone who did not migrate. A firm that was in Simples Nacional on or after 2026-11-01 (`formerly_simples_migrated`) stays on **`SefinNacionalProvider`**; every other one routes to **`SaoPauloNfseProvider`** (Nota Fiscal Paulistana SOAP Web Service, Manual v3.4.2).
- **Non-Simples firm (`op_simp_nac = 1`) in another municipality whose convênio uses the Emissor Nacional:** routes to **`SefinNacionalProvider`**.
- **Autonomous lawyer PF (`legal_form = autonomo_pf`) or any other city/regime without an implemented provider (or unknown municipal convênio):** returns an explicit `Unsupported` result with a plain pt-BR explanation and keeps ADR 0039 manual NFS-e recording. ActaZ **never** silently routes a firm to the wrong tax authority.

### 2. Initial Providers: `SefinNacionalProvider` (PR 2) and `SaoPauloNfseProvider` (PR 3)

Both initial providers sit behind the same provider-agnostic `NfseProvider` trait (`src/services/nfse/provider.rs`), which explicitly models:
- **Test-mode capability (`TestModeCapability`):** `Sandbox` (Sefin Nacional Produção Restrita issues test notes with `tpAmb = 2`) vs. `ValidateOnly` (São Paulo `TesteEnvioLoteRPS` validates the payload without creating a note, which the UI states explicitly so no user confuses a dry-run validation with an issued note).
- **Provider-specific deterministic identifiers and XML builders:** 45-char `DPS...` + Enveloped XMLDSig RSA-SHA256 for Sefin Nacional; deterministic `ChaveRPS` + outer XMLDSig RSA-SHA1 + per-RPS RSA-SHA1 signature for São Paulo.
- **Timeout recovery & cancellation:** `GET /dps/{id}` + `e101101` for Sefin Nacional; `ConsultaNFe` by `ChaveRPS` + `CancelamentoNFe` for São Paulo.

**Rollout order:**
1. **PR 2 (`feat/439-nfse`):** Provider-agnostic core, per-firm routing, firm e-CNPJ A1 custody, `SefinNacionalProvider` (covering Simples Nacional nationwide — including São Paulo — and Emissor Nacional municipalities), UI, and official XSD validation tests using São Paulo (`3550308`) fixtures.
2. **PR 3 (`feat/439-nfse-sao-paulo`, stacked on PR 2):** `SaoPauloNfseProvider` behind the same `NfseProvider` trait for non-Simples Lucro Presumido / Lucro Real / non-Simples SUP firms in São Paulo city, following Manual Web Service v3.4.2 (`TesteEnvioLoteRPS`, `EnvioLoteRPS`, `ConsultaNFe`, `CancelamentoNFe`).

**Provider boundary.** The shared issuance code never names a tax authority. Everything that differs between authorities is a method of `NfseProvider` without a default body (`src/services/nfse/contract.rs`): settings and emission checks, preview lines, document id, wording of each state, meaning of a refusal code, proof that a note is ours, and the printable document. A new city adds its provider, one arm in the routing and one in the two lookups of `src/services/nfse/mod.rs`; it does not touch the state machine.

### São Paulo provider (layout v2)

Page numbers refer to the manual v3.4.2 of 2026-12-18. The provider was built from the public manual, schemas, examples and FAQ, and tested only against ActaZ's own fixtures on the same machine.

- **Test mode is separated by type.** `TesteEnvioLoteRPS` runs on the production address, so a wrong operation name would create a real note. `Homologacao` opens a `TestChannel`, whose only method validates a lot. The methods that issue, look up and cancel exist only on `RealChannel`, which `Homologacao` never opens. Each of them also needs a `ReleasePermit`, lookups too, and it exists only when `NFSE_PRODUCTION_RELEASED` is on or the address is this same machine (tests).
- **Lot of one RPS.** ActaZ sends `EnvioLoteRPS` with one RPS and `transacao = true`, the same message that the test operation validates, so what was tested is what is sent.
- **Look up before sending.** The city can answer a resent RPS by cancelling the earlier note and issuing another (alert 217, p. 96). ActaZ therefore looks the RPS up first and sends only when the city says that no note exists (1106). After sending, the note is fetched and must have the number from the reply.
- **What counts as a refusal.** Only codes read in the manual's tables (pp. 86-94) that mean "nothing was created". Codes 215, 216, 217, 218, 338, 372, 373, 1110 and every unknown code are unclear and go to `incerta`. An empty success to a lookup is unclear too, never "not found".
- **Proof that the note is ours.** RPS key, provider, client, amount, status and the RPS date of the stored request. The date is compared because the same client often has the same monthly fee, and another system may use the same series. Dates and amounts are compared as values, not as text: `2027-03-05T00:00:00` and `1000.0` are the stored day and amount. One value that differs makes it another note (`CONFLITO_NOTA`), even beside values that are missing. When nothing differs but the client, the amount, the RPS date or the issue date is absent or unreadable, the note is unclear (`NOTA_LOCALIZADA`), never "another note", because an administrator could then confirm "not ours" and issue a second one. The amount is `ValorFinalCobrado`. Without it, `ValorServicos` can confirm the fee but not contradict it, because it may be the value without CBS and IBS.
- **The stored note.** It is cut out of the reply byte by byte. Namespaces declared on an outer element are added to its start tag, so it means the same alone.
- **A test reply that names a note.** The test operation never creates a note, but its reply has the shape of the real one, with an optional `ChaveNFeRPS` (pp. 60-61). The manual does not say whether the key can appear. If it does, ActaZ shows the number and asks for a check on the portal (`TESTE_COM_NOTA`) instead of "no note was created". That notice stays on the invoice beside newer attempts. A test reply that refuses the lot and still names a note is unclear (`NOTA_LOCALIZADA`).
- **Cancellation.** A cancellation counts only when the note itself has status `C`. The layout has no field for the reason, which stays in ActaZ.
- **Document id.** `RPS` + CCM (12) + series (5) + number (12). Lookups and cancellations read the CCM from it, never from settings that may have changed.
- **SHA-1** exists only in `src/services/nfse/sao_paulo/sha1_signer.rs`, because the city accepts nothing else. The shared certificate module offers RSA-SHA256 and takes other algorithms from the caller.
- **Only the new taxes (2026-12-25).** A service month or an issue date before the start date (`RULES_START`, see "The start date" below) is refused, as in the national provider. The firm's own PIS and COFINS end with the old rules, so those settings and their two columns are gone; the two mandatory fields go as zero.
- **Amounts.** The request carries the agreed fee as `ValorFinalCobrado`, "all taxes included" (p. 38), never as `ValorInicialCobrado` (refusals 272 and 640), and no amount of ISS, CBS or IBS: the city calculates them from the rate, `cClassTrib` and the client. The split that ActaZ shows and records comes from the same code, tables and confirmed reduction as the national note, so one invoice has one split. `split_author()` in `contract.rs` says who divides the fee. For São Paulo the screen calls the split an estimate, and the total of the note is always the fee.
- **Withheld taxes.** From the start date only CSLL (1%) and IRRF are withheld. CSLL alone goes in `ValorCSLL` with `RetencaoPisCofins = 8`, "only CSLL withheld" (p. 23); without it both fields are 0. An invoice that withheld PIS, COFINS and CSLL as one amount is refused. IRRF goes in `ValorIR`.
- **Public bodies.** `tpOper`, `gRefNFSe` and `tpEnteGov` have the meanings and the questions of the national note, and the reducer is the shared one. An unknown answer about the client is refused, because it changes CBS and IBS.
- **Client data.** The city asks for a personal-use answer for every client and an address for every CNPJ (refusals 317 and 318, p. 89). Both are kept beside the client's CPF/CNPJ in `finance_contact_documents`; the address is encrypted, rotated, merged, erased and exported with it.
- **Fixed-ISS partnerships.** Such a firm is taxed in São Paulo and pays its ISS by a guide of its own (taxpayer manual v6.4, item 3.5, pp. 36-37), so the RPS has `TributacaoRPS` `T`, `ISSRetido` false, never a partial exemption (refusal 1614), and CST 200 / 200052 as for other firms. No document gives `AliquotaServicos`: the field is mandatory, refusal 225 asks for 2% to 5%, and alert 208 says that the city uses its own rate. ActaZ therefore asks the city in test mode, first with `0.00`. After a refusal 225 the preview offers `0.05`. A test answered with alert 208 teaches nothing, because the city did not use the form. The form that a test accepted is kept with its date in `firm_nfse_settings` (`fixed_iss_form`, `fixed_iss_form_accepted_at`), and a real note needs it (`fixed_iss.rs`). The answer counts only when the signed lot has the CNPJ, the registration and the service code of the settings at that moment; a change of one of them clears it, and so does a later 225 for the accepted form. An accepted test proves the form only. The ISS of the note must be zero, and only a real note shows it (see "Another ISS on the note").
- **The day of the service.** The RPS carries the day of the service (Decreto municipal 53.151/2012, art. 90 §2). In the month of the invoice it is today, unless a person types an earlier day. For an earlier month a person must type it: inside that month, never in the future, and never proposed by ActaZ, because an invoice knows only the month. It is part of the signed request, so a resend keeps it. The ISS rate and the 30% reduction have no history: a note of an earlier month uses those of today, and the preview says so. `RULES_START` follows this day, together with the month of the invoice.
- **The term.** An RPS becomes a note until the 10th day after its date, counted from the next day and not moved by a holiday (art. 92 and §2). When the client withholds the ISS, the term also ends on the 5th of the next month (§1). The decree fines a late one and does not forbid it. How the web service answers a late day was not checked. The fine is 20% of the ISS due, with a minimum for each document (art. 134, XII, "a"), or one fixed amount in the month when there is no ISS to collect ("b"). Both amounts are R$ 80,87 in the consolidated text read on 2026-12-25 and change every year (§1), so the screen names none. The preview shows the last day and the fine only when the term is over, and the request is refused when the person did not see that notice. Sending a stored request again is the exception: its day cannot change, the city may already have the note, and the resend is the only safe way to finish it, so no notice is shown. `TODO(legal)`: letter "b" for a fixed-ISS firm is ActaZ's reading; no official text names the case.
- **Another ISS on the note.** `nfse_documents.announced_iss_cents` keeps the ISS that ActaZ calculated (zero with fixed ISS), and `note_iss_cents` the `ValorISS` of the note. If they differ, the invoice shows both while the note is valid: the note counts, the invoice does not change, and the accountant decides what to pay and whether to contest. It is never a conflict and blocks nothing.
- **Refused, with a message in Portuguese:**
  - *A real note of a fixed-ISS partnership* without an accepted test, and *an invoice of a month that has not started* (refusal 313).
  - *A taxation other than "taxed in the city"*, and a year without rates in the table.
- **Schemas.** The city publishes its XSD files without a licence, so they are not in the repository. `scripts/nfse-sao-paulo-schemas.py` downloads them and checks their SHA-256; the tests validate the request messages against them when `SP_NFSE_SCHEMAS_DIR` is set (last run 2026-12-25; the city's files had not changed). CI downloads them once for each version of the script and keeps them in its cache. Files with another checksum fail the job. When the city's site does not answer with the archive, the job warns and runs without this check.

**The ISS base is open (`TODO(legal)`).** ActaZ keeps CBS and IBS out of the ISS base in every city. The city calculates the ISS of the note by itself, and its published texts do not settle how it will do so:

| Source | ISS base | ISS for a fee of R$ 1.000,00 at 5% |
| --- | --- | --- |
| ActaZ, as in the national note (30% reduction) | the service value without CBS and IBS, R$ 934,73 | R$ 46,74 |
| Taxpayer manual v6.4 (pp. 90-92) and the official example of 2026 | the whole fee; "the calculation will be different from 2027" | R$ 50,00 |
| City notice of 2026-11-04 | a formula with CBS and IBS inside the base | about R$ 53,68, if the base is the fee plus 7.35% of CBS and IBS |

The notice is known only from other sites. Its [official address](https://notadomilhao.sf.prefeitura.sp.gov.br/noticias/novas-formulas-para-a-determinacao-das-bases-de-calculo-na-nfs-e-a-partir-de-01-01-27/) answered 404 on 2026-12-25, and no replacement or withdrawal was found. ActaZ therefore implements neither formula. The preview shows its own ISS, the ISS on the whole fee, and a warning when the invoice withheld ISS. The printed note shows the values that the city returned. A different ISS, CBS or IBS in the reply is never treated as "another note". Secondary sources: [CTB](https://comitetributariobrasileiro.org/blog/iss-ibs-cbs-base-calculo-nfse-sao-paulo-2027), [Atvi](https://atvi.com.br/blog/calculo-da-nfs-e-paulista/), [TaxUp](https://taxup.com.br/iss-sao-paulo-ibs-cbs-base-de-calculo-2027/).

**Sources (accessed 2026-12-25):** [web service manual v3.4.2 and taxpayer manual v6.4](https://notadomilhao.sf.prefeitura.sp.gov.br/) of the city; [Decreto municipal 53.151/2012, consolidated](https://legislacao.prefeitura.sp.gov.br/leis/decreto-53151-de-17-de-maio-de-2012/consolidado).

**Not proven until a firm uses the real service** (the steps are in [the first test](../nfse-first-test.md)): which rate the city accepts for a fixed ISS and whether it then sets the ISS to zero, the SOAP version (the manual names 1.2 but is not consistent), the wrapper name of the test operation (`TesteEnvioLoteRPSRequest`), whether an unknown RPS is answered with 1106 or with an empty success (ActaZ would then stop at `incerta` before sending), whether the city returns the series exactly as sent, whether `ValorCSLL` 0 passes rule 644, which kinds of purchase refusals 297 and 298 mean (ActaZ asks for the earlier note in kinds 2 and 3, as the national rules do), from which day the city applies the new taxes after the start moved to 2027-03-01, and whether real issuing already accepts layout v2 (p. 18 names only the test service; the FAQ and alert 1651 point to both).

### National provider: layout 1.02 and tax rules (#459)

Checked on 2026-12-23 against the official files listed at the end of this section. Rule codes (`E....`) are those of Anexo I v1.02.

**Two decisions of the owner (2026-12-23).** The fee that a firm agrees with its client already includes CBS and IBS: the client pays exactly the agreed fee, and the note splits it. ActaZ issues national notes only under the rules of 2027, because it does not ship before; rules that existed only for 2026 are not in the code.

**One layout.** ActaZ sends every national note in layout 1.02 to `https://sefin.nfse.gov.br/v2`. The release schedule names that address for releases 1 to 3 of NT 009 (production since 2026-12-08). The event codes are the same as in 1.01. Restricted production has one address. No note was ever issued with ActaZ, so 1.01 was removed. An alphanumeric CNPJ is allowed, and access keys can hold letters.

**The start date: 2027-03-01.** LC 214/2025 (art. 544) set 2027-01-01. On 2026-12-21 the Supreme Court approved an agreement (ADIs 8053 and 8071): CBS and the new IBS rates start on **2027-03-01**, and the rules of 2026-12-31, with PIS and COFINS, stay until 2027-02-28. The decision is in force. A minister asked for a vote of the full court, which has no date yet, so the day can move again. It stands in one place, `RULES_START` in `src/services/nfse/tax_start.rs`. The note, the invoice and the texts on screen read it there, and a test moves it and checks that they follow. ActaZ does not have the rules of January and February 2027.

**What each regime can do**

| Regime | Service or issue date before the start date | From the start date |
| --- | --- | --- |
| Outside Simples Nacional | **refused**: issue the note in the system used until then and record it by hand | issued, for service months whose rates are in the table (2027) |
| Simples Nacional | **refused**, the same | **refused**: the published schema has no `cAtvSN` and no `regApIBSCBSSN`; they come with release 4 of NT 009 |

The dates are inputs of the rules, in São Paulo time. The gate stops new requests only; a stored signed request can be resent. São Paulo follows the same date and table, except that Simples Nacional never goes there.

**Splitting the fee** (`fee_split.rs`). CBS and IBS are stated outside `vServ`: from 2027 `vTotNF = vLiq + vCBS + vIBSTot` (`E1555`). ActaZ therefore looks for the `vServ` for which `vServ + vCBS + vIBSTot` is the fee of the invoice, before withheld taxes and without reimbursed expenses.

- ISS = `vServ` x the rate of the city. The base of CBS and IBS is `vServ` less ISS (`E1530`; LC 214/2025, art. 12 §2 V). With fixed ISS the note has no ISS amount (`E1307`), so nothing is taken off.
- Rounding follows the official calculator (its ADR003 and version 1.7.2): half to even, an effective rate has 4 decimals, each amount is rounded once to the cent, and the state and city parts of IBS are rounded apart and then added.
- Example: fee R$ 1,000.00, ISS 5%, 30% reduction. `vServ` 934.73, ISS 46.74, base 887.99, CBS 7.28% = 64.65, IBS 0.035% + 0.035% = 0.31 + 0.31, total 1,000.00.
- **The missing cent.** For some amounts no `vServ` gives the fee to the cent: one cent more of service can add a second cent of tax. No field of the layout is meant for that cent. By arithmetic a conditional discount (`vDescCond`) could close many of these gaps, because it stays in the base (LC 214/2025, art. 12 §1 III and §3), but it would declare a condition that does not exist. An unconditional one (`vDescIncond`) only moves `vServ`. ActaZ takes the largest `vServ` whose total is **not above** the fee, and the preview shows the difference. It is one cent almost always and never more than two cents in the test, which compares every amount up to R$ 200.00 and larger ones up to R$ 900,000.00, at seven ISS rates and with and without the reduction.
- **Where the values are.** `nfse_documents.service_gross_cents` and the human confirmation keep the agreed fee. `vServ` exists only in the signed request, so a note that comes back is compared with that request, and a document without it is never adopted.
- **After issuing.** The national system calculates ISS with the city's own rate. `nfse_documents.note_total_cents` keeps `vServ + vCBS + vIBSTot` of the reply (not `vTotNF`, which is net of withheld taxes), and `announced_total_cents` the total that the preview showed. If they differ, the note stays, because it exists, and the invoice page shows its total while the note is valid. A missing cent that the preview announced is no difference. The invoice never changes.

**Rates** (`tax_rates.rs`). One table by year of the service month. A year that is not in it refuses the note, so 2028 needs a new entry with its law.

| Year | CBS | IBS state + city | Reducer for public bodies | Source |
| --- | --- | --- | --- | --- |
| 2027 | 10.4% (10.5% less 0.1 point) | 0.05% + 0.05% | 39.7% | Senate Resolution 61/2026, art. 1 and 2; LC 214/2025, art. 344 and 347 |

**Outside Simples Nacional**

- **ISS rate.** Needed for the split, from 0.01% to 5% (`E1300`; LC 116/2003, art. 8 II). The firm types it once, in "Configuração de ISS" (`firms.iss_rate_bps`, administrators only), for the invoice and the note. A higher rate is refused when it is saved, and without a rate the note is refused. Fixed ISS needs no rate. `pAliq` itself is never sent, because with an active convênio the national system uses the rate of the city (`E0617`, `E0619`, `E0621`, `E0628`). The preview shows the rate, the amount and its base.
- **30% reduction.** LC 214/2025 art. 127 (CST 200, `cClassTrib` 200052) needs an administrator who confirms the five requirements of the article; ActaZ stores who and when. A note goes out only with 000/000001, or with 200/200052 and that confirmation. Other stored codes can be saved again but not issued. `cIndOp` 100301 is proposed and can be changed.
- **PIS and COFINS** end the day before the start date (ADCT, art. 126 II, with the agreement above), so no note carries them, the firm's own or withheld. What is left of the 4.65% withholding is CSLL at 1% (LC 214/2025, art. 509), which the invoice withholds too (ADR 0039).
- **CSLL alone on the note.** `piscofins` has CST `00` and `tpRetPisCofins` 8 (NT 007), and the amount goes in `vRetCSLL`, IRRF in `vRetIRRF`. `vLiq` subtracts both.
- **Invoices with other contributions.** An invoice that keeps the old single amount of PIS, COFINS and CSLL, or was issued before the start date without them, has no national note. The message says why.
- **Public bodies.** A client with a CNPJ must have an answer: not a public body, union, state, federal district or city. State-owned companies are not a public body for the note; a company of the Union has its own answer, because it withholds IRRF and CSLL as a federal body does (#479, ADR [0039](0039-consolidated-invoicing.md)). An unknown answer refuses the note (`E0903`), whatever the invoice says; a CPF is never asked. The note of a public body carries `tpEnteGov` and asks for `tpOper` (1 proposed; 2 and 3 need the key of the earlier note, `E0903` to `E0906`). The kind belongs to one note and is not kept on the client. In the split the reducer lowers the rates, the buyer's government gets the whole IBS, and the Union also CBS (LC 214/2025, art. 372, 472 and 473).
- **Another CPF or CNPJ.** The address, the personal use and the public-body answer belong to the number they were given for. Saving another number clears them. In a merge of two contacts with the same number, the one that stays receives only the answers it does not have. With another number it keeps its own and gets none; the note asks for what is missing. The answers about a company of the Union and about the CSLL agreement also belong to the public-body answer, and go with it.
- **Client's address.** Required when the place of the operation is at the client (`E0239`, `E0243`), and when ISS is withheld (`E0241`).
- **Approximate taxes (Lei 12.741/2012).** Federal, state and city percentages with source and date. A missing value refuses the note; `0.00` is not filled in.
- **ISS of the invoice.** The invoice and the note calculate it with the same split (`fee_rules.rs`), so the withheld amounts agree. The note is refused if its ISS is not the one of the invoice.
- **ISS rate of the invoice.** `invoices.iss_rate_bps` keeps the rate used when the invoice was issued with ISS withheld. It must be the rate of the settings; otherwise the note is refused, and the message names both and says where to correct them. With 5% withheld and 2% in the city, a split at 5% would end at R$ 1,002.06 for a fee of R$ 1,000.00. A later change of the firm's rate does not block an invoice that agrees with the settings. An invoice from before the rate was kept is compared by its amount only.
- **Withheld amount typed by hand (#485).** The note has a field for each tax, and a typed amount does not say which tax it is. The preview and the issue refuse the invoice with one sentence, for every provider and also in test mode. A typed zero is refused too, because it may replace taxes that ActaZ would have calculated. When it replaces the IRRF, the preview does not show an IRRF of zero (`irrf_calculated`). The person issues the note at the portal and records it.
- **Late cancellation (`E0822`).** The message explains the fiscal analysis (`e101103`) and the request at the city. ActaZ does not send `e101103`.

**Simples Nacional.** The firm already answers how it will pay IBS and CBS from 2027 (`reg_ap_ibscbs_sn`: 1 inside the DAS, 2 CBS inside and IBS outside, 3 both outside). There is no default. The answer is stored and not used yet. When release 4 is published, 1 adds nothing to `vServ`, 2 has the IBS inside the fee and 3 has both, always with the total equal to the fee. Fixed ISS with Simples is refused (`E0175`; LC 123/2006 art. 18 §22-A allows it for accounting offices only).

What is known for release 4: `cAtvSN` is 14 (services of Anexo IV). When CBS and IBS are paid outside the DAS, the note has CST 200 / 200052, as for the other firms that meet the requirements. Inside the DAS there is no 30% reduction; 000 / 000001 is the likely pair and has to be validated against release 4.

**The warning.** Beside every field where a person types an agreed fee (fee agreement and fee event of a case, billing of a case, item of an invoice draft, proposal, hourly rate) a button explains that CBS and IBS are inside. Its example for R$ 1,000.00 is calculated on the server with the firm's own answers. Without them, in Simples, and beside a percentage or an amount that depends on the result, the text has no number. Amounts that the court sets (sucumbência) are no price and have no button.

**Unverified**

- The paths under `/v2` are those of the contributor manual v1.0; no public document lists them for `/v2`.
- How the national system rounds `vISSQN`. The rules give the formula only; ActaZ rounds half to even like the other amounts.
- The reducer on IBS. The Senate Resolution speaks of the CBS rates, while the layout and the official calculator apply it to IBS too. ActaZ follows the last two (`TODO(legal)`). The exceptions of art. 472, sole paragraph (bought in person and without tender) have no field in the note.
- The official calculator has no data for 2027 yet, so the example was not compared with its result.
- Whether the competence or the issue date decides the rules of 2027. ActaZ requires both.
- The text of the Supreme Court decision. Its site refused the request (403); the content comes from the two pages below.
- Whether the start date will hold, because the full court has not voted.
- The final form of the Simples fields of release 4. On 2026-12-23 the schedule still called it "in development", and the schemas of production and restricted production were the same files, without those fields.
- No official table of approximate tax percentages was found, so the firm gives the source.

**Sources (accessed 2026-12-23).** Under `https://www.gov.br/nfse/pt-br/biblioteca/documentacao-tecnica`:

- `/documentacao-atual/esquemas-xsd-v1.02-20261208.zip`, `/documentacao-atual/anexo-i-sefin-adn-dps-nfse-snnfse-v1-02-20261210.xlsx`, `/documentacao-atual/anexo-ii-sefin-adn-pedregevt-evt-snnfse-v1.02-20261208.xlsx`
- `/rtc/nt-009-se-cgnfse-v1-02.pdf`, `/rtc/anexovi-leiautesrn_rtc_ibscbs-v1-04-02-nt009.xlsx`, `/rtc/anexovii-indop_ibscbs_v1-03-00-nt009.xlsx`, `/rtc/anexo_viii-tabela-correlacao-v01-02-00-20261026.xlsx`
- `/documentacao-atual/manual-contribuintes-emissor-publico-api-snnfse-v1.0-20250317.pdf`, `/atualizacoes-e-implantacoes/cronograma-das-releases-da-nota-tecnica-009`, `/apis-prod-restrita-e-producao`
- Official calculator of Receita Federal: `https://github.com/ReceitaFederal/calculadora-rtc-regime-regular` at commit `0d4b073da96db8d015e50736d1552bbc7623224e` (`docs/adr/ADR003-estrategia-de-precisao-numerica.md`, `CHANGELOG`)
- Start date: [AGU, 2026-12-21](https://www.gov.br/agu/pt-br/comunicacao/noticias/ministro-toffoli-homologa-acordo-e-adia-inicio-da-reforma-tributaria-1) and [Agência Brasil, 2026-12](https://agenciabrasil.ebc.com.br/justica/noticia/2026-12/dino-pede-destaque-e-stf-levara-reforma-tributaria-ao-plenario-fisico)
- Laws: ADCT art. 126, LC 214/2025 (art. 12, 127, 344, 347, 372, 472, 473, 509), LC 123/2006 (art. 18 §22-A), Lei 12.741/2012 and Decreto 8.264/2014 at `planalto.gov.br`; Senate Resolution 61/2026 at `https://legis.senado.leg.br/norma/44612226/publicacao/44616287`

### 3. Shared Certificate Module (`src/services/certificates/`, PR 1)

Because court filing (#436) and NFS-e (#439) share ICP-Brasil A1 certificate operations, ActaZ introduces a pure-Rust shared module `src/services/certificates/` (no OpenSSL; Cranelift-compatible; sharing `SecretBytes` / `SecretKey32` / volatile wiping with `src/services/court_filing/credentials/crypto.rs`):
- Open PKCS#12 (`.pfx`/`.p12`) in a single pass with our own budgeted decoder (`pfx_decode.rs` + `pfx_pbe.rs`, replacing `p12-keystore::Pkcs12Archive::from_pkcs12` in production so no bag is decrypted twice and inner bags cannot bypass limits):
  - **Pre-queue size cap & backpressure:** checks the 64 KiB file cap before waiting, bounds waiting callers (`MAX_PFX_WAITERS = 64`, returning `Busy` when full), and moves an owned 1-at-a-time per-process semaphore permit into `spawn_blocking` so cancelling a caller request never releases the permit while CPU work is still running (synchronous `open_sync` is private to the module).
  - **Strict allowlist & single cumulative KDF budget:** accepts only `Data` / `EncryptedData` in `AuthenticatedSafe` and only `keyBag`, `pkcs8ShroudedKeyBag`, X.509 `certBag`, and zero-cost `crlBag` in `SafeContents` (refusing `secretBag`, nested `safeContentsBag`, and unknown OIDs at top level and inside decrypted `EncryptedData`); allows only PBES2+PBKDF2 and legacy ICP-Brasil PKCS#12 PBES1 (refusing `scrypt` and other algorithms); charges every derivation (MAC, outer `EncryptedData`, and inner `pkcs8ShroudedKeyBag`) before it runs against a single cumulative budget (300,000 iterations per derivation, 600,000 total per file). A derivation is charged once for each hash output it needs: three passes for PBES1 with 3DES, two for PBES1 with RC2 and for PBKDF2-SHA1 with a 32-byte key.
  - **Files that are refused with their own message (#455):** a file without a MAC, a file with more than one private key, and PBES2 with 3DES. The text tells the user how to export the certificate again. After the MAC has proved the password, content that does not decrypt is reported as a damaged file, not as a wrong password.
  - **BER (#455):** each layer of the file is rewritten from BER to DER in one bounded step (`pfx_ber.rs`: 64 KiB, 16 levels, 8,192 elements, output never longer than the input) before the DER parser reads it. The MAC is checked over the original bytes.
  - **Key/chain/shape verification:** matches the RSA private key's SPKI against the leaf certificate's SPKI (among several certificates for the key, one valid now comes first, then the one that expires last), orders `chain_der` by `issuer -> subject` (`intermediate(s) -> root`), also by authority and subject key identifier when both certificates carry them, while omitting unrelated certificates, checks X.509 v3 end-entity shape (`BasicConstraints.ca = false`, `KeyUsage::DigitalSignature`), validity dates, and ICP-Brasil SAN OtherName CPF (`2.16.76.1.3.1`) / numeric or alphanumeric CNPJ (`2.16.76.1.3.3`); returns typed errors carrying only kind/position (never passwords, XML text, or Ids).
  - **Scope of check:** ActaZ validates shape, key match, owner tax ID, and validity dates — it does **not** verify the ICP-Brasil CA signature chain or CRL/OCSP revocation, which are verified by the receiving tax authority or court portal.
  - **Zeroization limits:** ActaZ volatile-wipes its own key buffers (`SecretBytes`, `SecretKey32`, `rsa::PrivateKey` via `ZeroizeOnDrop`, and exact-sized PEM scratch buffers in `mtls.rs`), whereas upstream decode buffers and the HTTP client copy inside `reqwest::Identity` / `rustls` are not wiped.
- Build a `reqwest::Identity` for mutual TLS compatible with `laravel-rust`'s `reqwest 0.13` (`rustls-no-provider` + `aws-lc-rs` crypto provider, [ADR 0093](0093-aws-lc-rs.md)), encoding ActaZ's intermediate PEM buffers into preallocated exact-sized `SecretBytes` volatile-wiped on drop (while upstream decode buffers and `reqwest::Identity` / `rustls` are not wiped).
- Produce Enveloped XMLDSig (`c14n-20010315` + `enveloped-signature`, canonicalizing `<SignedInfo>` in its full ancestor namespace and `xml:*` scope, matching only unnamespaced `Id`/`ID`/`id` attributes while refusing conflicting `xml:id` values, refusing whole-document signing when processing instructions appear outside the root element, checking `<Reference URI>` so a sibling `<Signature>` does not block root signing while refusing duplicate root signing across `URI=""` and `#rootId`, RSA-SHA256, with other algorithms supplied by the caller, as `src/services/nfse/sao_paulo/` does for the SHA-1 that São Paulo requires, `EndCertOnly`, no namespace prefix) and detached PKCS#7/CMS signatures (`SignedData`, SHA-256) over arbitrary bytes for court filing.

### 4. Firm e-CNPJ A1 Custody (Separate from Lawyer Personal Credentials)

- The firm's own **e-CNPJ A1** certificate is stored in dedicated tables **`firm_certificates`** and **`firm_certificate_usage_logs`** — strictly separated from `filing_credentials` (which holds individual lawyers' personal e-CPF certificates under ADR 0079).
- Applies the same binding custody rules as ADR 0079 §4:
  - Firm-level opt-in disabled by default (`firms.nfse_cert_custody_enabled`, dated administrator confirmation);
  - Administrator-only upload, validated on upload as a valid, non-expired e-CNPJ A1 matching the firm's CNPJ when configured;
  - Per-certificate AES-256-GCM envelope encryption with fresh 256-bit DEK and AAD binding `(firm_id, firm_certificate_id, purpose)`, wrapped with domain-separated KEK derived from `APP_KEY`;
  - Covered by `sealed:rotate-keys`, instant purge on revocation (`actaz.erasure = 'on'`), write-only handling (never logged, flashed, or returned to the browser), and append-only `firm_certificate_usage_logs` (with member-removal pseudonymization).

### 5. Safe Issuance State Machine, Idempotency & Human-in-the-Loop

- **Off by default, test first:** NFS-e issuance is disabled by default per firm (`firm_nfse_settings.enabled = false`, `environment = 'homologacao'`). Switching to `producao` requires an explicit, dated administrator confirmation.
- **Human-only after preview:** Only an authorized human with `finance.manage` may issue an NFS-e from an emitted (`status = 'emitida'`) invoice after reviewing a tax-field preview (gross fees excluding reimbursable expenses, service code, regime, ISS fixed/retention status, IRRF, CSLL, customer CPF/CNPJ). Never automatic; never exposed to `src/services/agents/`.
- **Deterministic DPS identifier & state machine (`nfse_documents`):**
  - Each invoice receives a deterministic, firm-scoped sequential `(dps_series, dps_number)` and 45-char `dps_id` (`DPS` + 7-digit IBGE + `2` + 14-digit firm CNPJ + 5-digit series + 15-digit number), unique per `(firm_id, dps_id)`.
  - Allowed states: `preparada`, `enviando`, `autorizada`, `rejeitada`, `incerta`, `nao_localizada`, `cancelando`, `cancelada`, `validada_teste`, `encerrada_conflito`, `descartada`, `encerrada_sem_nota`, `encerrada_nota_manual`.
  - The active uniqueness index is scoped per `(firm_id, invoice_id, environment)` across `('preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada', 'cancelando')`, so test-environment (`homologacao`) notes never block a production note and never write to `invoices.nsfe_*`. It leaves out attempts that a late note opened again (`reopened_late`, see below).
  - **Lock order invariant:** `firms`, then `invoices`, then `firm_nfse_settings`, then `nfse_documents`. Invoice cancellation locks `firms` exclusively, and every insert that references `firms` (a new document, an activity log entry) needs a key-share lock on it. A transaction that will insert such a row therefore takes that key-share lock first (`src/services/nfse/issuance_locks.rs`); one that only updates the invoice and the document starts at `invoices`. Atomic claims under `SELECT ... FOR UPDATE` bind the human confirmation snapshot (`environment`, `settings_revision`, invoice tax amounts, and SHA-256 `taker_digest` over taker name + CPF/CNPJ) and enforce optimistic `revision` checks on every state transition. Key rotation and the removal of a member take `firm_certificates` before `nfse_documents`. A claim that names another certificate on its document needs a key-share lock there, and never waits for it, because nothing locks a certificate `FOR UPDATE`.
  - Stale in-flight recovery: `enviando` rows older than 120s auto-promote to `incerta` for provider lookup; stale `preparada` rows refresh their stored `dps_id`, issuer, encrypted taker document, and amount in the resume transaction before signing. If a `producao` `autorizada` row fell back without syncing `invoices.nsfe_*` (`invoice_out_of_sync = true`), lookup repairs the invoice mirror locally from the stored XML with zero network calls.
  - On network timeout, ambiguous transport error, non-business HTTP 4xx (401/403/408/409/429), or a **duplicate-identifier rejection** (e.g. Sefin `E0014` or São Paulo duplicate RPS), the document transitions to **`incerta`** — re-issuing with a new number is blocked; the only permitted remote action is **consulting the provider by `dps_id`** using the document's own `provider`, `environment`, and `issuer_cnpj`:
    - If the provider returns an authorized note, ActaZ verifies its XML matches `dps_id`, `issuer_cnpj`, taker CPF/CNPJ, and exact `vServ` cents before adopting (`autorizada`); a mismatch keeps `incerta` with `CONFLITO_NOTA` while still storing the returned XML and access key encrypted so no authorized response is discarded. Only an administrator may close a `CONFLITO_NOTA` attempt into terminal state `encerrada_conflito` (`POST .../nfse/conflito` with a 15–255 char audit reason) before configuring a dedicated DPS series and issuing a new note.
    - `nao_localizada` means that the **latest** lookup clearly found nothing. It can be looked up again: a note that is found is adopted as from `incerta`, and an answer that is not clear puts the document back in `incerta`. A known conflict stays a conflict when a later lookup finds nothing.
    - If the provider returns `404 NotFound` on `/dps/{id}` (or not found in `ConsultaNFe`), the attempt moves to **`nao_localizada`** (still active in guards and unique index). The human may resend the **exact stored signed XML** (`(dps_series, dps_number, dps_id)`) only while provider, environment, and issuer CNPJ are unchanged; if the first POST succeeded late, the duplicate response returns to `incerta` + lookup.
    - If the lookup itself times out, the document stays `incerta`.
    - **A note that was seen.** The authority can show that a note exists without ActaZ being able to read, choose or fetch it: São Paulo answers "issued, nº N" and the lookup does not confirm it, alert 217, any answer to the lot that names a note without a clear "issued", a note without a readable date; the national system answers `E0014`, or gives an access key without its document. The document is then `incerta` with `NOTA_LOCALIZADA` and the number when there is one. No later "not found", timeout or unclear answer takes this back.
    - **A refused resend** settles nothing about the first request: the document is `incerta` with `REENVIO_RECUSADO`, keeps the authority's reason through later lookups, and gets no new number. Only the refusal of a first request ends in `rejeitada`.
  - Cancellation moves `autorizada -> cancelando` before calling the provider; a lost cancellation response stays in `cancelando` and may be reconciled via `GET /nfse/{chave}/eventos` only after the 120 s window (`Cancelled` with a verified cancellation event + matching `<chNFSe>` -> `cancelada`; `NotFound` keeps `cancelando` because it never proves that the cancellation failed). The lookup accepts the four events of the official schema that end a note: `e101101`, `e105102` (substitution), `e105104` (granted after tax analysis) and `e305101` (ex officio). The answer to our own request accepts only `e101101`. A 2xx answer without a recognised list of events is unclear, never "not found". The window counts from the last request that was sent (`last_request_at`), so a lookup does not restart it. Only an explicit refusal returned by the authority reverts `cancelando -> autorizada`.
  - A **new** DPS/RPS number is allocated **only** after an explicit, non-duplicate business rejection of the first request (`rejeitada`), a validate-only dry run (`validada_teste`), an admin-closed identity conflict (`encerrada_conflito`), an attempt of which nothing was ever sent (`descartada`), or a confirmed cancellation (`cancelada`) that was not a substitution.
  - `taker_document_encrypted`, DPS XML, authorized NFS-e XML, and cancellation event XML/reasons are stored encrypted (`Encrypted<String>`, rotated by `sealed:rotate-keys`), and the printable DANFSe is parsed directly from the stored authorized XML. Rejections are mapped to plain pt-BR messages with actionable fix guidance.

```mermaid
stateDiagram-v2
    [*] --> preparada : claim_emission_slot (FOR UPDATE)
    preparada --> preparada : stale (>120s) refresh & resume same dps_number
    preparada --> enviando : store signed XML
    enviando --> autorizada : 200 + XML identity verified
    enviando --> validada_teste : ValidateOnly dry-run OK
    enviando --> rejeitada : first request refused, explicit business 4xx (not E0014)
    enviando --> incerta : resend refused (REENVIO_RECUSADO) / note seen (NOTA_LOCALIZADA)
    preparada --> descartada : stale (>120s), discarded by whoever may issue
    enviando --> incerta : timeout / 5xx / 401-429 / E0014 / stale >120s / lookup before sending unclear
    incerta --> descartada : nothing was ever sent, closed by an admin (reason 15..255)
    incerta --> autorizada : query Found + XML identity verified
    incerta --> incerta : query timeout / NOTA_LOCALIZADA / CONFLITO_NOTA (XML stored)
    incerta --> encerrada_nota_manual : admin registers the note that was seen
    incerta --> encerrada_conflito : admin closes CONFLITO_NOTA (reason 15..255)
    incerta --> nao_localizada : query 404 on /dps, no note seen before
    nao_localizada --> enviando : human resends exact stored signed XML
    nao_localizada --> nao_localizada : query finds nothing again
    nao_localizada --> autorizada : query Found + XML identity verified
    nao_localizada --> incerta : query unclear / NOTA_LOCALIZADA / CONFLITO_NOTA
    nao_localizada --> encerrada_sem_nota : admin closes (portal checked, reason 15..255)
    nao_localizada --> descartada : nothing was ever sent, closed by an admin
    autorizada --> cancelando : begin_cancellation
    cancelando --> cancelada : cancel OK or verified cancellation event found (>120s)
    cancelando --> cancelando : event query finds nothing, is unclear or times out (>120s)
    cancelando --> autorizada : explicit authority rejection of cancel
    rejeitada --> [*] : new dps_id allowed
    validada_teste --> [*] : new dps_id allowed
    encerrada_conflito --> [*] : new dps_id allowed (use exclusive series)
    cancelada --> [*] : reissue allowed (history preserved), except after a substitution
    descartada --> [*] : new dps_id allowed
    encerrada_sem_nota --> [*] : no new dps_id in Produção
    encerrada_nota_manual --> [*] : no new dps_id, the note is on the invoice
    descartada --> autorizada : late note, nothing else on the invoice
    encerrada_sem_nota --> autorizada : late note, nothing else on the invoice
    descartada --> incerta : late note beside another one, or invoice cancelled
    encerrada_sem_nota --> incerta : late note beside another one, or invoice cancelled
```

### Ways out of an unfinished attempt (#459)

Two things must never happen: a second note for one invoice, and an invoice cancelled in ActaZ while a valid note may exist. Every way out below checks the state again under a lock, is scoped to the firm and the invoice, and writes an activity log entry in the same transaction. In `homologacao` nothing here restricts a new test note, and closing one needs only the administrator and the reason: there is no valid note to look for.

| Way out | Who | Needs | New note by ActaZ | Manual registration | Cancel the invoice |
| --- | --- | --- | --- | --- | --- |
| Discard a stale `preparada` -> `descartada` | whoever may issue | 120 s without progress; nothing was sent | yes, new number | yes | yes |
| Close an attempt of which nothing was ever sent (`incerta` or `nao_localizada` with `nothing_sent`) -> `descartada` | administrator | reason; not a known conflict | yes, new number | yes | yes |
| Close `nao_localizada` -> `encerrada_sem_nota` | administrator | reason; confirmation that the portal shows no valid note; a clear "not found" at least 120 s after the last request | **no** | yes | yes |
| Close a conflict -> `encerrada_conflito` | administrator | reason; confirmation that the found note is not valid for this invoice; readable XML that does not match, or our own late note beside another attempt or note | yes, exclusive series; **no** after a late note | yes | yes |
| Register a note that was seen (`incerta`, `NOTA_LOCALIZADA`) -> `encerrada_nota_manual` | administrator | number and date read on the portal; the same number as the authority gave, if it gave one | **no** | this is it | yes, afterwards |
| Close a **test** note that was seen -> `encerrada_sem_nota` | administrator | reason; `homologacao` only, because a test note is never registered on the invoice | yes, another test | does not apply | yes |
| Note cancelled by substitution (`e105102`) -> `cancelada`, marked `NOTA_SUBSTITUIDA` | found by the lookup | a valid substitute note exists | **no** | yes: the substitute note | only after the substitute note is registered |
| Any other unclear `incerta` (also after a refused resend), `enviando`, `cancelando` | nobody | a request may have reached the authority | no | no | no |

A refused resend leaves this last row when a later lookup finds nothing: it is then closed like any `nao_localizada`.

**A note that comes late.** The answer to a lookup, or to a sending given up for lost, can bring a note after the attempt was closed. It is always stored and the attempt is opened again, in the state that the document and the invoice have at that moment, read under the locks (`issuance_found.rs`, `issuance_found_place.rs`):

| When the note comes back | The attempt becomes | What ends it |
| --- | --- | --- |
| Nothing else on the invoice, or the same note registered by hand | `autorizada`, with the number on the invoice | the usual cancellation |
| The invoice was cancelled meanwhile | `incerta` with `CONFLITO_NOTA`, XML and number stored | the next lookup adopts it as `autorizada`; the NFS-e is then cancelled from ActaZ |
| Another attempt is open or authorised, or another note is registered | `incerta` with `CONFLITO_NOTA`, beside the other one | an administrator checks both on the portal and closes the late one; ActaZ then issues no other note for the invoice |
| The note does not match, or was only seen | `incerta` with `CONFLITO_NOTA` or `NOTA_LOCALIZADA` | the ways out above |
| The document already holds another settled note | unchanged; the person gets an error, and the activity log keeps number and access key of the other note | the portal |


- **Why no new note after closing `nao_localizada`.** Resending the stored request is safe, because it carries the same number and the authority recognises it. A new number is not. The resend is offered until the attempt is closed; after that the firm issues on the portal and registers the note.
- **What closing `nao_localizada` rests on.** The authority said twice, once by lookup and once on the portal, that no note exists. The second check is a person's word. The invoice can then be cancelled, and the dialog repeats the warning.
- **`reopened_late`** marks an attempt that a late note opened again as `incerta`. Only such a row may stand beside the active attempt of the same invoice, so the unique index leaves it out. This does not open a way to a second note: claim, preview and lookup take the reopened attempt first, and nothing is sent for the invoice until it is explained. The mark stays when an administrator closes such a conflict, and it then forbids a new note, even if the other attempt ends without one: ActaZ may hold a note that matches the invoice. This also covers a late note that does not match, which is stricter than needed.
- **One spelling of a number.** Zeros in front do not make another note (`00321` is `321`). A note that was seen is recorded as the authority writes it, so the note itself can still be adopted when it comes.
- **Opening again clears the closing.** The administrator's reason for the closing is removed with it; the activity log keeps who closed the attempt and when, and from which state it was opened again.
- **`nothing_sent`** is true only when ActaZ knows that no emission request of the document ever left. It is cleared in the update that sets `enviando`, so an interruption reads as "may have been sent", and it is restored only when the provider reports that it stopped before sending (`NfseTransportError::NotSent`; São Paulo looks the RPS up first). A resend never sets it. It is cleared for good when a note is seen (`NOTA_LOCALIZADA`; in a lookup also an unknown status, two valid notes, or another RPS, which may only be another format of ours), because closing the attempt could then lead to a second note.
- **`not_found_confirmed_at`** is the evidence for closing `nao_localizada`. Sending again or any unclear lookup clears it, and so does every new lookup before its request leaves: closing is refused until the answer is there. The 120 s are measured before the lookup leaves, not when its answer is stored.
- **Issue date.** The date comes from `dhProc`, or from a valid `dhEmi` when `dhProc` is missing or unreadable. When the XML has neither, an administrator types the date seen on the portal, from the day before the document was created until today. A typed date is refused when the XML has a different readable one.
- **Reasons** can contain personal data. They use the encrypted column of the cancellation reason, which `sealed:rotate-keys` and contact erasure already cover, and are part of the contact's LGPD export.

### Production release switch

Real notes are off for every firm until the follow-ups in issue #459 are done. `NFSE_PRODUCTION_RELEASED` (`src/services/nfse/mod.rs`) is a constant, so only a reviewed change turns it on. While it is `false`, the settings page refuses `producao`, the issue request refuses a firm already in `producao` before a number is reserved, and both `SefinNacionalProvider` and `SaoPauloNfseProvider` refuse to create or cancel a production note before they connect. `homologacao` works as described in this ADR.

### 6. Amendment to ADR 0039 (Recording, Production Mirror & Cancellation Coordination)

This ADR amends [ADR 0039](0039-consolidated-invoicing.md) in three narrow ways:
1. **Production-only synchronization to `invoices`:** `homologacao` notes are tagged **"SEM VALOR FISCAL"** everywhere (UI and PDF) and **never** touch `invoices.nsfe_*`. For `producao` notes, while manual `PATCH /erp/financeiro/faturamento/{id}/nsfe` remains write-once (and refuses if a manual note or active production automated NFS-e exists — symmetrically, automated preview and claim refuse if `invoices.nsfe_*` is already occupied), ActaZ's issuance service mirrors the authorized `nsfe_number`, `nsfe_issued_on`, and encrypted `nsfe_xml_encrypted` into `invoices` atomically when a `producao` row in `nfse_documents` transitions to `autorizada` (inside `actaz.invoice_nsfe_write = 'on'`).
2. **Guarded cancel-then-reissue mirror replacement:** `nfse_documents` is the immutable history table; `invoices.nsfe_*` mirrors only the current valid production note. The `guard_invoice()` trigger allows clearing `invoices.nsfe_*` ONLY inside `actaz.invoice_nsfe_replace = 'on'` when a confirmed `cancelada` production row exists in `nfse_documents` for that invoice and old note number and no `autorizada` production row remains with that number — enabling safe cancel-then-reissue while keeping manual ADR 0039 records strictly write-once.
3. **Invoice + NFS-e cancellation alignment (no silent drift):**
   - An emitted invoice with a `producao` NFS-e in `preparada`, `enviando`, `incerta`, `nao_localizada`, or `cancelando` **cannot be cancelled** until it is resolved by a lookup or by one of the ways out in §5.
   - An emitted invoice with an **`autorizada`** `producao` NFS-e **cannot be cancelled independently** in ActaZ without first cancelling the NFS-e at the tax authority (via `e101101` with `cMotivo` + `xMotivo`, 15–255 chars) — or, if the municipal cancellation deadline has expired (`E0822`), recording the administrative fiscal-analysis/substitution workflow explicitly so accounting and fiscal records never drift silently.
   - Once the NFS-e reaches `cancelada`, cancelling the ActaZ invoice proceeds under ADR 0039's existing guards (no active settlements, cancelling linked receivables, releasing time/expense reservations).
   - The invoicing UI explains the municipal deadline rule, valid statutory reasons (`Erro na Emissão`, `Serviço não Prestado`, `Outros`), and replacement (`Substituição`) before cancellation.

### 7. Printable Document (DANFSe)

Because the official ADN DANFSe PDF API was suspended on **2026-08-03** (NT 008 v1.03.01, §1), ActaZ builds the printable DANFSe via `crate::services::nfse::danfse::build_danfse_pdf_document(...)` and renders it through ActaZ's shared PDF service (`src/services/pdf`, [ADR 0088](0088-pdf-engine.md), `Inject<dyn PdfRenderer>`, called outside any database transaction). All markup uses `&'static str` with dynamic values escaped via `Html::text`, respecting engine 0.8.7's layout limits (fixed tables, no `<thead>`, no `nowrap`). Because engine 0.8.7 draws text and tables only, the DANFSe prints the official national public verification URL (`ConsultaPublica/?tpc=1&chave=...`) in place of a QR code, alongside the mandatory `"NFS-e SEM VALIDADE JURÍDICA"` banner in homologation, cancellation watermark when cancelled, issuer, taker, service description, taxes, totals, and Lei 12.741/2012 notice.

### 8. Official XSD Validation in Tests

The official Sefin Nacional v1.02 XSD files (`DPS_v1.02.xsd`, `NFSe_v1.02.xsd`, `pedRegEvento_v1.02.xsd` and the type files they include) contain no restrictive copyright header and represent public Brazilian federal technical specifications (Lei 9.610/1998 Art. 8º IV), while `xmldsig-core-schema.xsd` is explicitly licensed under the permissive **W3C Software License**. Therefore, committing the official v1.02 XSD bundle under `tests/fixtures/nfse/xsd/1.02/` (with a provenance `README.md` citing exact `gov.br/nfse` URLs and SHA-256 hashes) is permitted and enables deterministic offline XSD schema validation of every generated DPS and cancellation event XML in CI.

---

## Consequences

- **Positive:** Both São Paulo routes (Simples Nacional via Sefin Nacional in PR 2; non-Simples Lucro Presumido / Lucro Real / SUP via Nota Fiscal Paulistana in PR 3) and all Simples Nacional / Emissor Nacional firms nationwide share one agnostic `NfseProvider` architecture, custody vault, preview workflow, and timeout-safe state machine.
- **Positive:** Sharing `src/services/certificates/` eliminates duplicated PFX/mTLS/signing code between NFS-e (#439) and court filing (#436) while keeping personal e-CPF and firm e-CNPJ custody tables strictly isolated.
- **Trade-off:** Non-Simples firms in other `emissor_proprio` municipalities outside São Paulo receive a clear pt-BR explanation and keep ADR 0039's manual NFS-e recording until their municipal provider is added behind `NfseProvider`; they are never silently routed to Sefin Nacional.
- **Legal review:** The answers used by #459 come from the AI legal review ([#81](https://github.com/luisfelipeluis49/actaz/issues/81)) and were checked against the official documents. Where they differ, the official document was followed. What nobody has confirmed stays refused or is listed as unverified above.
