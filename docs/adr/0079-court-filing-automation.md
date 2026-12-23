# ADR 0079: Court Filing Automation

- **Status:** Accepted (Partially Implemented — see Implementation Status below)
- **Date:** 2026-12-19 (status updated 2026-12-22 for #436)
- **Issue:** [#211](https://github.com/luisfelipeluis49/actaz/issues/211)
- **Owner Decision:** [2026-12-10 — Court filing bots](../owner-decisions.md)
- **Spike:** [Spike 0211](../spikes/0211-court-filing-automation.md)
- **Amends:** [ADR 0056](0056-icp-brasil-a3-cloud-signing.md) (certificate custody), [ADR 0073](0073-public-process-monitoring.md) (no-scraping scope)
- **Related:** [ADR 0015](0015-filing-proofs-and-segregation.md) (filing proofs & segregation of duties), [ADR 0020](0020-domicilio-integration.md) (*ciência* avoidance), [ADR 0047](0047-vault.md) (Vault encryption), [ADR 0050](0050-agent-plan-approval.md) (human-in-the-loop), [ADR 0068](0068-electronic-signatures.md) (hosted signing), [#212](https://github.com/luisfelipeluis49/actaz/issues/212) (Assisted Filing)

---

## Context

Today, court filing (*protocolo*) in ActaZ is manual: the lawyer files in the court portal and uploads the protocol receipt as a `FilingProof` (ADR 0015). Meanwhile, Brazilian legal-tech competitors (N3 Wizards, Thomson Reuters Legal One "Peticionamento Inteligente", Judit, Projuris, Intima.ai) offer automated court filing across PJe, eproc, e-SAJ, and Projudi.

Spike 0211 surveyed all 7 major Brazilian court ecosystems and confirmed that **no universal public filing API exists for private law firms**: MNI 2.2.2/3.0 and PDPJ-Br/Jus.br APIs are primarily court-to-court or institutional, while e-SAJ, eproc, and Projudi rely on authenticated web portals.

On **2026-12-10**, the owner approved automated court filing ("like the market, and better"): ActaZ will use official APIs/MNI where available and controlled browser automation (RPA) with the lawyer's own credentials where not, backed by stricter legal, ethical, and security guardrails than market peers, with **Assisted Filing (#212)** as both the shared foundation and the automatic fallback.

---

## Decision

### 1. Shared `CourtFiler` Architecture (Plugging into `#212`)

All court-filing channels implement the `CourtFiler` trait introduced by Assisted Filing ([#212](https://github.com/luisfelipeluis49/actaz/issues/212)) under `src/services/court_filing/`:

- **Shared pre-flight & package layer (#212):** petition PDF/A + indexed attachments from Vault (ADR 0047), CNJ number validation (`src/support/cnj.rs`), court/system resolution, per-court format/size checklist, and read-only deadline context (deadlines remain strictly deterministic per ADR 0011).
- **Mandatory per-act human confirmation (`AGENTS.md §5.6`):** Every filing attempt transitions through `draft → awaiting_confirmation → confirmed → submitting → filed | handoff_required | failed`. Nothing enters `submitting` without an explicit, authenticated human confirmation recording the confirming lawyer's `user_id`, the exact `package_sha256`, target CNJ number, and `revision` (checked under `FOR UPDATE` to block stale-tab replays). LLM agents and `src/services/agents/` (kept at exactly 2 files) have **no tool** to confirm, sign, or submit a filing.
- **Shared receipt & proof layer (ADR 0015 & ADR 0047):** Successful automated filings automatically persist the court protocol receipt PDF and execution screenshots into the encrypted Vault as a `FilingProof`, advance the linked deadline workflow to `filed` (preserving ADR 0015's two-person double-check), and emit an id-only `activity_log` event.

### 2. Chosen Channel per Court System

| Court System | Primary Channel | Secondary Channel | Fallback |
| --- | --- | --- | --- |
| **PJe / MNI (2.2.2 & 3.0)** | Official MNI `entregarManifestacaoProcessual` where tribunal accepts lawyer credentials | Controlled browser RPA (lawyer's credentials) where MNI is closed | Assisted Filing (#212) |
| **PDPJ-Br / Jus.br** | Official PDPJ-Br/Jus.br API if/when opened to private lawyers | Controlled browser RPA only where no CAPTCHA/interactive Gov.br block prevents it | Assisted Filing (#212) |
| **e-SAJ** | Controlled browser RPA (lawyer's credentials) | Local firm desktop agent (future, for Web Signer / physical A3) | Assisted Filing (#212) |
| **eproc** | Controlled browser RPA (lawyer's credentials, conservative rate caps, explicit TOTP handoff) | Local firm desktop agent (future) | Assisted Filing (#212) |
| **Projudi** | Controlled browser RPA (per-state fork profiles: TJPR, TJGO, etc.) | Local firm desktop agent (future) | Assisted Filing (#212) |
| **STF** | **Assisted Filing (#212)** (default; no server-side RPA scraping) | Official API or local desktop agent (future) | Assisted Filing (#212) |
| **STJ** | **Assisted Filing (#212)** (default) | Controlled browser RPA or local desktop agent only after homologation validation | Assisted Filing (#212) |

### 3. Conditions Permitting Browser Automation (RPA)

Controlled browser automation is permitted **only** when **all** of the following guardrails hold:

1. **Lawyer's own credentials:** Execution authenticates strictly as the confirming lawyer using their own Judiciary credentials / certificate; ActaZ never uses shared or third-party credentials.
2. **Per-act human confirmation (`AGENTS.md §5.6`):** No unattended bulk filing without prior per-act human confirmation of each petition package.
3. **Per-court rate limits & operating schedules:** Every `(tribunal, system)` adapter enforces a process-wide token-bucket rate limiter and optional off-peak scheduling so ActaZ never triggers tribunal overload rules (e.g., TJSP Res. 963/2025 Art. 37, TRT-4/TRT-6 caps). Multi-IP evasion is forbidden.
4. **Zero CAPTCHA solving & zero block bypass:** ActaZ **strictly prohibits** solving CAPTCHAs (automated, ML, or human-farm) or bypassing explicit court blocks, WAF challenges, or anti-bot gates. Detecting any CAPTCHA, HTTP 403/429 block, or unexpected 2FA prompt immediately aborts the attempt, sets `status = 'handoff_required'`, captures an error screenshot, and routes the lawyer to **Assisted Filing (#212)**.
5. **Failure detection & idempotent handoff:** Network timeouts after the submit click never blindly retry (to prevent duplicate filings); they transition to `handoff_required` instructing the lawyer to verify the court docket before retrying or uploading the receipt manually.
6. **Ephemeral, tenant-isolated execution:** Each browser RPA attempt runs in a fresh, ephemeral browser context with zero shared cookies/storage across tenants and zero unencrypted plaintext PDFs left on disk.
7. **Full evidence & audit trail:** Pre-submit confirmation state, protocol receipt PDF, and confirmation/error screenshots are stored encrypted in Vault as `FilingProof` records (ADR 0015 / ADR 0047), alongside an append-only `filing_attempts` audit trail.
8. **Sealed-case protection (Art. 189 CPC):** Sealed-case petition packages remain encrypted at rest in Vault, are decrypted strictly in memory during the authorized filing act, and are never logged, sent to LLMs, or routed through third-party filing partners.

### 4. Binding Certificate Custody Rules

1. **Cloud A3 per-act `signHash` (CSC API — BirdID, VIDaaS, SafeID) is preferred** wherever the lawyer holds a cloud A3 certificate and the target channel supports detached hash signing (ADR 0056). Private keys never touch ActaZ.
2. **Opt-in A1 custody (`.pfx`/`.p12` + PIN) is allowed** only when **all** of the following controls are enforced:
   - **Firm opt-in:** Disabled by default per firm. A firm Administrator must explicitly enable A1 custody with a dated confirmation record.
   - **Individual lawyer consent:** Only the lawyer themselves (authenticated session) may upload their own personal e-CPF A1 certificate after accepting an explicit consent notice recording `consented_at` and `consent_version`. Admins cannot upload another lawyer's personal e-CPF.
   - **Per-firm KMS / envelope encryption:** Certificate bytes and PIN are encrypted with a fresh random 256-bit DEK (AES-256-GCM) with AAD binding `(firm_id, credential_id, user_id, purpose)` (matching ADR 0047). The DEK is wrapped with a domain-separated KEK derived from `APP_KEY` (or external KMS when configured).
   - **Key rotation:** Covered by `sealed:rotate-keys` (`APP_PREVIOUS_KEYS` supported) to re-wrap DEKs cleanly.
   - **Write-only & never logged:** Ciphertext and PIN are never logged, never flashed in sessions (`dont_flash`), never sent back to the browser, and zeroized in memory immediately after each signing/auth operation.
   - **Revocable with immediate purge:** Revocation by the lawyer or a firm Administrator immediately hard-deletes the ciphertext and wrapped DEK (inside `actaz.erasure = 'on'`) and marks the credential `revoked`.
   - **Every use audited:** Every decrypt, sign, or portal authentication appends an immutable row to `certificate_usage_logs` (protected by append-only DB triggers with the `actaz.erasure = 'on'` lifecycle exception used by `domicilio_openings`, `signature_events`, and `confidential_access_logs`), recording only IDs, action, outcome, and timestamp — never key material, PINs, or sealed-case text.
3. **Local firm desktop agent (deferred follow-up):** Planned in M10 so lawyers with physical A3 USB tokens or zero-cloud-custody policies can execute signing/filing locally without key material ever leaving the firm's workstation.

### 5. Partner / Sub-Processor Gate

Third-party filing vendors (such as N3 Wizards) are **not** integrated in the initial rollout. Any future partner adapter behind `CourtFiler` requires:
- All five mandatory sub-processor clauses from [`docs/domain/stf-aggregators.md`](../domain/stf-aggregators.md) (LGPD Art. 39 DPA, lawful origin warranty, ban on data reuse, 24–48 h incident notification & deletion, firm subcontracting authorization);
- Proof that filing uses official court channels only;
- Per-act lawyer confirmation and exclusion of sealed cases unless explicitly cleared.

### 6. Read-Only PJe MNI `consultarProcesso` Monitoring Rule

Any future `PjeMniProcessDataSource` behind ADR 0073's `ProcessDataSource` trait MUST enforce ADR 0020's *ciência* avoidance rules by construction: `incluirCabecalho = true`, `movimentos = true`, `incluirDocumentos = false`, never calling intimation-opening endpoints in background jobs, and passing homologation verification before production use.

### 7. Amendments to Prior ADRs

- **Amends [ADR 0056](0056-icp-brasil-a3-cloud-signing.md):** Relaxes the categorical ban on storing a lawyer's personal A1 certificate in ActaZ *strictly* for opt-in court-filing automation under the binding custody rules in §4 above, while keeping Cloud A3 `signHash` as the preferred option.
- **Amends [ADR 0073](0073-public-process-monitoring.md):** Clarifies that ADR 0073's ban on public-monitoring scraping and DataJud remains fully in force, while controlled browser automation for **court filing** using the lawyer's own credentials is permitted exclusively under the guardrails in §3 above. ADR 0073's 2026-12-10 sealed-case monitoring amendment is untouched.

---

## LGPD, Retention, Erasure, Member Removal & Key Rotation

Every table introduced by court-filing automation (`filing_credentials`, `filing_attempts`, `certificate_usage_logs`) MUST be covered by ActaZ's lifecycle and privacy invariants (`AGENTS.md §10`):

| Lifecycle Event | Required Behaviour |
| --- | --- |
| **Credential revocation** | Immediate hard-delete of encrypted `.pfx`/PIN and wrapped DEK (`actaz.erasure = 'on'`); append `revoked` event to `certificate_usage_logs`. |
| **Member removal (`member_removal.rs`)** | Immediately revoke and purge the departed member's personal A1 credentials; nullify actor FKs and pseudonymize user references in `filing_attempts` and `certificate_usage_logs` while preserving immutable audit history. |
| **Case erasure (`retention.md`)** | Filing proofs follow ADR 0015/ADR 0047 case retention (5 years after final archiving); `filing_attempts` linked to the case are purged or tombstoned on case erasure; `certificate_usage_logs` are retained for 5 years after the linked case's final archiving (or 5 years after the operation for non-case events), then purged under `actaz.erasure = 'on'` (`TODO(legal)` in `#81`). |
| **Contact erasure / merge** | No-op on credential/attempt tables if they carry no `contact_id`; any contact-linked metadata follows standard scrub/merge rules. |
| **LGPD export (ADR 0063/0064)** | Non-sealed filing metadata (date, status, protocol number) may be included in case exports; sealed cases, credentials, PINs, and internal audit logs are excluded. |
| **`sealed:rotate-keys`** | Re-wraps all active `filing_credentials` DEKs and re-encrypts any `APP_KEY`-encrypted fields on `filing_attempts`. |
| **Tests (`tests/contact_consent_migration.rs`)** | Any new personal-data table is added to the drop/lifecycle test coverage. |

---

## Consequences

- **Positive:** ActaZ reaches parity with Brazilian market leaders on automated court filing while maintaining stronger legal ethics, human-in-the-loop accountability, sealed-case confidentiality, and automatic `FilingProof`/Vault evidence capture.
- **Positive:** All automated executors reuse `#212`'s `CourtFiler` trait, petition package, confirmation UI, and receipt workflow; any court block or CAPTCHA degrades gracefully to Assisted Filing instead of failing silently or violating court rules.
- **Trade-off:** Opt-in A1 custody introduces sensitive cryptographic material into ActaZ's server boundary. This risk is bounded by per-firm envelope encryption with AAD, `sealed:rotate-keys`, zeroization, write-only APIs, instant purge on revocation, and full append-only audit logging.
- **Trade-off:** Browser RPA adapters are inherently sensitive to court portal HTML/JS changes and require per-court maintenance and homologation testing. Official MNI/PDPJ-Br channels remain preferred wherever courts grant private-lawyer access.
- **Legal review:** Open OAB/CED custody wording and consolidated CNJ/tribunal norm checks remain tracked as `TODO(legal)` in [#81](https://github.com/luisfelipeluis49/actaz/issues/81) for final counsel review.

---

## Implementation Status (2026-12-22, #436)

| Component | Status | Notes |
| --- | --- | --- |
| **Assisted Filing (#212)** | **Implemented** | Packages, deterministic pre-flight checklist, per-act human confirmation, two-person double-check, Vault/FilingProof receipt storage, and append-only `filing_attempts`. |
| **Opt-in A1 Custody Vault (#359)** | **Implemented** | Two-gate opt-in (firm admin + individual lawyer consent), per-credential AES-256-GCM envelope encryption with AAD, `sealed:rotate-keys`, instant purge on revocation, and append-only `certificate_usage_logs`. |
| **Channel availability & post-send handoff (#436)** | **Implemented** | Single `runnable_channels_for` check gates both UI offers and server admission before `submitting`; every post-send ambiguity (timeout, dropped connection, unreadable reply, SOAP fault, block) transitions to `handoff_required` ("confira no tribunal antes de tentar de novo") and is never retried. |
| **PJe MNI 2.2.2 live transport (#436)** | **Built & mock-tested (off by default)** | Official CNJ MNI 2.2.2 SOAP serializer/parser (`mni_schema.rs`), in-memory SHA-256-verified Vault loader (`mni_vault.rs`), HTTPS transport (`mni_transport.rs`: TLS on, redirects off, timeouts, 10 MiB response cap), ICP-Brasil A1 mTLS & detached CMS signing via `src/services/certificates/` (`mni_cert.rs`, #439), audited allowlist (`mni_endpoints.rs`, TJSP excluded), and per-court homologation checklist (`docs/domain/pje-mni-homologation.md`). Kept disabled until each target court is verified & homologated. |
| **Controlled browser RPA (`pje_browser`)** | **Not built** | No browser automation runner exists. Never offered in the UI and always refused by the server before `submitting`. |
| **Cloud A3 `signHash` (BirdID, VIDaaS, SafeID)** | **Not available yet** | Requires a commercial PSC integrator account; shown as unavailable in the UI and refused before `submitting`. |
| **e-SAJ, eproc, Projudi, local desktop signer** | **Not built** | Deferred follow-ups (#363, #360, #361); those courts use Assisted Filing (#212). |

---

## Pre-Launch Hardening Amendment (2026-12-23, #457)

### A1 Certificate Inspection & Pre-Change Credentials

- **Enrollment inspection:** Before any `.pfx`/`.p12` archive is stored, ActaZ opens it in memory via `src/services/certificates` (`LoadedA1Certificate::open_async`), enforces a single `MAX_PFX_BYTES` (64 KB) cap shared between enrollment and send, and extracts the holder's common name (with any embedded CPF digits stripped), masked CPF (`***.***.***-XX`), issuer, serial, validity dates, and SHA-256 fingerprint for lawyer confirmation. Enrollment refuses company certificates (e-CNPJ), expired or not-yet-valid certificates, wrong passwords, unreadable archives, and CPF mismatches against the member's `domicilio_representatives` profile when present. Passwords, raw CPFs, and uploaded filenames are never logged or echoed back.
- **Credentials stored before this change:** Existing A1 rows stored prior to enrollment inspection are **not** retroactively broken on read, because `IcpBrasilA1CertificateProvider::sign_documents` already opens and strictly validates the stored `.pfx`/`.p12` via `LoadedA1Certificate::open_async` on every send attempt (rejecting e-CNPJ, expired/not-yet-valid certificates, wrong PIN, unreadable archives, archives without a MAC, with several private keys or with PBES2 and 3DES (#455), or `> 64 KB` payloads *before* any network byte leaves, with a clear pt-BR message). Lawyers with a valid personal e-CPF continue smoothly; invalid legacy uploads fail safely pre-send and instruct re-enrollment.

### Official CNJ MNI 2.2.2 Sources, Licence Decision, and CI Contract Validation

- **Primary official source (accessed 2026-12-23):** Conselho Nacional de Justiça (CNJ), *Modelo de Interoperabilidade de Dados do Poder Judiciário — Versão 2.2.2* (Julho/2014), published at `https://www.cnj.jus.br/wp-content/uploads/2015/05/interoperabilidade_2.2.2.pdf` (defining `servico-intercomunicacao-2.2.2.wsdl`, `tipos-servico-intercomunicacao-2.2.2.xsd`, `intercomunicacao-2.2.2.xsd`, operation `entregarManifestacaoProcessual`, `tipoDocumento`, `tipoAssinatura`, authentication §5.2, and secrecy levels `0..=5` §5.3).
- **Redistribution & licence decision:** CNJ's public MNI 2.2.2 PDF and historical `.xsd`/`.wsdl` artifacts carry no explicit open-source redistribution licence (and historical CNJ direct XSD links return HTTP 404). Accordingly, ActaZ does **not** commit third-party CNJ `.xsd` files into this public repository. Instead, `src/services/court_filing/mni_contract.rs` implements a first-party structural validator run in CI (`cargo test`) on every PR to enforce exact SOAP 1.1 / MNI 2.2.2 namespaces, XSD element sequence order, required/optional attributes, `hash` (64 lowercase hex), `assinatura` attributes, PEM `cadeiaCertificado` newline preservation (`&#10;`), `tipoDataHora` (`AAAAMMDDHHMMSS`), `nivelSigilo` (`0..=5`), and valid `base64Binary` payloads.
- **Authentication mode (§5.2) & TPU document codes (§3.2.6) — no guesses:**
  - CNJ MNI 2.2.2 §5.2 establishes ICP-Brasil mTLS client certificates as the preferred client authentication mechanism (with the service extracting the lawyer's CPF directly from the certificate without login/password), falling back to `idManifestante`/`senhaManifestante` over HTTPS where a tribunal cannot use mTLS alone. Whether a specific PJe tribunal accepts mTLS alone or also requires `idManifestante`/`senhaManifestante` is **not guessed**: it remains a mandatory per-court homologation check (`docs/domain/pje-mni-homologation.md` §2 #3, `TODO(legal)` in #81), and every court remains off until homologated.
  - CNJ MNI 2.2.2 §3.2.6 mandates national TPU `tipoDocumento` codes (CNJ Res. 46/2007) with optional tribunal-local `tipoDocumentoLocal`. ActaZ maps standard roles (`13` Petição, `31` Procuração, `70` Guia, `63` Documento de Comprovação), and per-court acceptance of `tipoDocumento` / `tipoDocumentoLocal` remains a mandatory per-court homologation check (`docs/domain/pje-mni-homologation.md` §2 #5, `TODO(legal)` in #81).
- **Homologation isolation:** Homologation endpoints (`PJE_MNI_HOMOLOGATION_ENDPOINTS`) and their toggle (`PJE_MNI_HOMOLOGATION_ENABLED`, off by default) are strictly separated from production endpoints (`PJE_MNI_ENDPOINTS` / `PJE_MNI_ENABLED`), with mutual URL exclusion enforced in `LiveMniTransport`. Homologation probes synthesize invented CNJs and PDFs and never read or mutate real `legal_cases`, `filing_packages`, `deadlines`, or `filing_proofs`.
