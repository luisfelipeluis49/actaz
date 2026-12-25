# PJe MNI 2.2.2 Per-Court Homologation Checklist

> [!CAUTION]
> **Do not switch on any court before #457 is done.**

- **Issue:** [#436](https://github.com/luisfelipeluis49/actaz/issues/436), [#457](https://github.com/luisfelipeluis49/actaz/issues/457)
- **Related:** [ADR 0079](../adr/0079-court-filing-automation.md), [Spike 0211](../spikes/0211-court-filing-automation.md), `src/services/court_filing/mni_endpoints.rs`
- **Default state:** **OFF for every court.** Every entry in `PJE_MNI_ENDPOINTS` starts with `verified = false, homologated = false`, and `PJE_MNI_ENABLED` defaults to `false`.

---

## 1. Hard Pre-Conditions (Before Any Court May Be Enabled)

1. **A1 certificate module wired:** `IcpBrasilA1CertificateProvider` in `src/services/court_filing/mni_cert.rs` uses the shared `src/services/certificates/` module (`LoadedA1Certificate::open`, `build_reqwest_identity`, `sign_cms_detached_at`) for ephemeral in-memory mTLS identity construction and detached PKCS#7/CMS document signing. Every member needs a CPF recorded by an administrator before storing a certificate. Verify during homologation that the target court accepts this mTLS chain and CMS signature format.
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
| 3 | **Authentication & TLS requirements** | Confirm whether the court authenticates via ICP-Brasil mTLS client certificate (`A1` `.pfx`) or requires `idManifestante`/`senhaManifestante` (both are optional in the official schema), and confirm TLS verification succeeds against standard root CAs (plus ICP-Brasil chain if needed). |
| 3a | **Certificates stored before the CPF rule** | An active A1 certificate stored before the migration `2026_12_25_005012` was not compared with a recorded CPF. A send compares it and sends nothing when it differs or when no CPF is recorded, so record the CPF of every lawyer with an active certificate before the court is switched on. When the certificate has another CPF, ActaZ asks to revoke it first. |
| 4 | **MNI version & payload encoding** | Confirm MNI 2.2.2 (`http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/`) vs. MNI 3.0; confirm inline `base64Binary` vs. MTOM acceptance for `<inter:conteudo>` and `<recibo>`. |
| 5 | **TPU & local document type codes** | The codes in `mni_schema::tpu_document_code` are the ones of the national table (`37`, `99`, `94`, `14519`, `106`; [ADR 0079](../adr/0079-court-filing-automation.md), read on 2026-12-25). Confirm that this court accepts each of them, and any `tipoDocumentoLocal` it asks for. |
| 5a | **What the official schema leaves open** | Confirm that the court accepts a `documento` without the open element of the schema, and the `hash` attribute in hexadecimal. Before the test, run `scripts/mni-xsd-check.py` with the official archive and attach its output. |
| 6 | **Size limits & rate caps** | Confirm single-file limit (default 5 MB), total package limit (default 30 MB), and per-minute / daily request ceilings; update `CourtFilingRateLimiter` if stricter. |
| 7 | **Homologation single & multi-document filing** | On the court's training/homologation environment with a test certificate and test case, submit a multi-document package containing accented UTF-8 descriptions (`Petição`, `Procuração`, anexo). Record the returned `protocoloRecebimento`, `dataOperacao` (confirm timezone matches `America/Sao_Paulo`), and confirm the decoded PDF `recibo` archives cleanly as a `FilingProof` in Vault. |
| 8 | **Sealed-case test (`nivelSigilo="1"`)** | Submit a test document flagged `nivelSigilo="1"` on a sealed test case; confirm the tribunal honors secrecy and ActaZ logs contain zero sealed title, CNJ, document bytes, or credentials. |
| 9 | **Fault / ambiguous-reply dry run** | Trigger a known fault (e.g., invalid test case number or oversized file) and confirm ActaZ records `handoff_required` (`retryable = false`) with zero automatic retry. |
| 10 | **Sign-off** | Operator name/role, homologation date, court code, and PR link flipping `verified = true, homologated = true`. |

---

## 3. Operational Governance: Switch-On, Emergency Kill-Switch, Ownership, and Platform Scope

### 3.1 Platform Scope (Applies to Every Firm)

- **Enabling a court switches it on for every firm on the ActaZ platform**, because `PJE_MNI_ENDPOINTS` (`src/services/court_filing/mni_endpoints.rs`) and `PJE_MNI_ENABLED` are platform-wide controls.
- Individual firms still control whether A1 certificate custody is enabled (`firms.court_filing_a1_custody_enabled`), and every individual lawyer still consents to and enrolls their own personal e-CPF (`filing_credentials`). A lawyer without an active personal e-CPF (or in a firm without A1 opt-in) continues on Assisted Filing.

### 3.2 Who Decides

- Switching a court on requires **two explicit approvals recorded in the enabling PR**:
  1. **Product owner / engineering lead** verifying every checklist item above and the attached homologation evidence.
  2. **Legal-operations / Brazilian counsel sign-off** confirming private-lawyer eligibility, TPU codes, deadline timezone behavior, and sealed-case compliance for that court.
- **Any on-call engineer or the product owner** may trigger the emergency kill-switch unilaterally without waiting for approval if an incident, protocol loss, or tribunal schema change is detected.

### 3.3 How to Switch On a Court (Two-Phase Rollout)

1. **Phase 1 — Isolated Homologation (`PJE_MNI_HOMOLOGATION_ENABLED`):**
   - Never run homologation probes against production URLs, and never send real client cases or real Vault documents to homologation URLs.
   - A probe is not anonymous: the document and the case number are invented, but the court receives the administrator's **real** A1 certificate chain, a signature made with it and their CPF (`idManifestante`).
   - Add the court's official homologation URL to `PJE_MNI_HOMOLOGATION_ENDPOINTS` (empty by default) with its source and the date it was checked, `verified = true`. Never add a guessed host name. Enable `PJE_MNI_HOMOLOGATION_ENABLED=true` on a dedicated homologation/staging instance.
   - The probe has a daily limit: 10 per firm and court, 50 per court over all firms. Each one is in the certificate log with the action `homologation_test`.
   - Run the synthetic probe (`POST /erp/juridico/certificados/homologacao`) and complete every row of §2 above, recording evidence in the PR. The probe alone shows only that the court is reachable and accepts the certificate: it sends one document with an invented case number, so rows 7 to 9 need a court test case and a manual run.
   - Turn `PJE_MNI_HOMOLOGATION_ENABLED=false` again after homologation finishes.
2. **Phase 2 — Production Enablement (`PJE_MNI_ENABLED`):**
   - Open a dedicated PR flipping `verified = true, homologated = true` on the single target `(court_code, instance)` entry in `PJE_MNI_ENDPOINTS`, with the §2 evidence log and both §3.2 sign-offs attached.
   - Merge, deploy, and ensure `PJE_MNI_ENABLED=true` is set in the production environment.

### 3.4 How to Switch Off at Once (Emergency Kill-Switch)

- **Immediate global shut-off (seconds, zero code deploy):** set `PJE_MNI_ENABLED=false` (or unset it) in the deployment environment and reload/restart the app process. Every automated filing UI immediately hides the automatic channel and falls back to Assisted Filing; every server-side `/protocolar-bot` request is rejected before entering `submitting`; in-flight detached tasks still finish recording any reply already received.
- **Per-court shut-off:** open an urgent PR flipping `homologated = false` on the affected `(court_code, instance)` entry in `PJE_MNI_ENDPOINTS` and deploy.
- **Homologation shut-off:** set `PJE_MNI_HOMOLOGATION_ENABLED=false` (always kept off in production).

---

### 3.5 Time Limits and Queues

| What | Limit | When it runs out |
| --- | --- | --- |
| Everything before the request leaves | 120 s | "Nothing was sent", try again |
| Waiting for a place for a large send (over 1 MiB; 4 in the server, 2 per firm) | 5 s, inside the 120 s | "Nothing was sent", try again |
| The court's answer, counted from the moment the request leaves | 90 s | "Check the court", never sent again |

The queue of the certificate reader: one file at a time, 64 waiting. Measured on 2026-12-25 on a developer computer, in the unoptimized development build (`tests/certificates/pfx_queue.rs`): a full queue of 64 ordinary files (2,048 iterations) takes 4.2 s, so a send that meets a full queue twice waits about 8 s of its 120 s. One file with the most work we accept (600,000 iterations in all) takes 6.2 s there, so a queue made only of such files would not fit in 120 s; the sends at its end stop with "nothing was sent". A release build on the production server was not measured.

### 3.6 An Answer the Database Refused

The server log then has `the database refused the answer of a court filing attempt`, with `kept_on_disk`. When it is `true`, the number waits encrypted in `court-filing/unsaved-answers/` on the Vault's disk and the every-minute sweep records it. When it is `false` and `has_number` is `true`, only the lawyer's page had the number: talk to the lawyer at once and check the court. That page needs neither the database nor the session, so it also arrives while every write fails; it does not arrive when the browser had already lost its connection.

---

## 4. Court Status Matrix (Audited 2026-12-22)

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
