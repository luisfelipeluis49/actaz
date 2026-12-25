# ADR 0079: Court Filing Automation

- **Status:** Accepted (Partially Implemented — see Implementation Status below)
- **Date:** 2026-12-19 (status updated 2026-12-25 for #457)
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
| **LGPD export (ADR 0063/0064)** | A filed petition, or one whose doubtful send was discarded, of a case that is not sealed is in the client's copy: court, kind, status, date, protocol number, date of the court check and the reason written then (2026-12-25, #457; `TODO(legal)`). Sealed and confidential cases, packages that were never sent, titles, notes, unconfirmed numbers, credentials, PINs, and internal audit logs are excluded. |
| **`sealed:rotate-keys`** | Re-wraps all active `filing_credentials` DEKs and re-encrypts the `APP_KEY`-encrypted fields of `filing_packages`, `filing_attempts`, and `filing_member_cpfs`. |
| **Tests (`tests/contact_consent_migration.rs`)** | Any new personal-data table is added to the drop/lifecycle test coverage. |

---

## Consequences

- **Positive:** ActaZ reaches parity with Brazilian market leaders on automated court filing while maintaining stronger legal ethics, human-in-the-loop accountability, sealed-case confidentiality, and automatic `FilingProof`/Vault evidence capture.
- **Positive:** All automated executors reuse `#212`'s `CourtFiler` trait, petition package, confirmation UI, and receipt workflow; any court block or CAPTCHA degrades gracefully to Assisted Filing instead of failing silently or violating court rules.
- **Trade-off:** Opt-in A1 custody introduces sensitive cryptographic material into ActaZ's server boundary. This risk is bounded by per-firm envelope encryption with AAD, `sealed:rotate-keys`, zeroization, write-only APIs, instant purge on revocation, and full append-only audit logging.
- **Trade-off:** Browser RPA adapters are inherently sensitive to court portal HTML/JS changes and require per-court maintenance and homologation testing. Official MNI/PDPJ-Br channels remain preferred wherever courts grant private-lawyer access.
- **Legal review:** Open OAB/CED custody wording and consolidated CNJ/tribunal norm checks remain tracked as `TODO(legal)` in [#81](https://github.com/luisfelipeluis49/actaz/issues/81) for final counsel review.

---

## Implementation Status (2026-12-22, #436; amended 2026-12-25, #457)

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

- **Enrollment inspection:** Before any `.pfx`/`.p12` archive is stored, ActaZ opens it in memory via `src/services/certificates` (`LoadedA1Certificate::open_async`), enforces a single `MAX_PFX_BYTES` (64 KB) cap shared between enrollment and send, and extracts the holder's common name (with any embedded CPF digits stripped), masked CPF (`***.***.***-XX`), issuer, serial, validity dates, and SHA-256 fingerprint for lawyer confirmation. Enrollment refuses company certificates (e-CNPJ), expired or not-yet-valid certificates, wrong passwords, unreadable archives, and any CPF that is not the one recorded for the member (see "Whose certificate" below). Passwords, raw CPFs, and uploaded filenames are never logged or echoed back.
- **Credentials stored before this change:** Existing A1 rows stored prior to enrollment inspection are **not** retroactively broken on read, because `IcpBrasilA1CertificateProvider::sign_documents` already opens and strictly validates the stored `.pfx`/`.p12` via `LoadedA1Certificate::open_async` on every send attempt (rejecting e-CNPJ, expired/not-yet-valid certificates, wrong PIN, unreadable archives, archives without a MAC, with several private keys or with PBES2 and 3DES (#455), or `> 64 KB` payloads *before* any network byte leaves, with a clear pt-BR message). Lawyers with a valid personal e-CPF continue smoothly; invalid legacy uploads fail safely pre-send and instruct re-enrollment.

### Official CNJ MNI 2.2.2 Sources, Licence Decision, and Validation

All sources were read on **2026-12-25** on the public site of the CNJ. No court was contacted.

- **MNI 2.2.2 (07/07/2014):** the page `https://www.cnj.jus.br/versao-2-2-2-07-07-2014/` links the specification (`https://www.cnj.jus.br/wp-content/uploads/2015/05/interoperabilidade_2.2.2.pdf`) and the schemas (`https://www.cnj.jus.br/wp-content/uploads/2019/10/intercomunicacao-2.2.2.zip`, SHA-256 `929b39b92521d78dc16fb7abf19990063f3ad095c4f46305f6898321a6ea630a`, with the WSDL and three `.xsd` files). An earlier version of this ADR said that the schema links return HTTP 404; the links on this page work.
- **Licence decision:** neither the page nor the files carry a licence, so they are **not** committed to this public repository. CI therefore checks our request in two steps that share one file:
  1. `cargo test` proves that `tests/fixtures/mni/entregar-manifestacao-2.2.2.xml` is byte for byte what the product builds, and runs the first-party contract (`mni_contract.rs`) on it.
  2. `scripts/mni-xsd-check.py <archive>` validates that same file against the official schemas. A person runs it with a copy of the archive; it checks the SHA-256 above and makes no request.
- **What the official schema proves:** the namespaces, the qualified elements, the SOAPAction, the order `idManifestante?`, `senhaManifestante?`, `numeroProcesso`, `documento+`, `dataEnvio`, `parametros*`, the attributes of `tipoDocumento` and `tipoAssinatura`, and their types.
- **One difference we do not resolve:** inside `tipoDocumento` the schema has an open element (`<any namespace="##other">`) without `minOccurs="0"`, so read literally every document needs exactly one element of some other namespace. The schema describes it only as an extension point and says nowhere what to put in it. We send none; the script reports this difference and then makes only that one particle optional. Each court's homologation shows whether it matters.
- **`algoritmoHash`** is the digest algorithm ("algoritmo de resumo matemático utilizado para criar a assinatura. Recomenda-se o tipo SHA-256"), so we write `SHA-256`, not the name of the signature algorithm.
- **`hash`** is the SHA-256 of the document. The schema does not say whether as hexadecimal or as Base64; we send hexadecimal, and it stays a homologation check.
- **Authentication:** `idManifestante` and `senhaManifestante` are optional in the schema, and the specification prefers the ICP-Brasil client certificate. Whether a given court accepts the certificate alone is **not guessed**: it stays a homologation check.
- **Document types:** the national table "Documentos processuais" (TPU, CNJ Res. 46/2007), version of 05/11/2026 (`https://www.cnj.jus.br/sgt/versoes.php?tipo_tabela=D`, file `https://www.cnj.jus.br/sgt/versoes_tabelas/planilhas/85_Tabela_Documentos_Processuais.xls`, SHA-256 `9fdfbea50852d5bcc78f3eb860eb159bd06be083090861f0cf0dbff30949b13e`) gives `37` Petição, `99` Instrumento de Procuração, `94` Guia, `14519` Documento de Comprovação, and `106` Outros Documentos. The codes used before (`13`, `31`, `63`, `70`) mean other documents in that table. Which of them a court accepts, and any `tipoDocumentoLocal`, stays a homologation check.
- **Homologation isolation:** Homologation endpoints (`PJE_MNI_HOMOLOGATION_ENDPOINTS`) and their toggle (`PJE_MNI_HOMOLOGATION_ENABLED`, off by default) are strictly separated from production endpoints (`PJE_MNI_ENDPOINTS` / `PJE_MNI_ENABLED`), with mutual URL exclusion enforced in `LiveMniTransport`. Homologation probes synthesize invented CNJs and PDFs and never read or mutate real `legal_cases`, `filing_packages`, `deadlines`, or `filing_proofs`.

### Whose Certificate (2026-12-25, #457)

- A member stores a certificate only after an **administrator recorded the member's CPF** (`filing_member_cpfs`, encrypted, shown as `***.***.***-NN`). Without it the file is not even opened. A member who is not an administrator cannot type it, because a person could otherwise declare the CPF of the certificate they hold. **An administrator can record their own CPF**, and in a firm of one lawyer it is always self-declared: there the rule is a declaration with a name and a date in the activity log, not a proof. Whether that is enough is open (`TODO(legal)`). A CPF in the Domicílio list can contradict a certificate but does not replace the record, because that list has other editors.
- The CPF is compared once when the file is read and again in the transaction that stores it. It cannot change while the member has an active A1 certificate.
- The CPF is deleted when the member is removed.
- **Certificates stored before the rule** stay active, so the CPF inside the certificate is compared with the recorded one again at the last check of every send, and before a test send. When they differ, or when no CPF is recorded, nothing is sent.
- When an administrator records the first CPF of a member who already has an active A1 certificate, ActaZ opens that certificate only to read its CPF. When it is another one, or the file cannot be opened any more, the certificate has to be revoked first.

### The Moment the Request Leaves (2026-12-25, #457)

One attempt has two parts, and `Departure` marks the line between them:

1. **Before it leaves** (at most 120 s): reading and signing the documents, waiting for a place for large sends, waiting for the certificate reader, and preparing the connection. Then, last: the package still belongs to this attempt, the certificate is not revoked, the firm still allows A1 custody, the certificate has the CPF recorded for the member, and the secrecy of the case and of every document is still the one the lawyer confirmed (`mni_last_check.rs`). A case that is sealed in the meantime is therefore never sent as a public one. Any problem or delay up to here is a plain "nothing was sent".
2. **After it left** (90 s for the answer): anything unclear is "check the court".

- Opening the TCP connection and the TLS handshake (at most 10 s) come after the last check, because the handshake already uses the certificate.
- **TLS 1.3:** the client may finish its side of the handshake and send the petition before it hears that the court refused its certificate. That case is therefore "check the court", never "nothing was sent".
- **Queue of the certificate reader:** one file is opened at a time and 64 may wait; a send opens the certificate twice (to sign and to connect). Measured on 2026-12-25 on a developer computer, in the unoptimized development build (`tests/certificates/pfx_queue.rs`): a full queue of 64 ordinary files (2,048 iterations) takes 4.2 s, so a send that meets a full queue twice waits about 8 s of its 120 s. One file with the most work we accept (600,000 iterations in all) takes 6.2 s there, so a queue made only of such files would not fit in 120 s; the sends at its end stop with "nothing was sent". A release build on the production server was not measured.
- **Large sends:** four places for the whole server and at most two for one firm; who gets none in 5 s is told that nothing was sent.

### Nothing a Court Answers Is Lost (2026-12-25, #457)

- Every number a court gives is kept, encrypted, on the attempt that received it. A number that is not the package's own is shown on the package page with a warning that the petition may have been filed twice.
- **The court's date and time** stay with the number, on the attempt and, for a confirmed number, on the package (`court_filed_at`). They are on the page, they fill in the date when the filing is registered by hand, and a blank date uses them when the number is the same. Otherwise a petition received at 23:50 on the last day and registered the next morning would look late.
- When the database refuses to record an answer, the lawyer still gets a page with the number, the court's date and time, the court's message, and whether the petition may have left. The session is in the database too and is saved after the handler, so a normal page would be lost with it. This page therefore leaves outside the session (`deliver_last_word`), and has only its own data: no menu, no shared props, no server rendering. A test makes every write fail and reads the number from the answer. The page cannot arrive when the browser has lost its connection or the process stops; then only the file below has the number. A number is also written to one encrypted file on the Vault's disk (`court-filing/unsaved-answers/`); the every-minute sweep records it once and deletes the file. The server log says only that it happened. The file has the numbers, the court's date and time and the SHA-256 of the receipt. A number that cannot be encrypted when it is recorded stays in the file for the next run. The receipt itself and the court's message are not in it: after both writes failed, the message is only on the page and the receipt has to be fetched from the court. When the disk refuses the file too, the page says that it is the only place with the number. An answer without a number is not written to disk: the package stays in `submitting`, and the sweep turns it into "check the court".
- A package that was filed by hand in the meantime stays filed with its own number, and the waiting numbers go to the attempt. A cancelled package goes back to "check the court", because the petition may have been filed.
- The reason written when a doubtful send is discarded is on the package page and in the client's LGPD copy (not for sealed or confidential cases). The form says so to the lawyer.

### Limits of the Test Probe (2026-12-25, #457)

A probe uses the administrator's real certificate. At most 10 leave per firm, court and day, and 50 per court and day over all firms (Brasília time). The place is taken in `certificate_usage_logs`, with the action `homologation_test`, before the request leaves; the answer is in the activity log.
