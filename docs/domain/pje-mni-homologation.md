# PJe MNI 2.2.2 Per-Court Homologation Checklist

> [!CAUTION]
> **Do not switch on any court before #457 is done.**

- **Issue:** [#436](https://github.com/luisfelipeluis49/actaz/issues/436), [#457](https://github.com/luisfelipeluis49/actaz/issues/457)
- **Related:** [ADR 0079](../adr/0079-court-filing-automation.md), [Spike 0211](../spikes/0211-court-filing-automation.md), `src/services/court_filing/mni_endpoints.rs`
- **Default state:** **OFF for every court.** Every entry in `PJE_MNI_ENDPOINTS` starts with `verified = false, homologated = false`, and `PJE_MNI_ENABLED` defaults to `false`.

---

## 1. Hard Pre-Conditions (Before Any Court May Be Enabled)

1. **A1 certificate module wired:** `IcpBrasilA1CertificateProvider` in `src/services/court_filing/mni_cert.rs` uses the shared `src/services/certificates/` module (`LoadedA1Certificate::open`, `build_reqwest_identity`, `sign_cms_detached`) for ephemeral in-memory mTLS identity construction and detached PKCS#7/CMS document signing. Verify during homologation that the target court accepts this mTLS chain and CMS signature format.
2. **No automated tests against real courts:** Never run `make test`, scripts, or CI against production or training court services. Homologation is performed manually by a human operator using dedicated test credentials and a test case on the court's official homologation/training environment.
3. **TJSP stays out:** TJSP (`8.26`) does not use PJe (e-SAJ / eproc under Res. TJSP 963/2025) and is never added to `PJE_MNI_ENDPOINTS`.
4. **No CAPTCHA bypass and no browser RPA:** `pje_browser` is not built and must remain disabled. Any CAPTCHA, WAF block, HTTP 3xx redirect, 403/429, or post-send error MUST transition to `handoff_required` ("confira no tribunal antes de tentar de novo").

---

## 2. Per-Court Verification Steps (Complete and Record Before Flipping `verified = true, homologated = true`)

For each target court, a human operator MUST verify and record every item below in a dated homologation log attached to the enabling PR:

| # | Check | Evidence to Record |
| --- | --- | --- |
| 1 | **Official HTTPS WSDL & endpoint URL** | Official `.jus.br` documentation link, date accessed, exact HTTPS endpoint URL (no HTTP, no redirect), and SHA-256 of the fetched WSDL. |
| 2 | **Private-lawyer access eligibility** | Written confirmation (tribunal manual or SETIC/DGTEC response) that private lawyers' own credentials may call `entregarManifestacaoProcessual` (not restricted to institutional *convênios* / public bodies). |
| 3 | **Authentication & TLS requirements** | Confirm whether the court authenticates via ICP-Brasil mTLS client certificate (`A1` `.pfx`) or requires `idManifestante`/`senhaManifestante`, and confirm TLS verification succeeds against standard root CAs (plus ICP-Brasil chain if needed). |
| 4 | **MNI version & payload encoding** | Confirm MNI 2.2.2 (`http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/`) vs. MNI 3.0; confirm inline `base64Binary` vs. MTOM acceptance for `<inter:conteudo>` and `<recibo>`. |
| 5 | **TPU & local document type codes** | Confirm accepted `tipoDocumento` (CNJ Res. 46 TPU) and optional `tipoDocumentoLocal` codes for petition, procuração, evidence, and guia in `mni_schema::tpu_document_code`. |
| 6 | **Size limits & rate caps** | Confirm single-file limit (default 5 MB), total package limit (default 30 MB), and per-minute / daily request ceilings; update `CourtFilingRateLimiter` if stricter. |
| 7 | **Homologation single & multi-document filing** | On the court's training/homologation environment with a test certificate and test case, submit a multi-document package containing accented UTF-8 descriptions (`Petição`, `Procuração`, anexo). Record the returned `protocoloRecebimento`, `dataOperacao` (confirm timezone matches `America/Sao_Paulo`), and confirm the decoded PDF `recibo` archives cleanly as a `FilingProof` in Vault. |
| 8 | **Sealed-case test (`nivelSigilo="1"`)** | Submit a test document flagged `nivelSigilo="1"` on a sealed test case; confirm the tribunal honors secrecy and ActaZ logs contain zero sealed title, CNJ, document bytes, or credentials. |
| 9 | **Fault / ambiguous-reply dry run** | Trigger a known fault (e.g., invalid test case number or oversized file) and confirm ActaZ records `handoff_required` (`retryable = false`) with zero automatic retry. |
| 10 | **Sign-off** | Operator name/role, homologation date, court code, and PR link flipping `verified = true, homologated = true`. |

---

## 3. Court Status Matrix (Audited 2026-12-22)

All 12 candidate entries in `src/services/court_filing/mni_endpoints.rs` start **disabled** (`verified = false, homologated = false`):

| Court Code | Court | Candidate HTTPS Endpoint | Public Doc Audit (2026-12-22) | Homologated |
| --- | --- | --- | --- | --- |
| `4.01` | TRF1 | `https://pje1g.trf1.jus.br/pje/intercomunicacao` | Cited in PGE-PR PJe docs; no official TRF1 page confirming private-lawyer MNI 2.2.2 access. | No |
| `4.03` | TRF3 | `https://pje1g.trf3.jus.br/pje/intercomunicacao` | Public docs conflict (`pje1g` vs. `pje1gr`); SETIC accreditation required. | No |
| `4.05` | TRF5 | `https://pje.trf5.jus.br/pje/intercomunicacao` | Cited in secondary PJe manuals; no official TRF5 private-lawyer MNI 2.2.2 doc verified. | No |
| `5.00` | TST | `https://pje.tst.jus.br/pje/intercomunicacao` | No public private-lawyer MNI 2.2.2 documentation verified. | No |
| `5.01` | TRT1 | `https://pje.trt1.jus.br/primeirograu/intercomunicacao` | Labor Justice restricts MNI to institutional *convênios*; unverified for private lawyers. | No |
| `5.02` | TRT2 | `https://pje.trt2.jus.br/primeirograu/intercomunicacao` | Labor Justice restricts MNI to institutional *convênios*; unverified for private lawyers. | No |
| `5.03` | TRT3 | `https://pje.trt3.jus.br/primeirograu/intercomunicacao` | Official TRT3 page explicitly states MNI requires an institutional cooperation agreement (*convênio*). | No |
| `5.04` | TRT4 | `https://pje.trt4.jus.br/primeirograu/intercomunicacao` | Labor Justice restricts MNI to institutional *convênios*; unverified for private lawyers. | No |
| `5.15` | TRT15 | `https://pje.trt15.jus.br/pje-integracao-api/mni300/intercomunicacao` | Official TRT15 docs point to MNI 3.0 (`mni300`), not MNI 2.2.2, and require institutional accreditation. | No |
| `8.07` | TJDFT | `https://pje.tjdft.jus.br/pje/intercomunicacao` | Public pages document institutional integration (PCDF/PMDF/MPDFT) only. | No |
| `8.13` | TJMG | `https://pje.tjmg.jus.br/pje/intercomunicacao` | Official docs require formal request to the Presidency; migrating workflows to eproc. | No |
| `8.19` | TJRJ | `https://www12.tjrj.jus.br/mni/Servico.svc` | Official TJRJ portal documents `www12.tjrj.jus.br/mni/Servico.svc` with formal DGTEC registration (`mni@tjrj.jus.br`). | No |
| `8.26` | TJSP | *(excluded)* | Not on PJe (e-SAJ / eproc under Res. TJSP 963/2025). Uses Assisted Filing (#212). | Excluded |
