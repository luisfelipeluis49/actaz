# Spike 0211: Automated Court Filing (*Protocolo*) — Official Channels, RPA Feasibility, and Certificate Custody

- **Issue:** [#211](https://github.com/luisfelipeluis49/actaz/issues/211) (feeds [ADR 0079](../adr/0079-court-filing-automation.md) and plugs into Assisted Filing [#212](https://github.com/luisfelipeluis49/actaz/issues/212))
- **Status:** Findings complete; **owner decision recorded (2026-12-10)**; legal verification items queued in [#81](https://github.com/luisfelipeluis49/actaz/issues/81) (`TODO(legal)`)
- **Date:** 2026-12-19
- **Related:** [Owner Decisions (2026-12-10)](../owner-decisions.md), [Legal-AI Landscape §6](../research/legal-ai-landscape.md), [ADR 0015](../adr/0015-filing-proofs-and-segregation.md), [ADR 0020](../adr/0020-domicilio-integration.md), [ADR 0047](../adr/0047-vault.md), [ADR 0050](../adr/0050-agent-plan-approval.md), [ADR 0056](../adr/0056-icp-brasil-a3-cloud-signing.md), [ADR 0068](../adr/0068-electronic-signatures.md), [ADR 0073](../adr/0073-public-process-monitoring.md), [STF Aggregators Contract Clauses](../domain/stf-aggregators.md), [Spike 0007](0007-publication-sources.md)

## TL;DR

1. **Owner decision (2026-12-10) sets the frame:** Automated court filing (including browser RPA where no official lawyer API exists) is **approved** so ActaZ matches or beats market offerings (N3 Wizards, Legal One "Peticionamento Inteligente", Judit/Oystr). This spike answers *how* to build it safely rather than whether to build it.
2. **No universal public filing API exists for private law firms today.** Across all 7 major Brazilian court ecosystems (PJe/MNI, PDPJ-Br/Jus.br, e-SAJ, eproc, Projudi, STF, STJ), official machine-to-machine APIs (MNI 2.2.2/3.0, PDPJ-Br) are primarily designed for court-to-court and institutional interoperability (*órgãos públicos*, *procuradorias*, *defensorias*), with private-lawyer MNI access varying by tribunal and often unavailable or unaccredited.
3. **Chosen ActaZ channel strategy:**
   - **Official API/MNI first** wherever the target tribunal grants MNI 2.2.2/3.0 or PDPJ-Br access to the lawyer's credentials (starting with PJe tribunals that expose MNI `entregarManifestacaoProcessual` to authenticated lawyers).
   - **Controlled browser automation (RPA)** using the **lawyer's own credentials** where no official filing API is accessible, strictly under ADR 0079 guardrails (per-act human confirmation, per-court rate limits and schedules, zero CAPTCHA solving, zero circumvention of explicit blocks, full screenshot + receipt audit).
   - **Automatic fallback to Assisted Filing (#212)** on any CAPTCHA, explicit court block, TOTP/2FA interruption, or selector failure. All executors plug behind `#212`'s `CourtFiler` trait.
4. **Certificate custody hierarchy:**
   1. **Cloud A3 per-act `signHash`** (CSC API: BirdID, VIDaaS, SafeID — ADR 0056) — **preferred** wherever the lawyer has one and the channel supports detached hash signing.
   2. **Firm-opted-in A1 custody** (`.pfx`/`.p12` + PIN) — **allowed** with explicit firm opt-in and individual lawyer consent, encrypted per firm with KMS/envelope encryption (AES-256-GCM + AAD bound to firm and credential ID), covered by `sealed:rotate-keys`, never logged, revocable at any time with immediate purge, and audited on every use.
   3. **Local firm desktop agent** — **deferred follow-up** for lawyers with physical A3 USB tokens/smartcards or firms that refuse cloud A1 custody.
5. **Read-only MNI `consultarProcesso` as monitoring candidate:** Technically viable for PJe tribunals where the lawyer's credential is accepted, **strictly restricted** to metadata and movements (`incluirCabecalho`, `movimentos`), never fetching unread intimations or `inteiro teor` documents that trigger *ciência* (ADR 0020, Res. CNJ 455/2022 Art. 20).

---

## 1. Per-System Matrix (7 Brazilian Court Ecosystems)

Confidence markers follow `docs/research/legal-ai-landscape.md`: **verified** (read from primary statutory/official text), **secondary** (confirmed via official tribunal news/manuals or multiple secondary summaries), **unverified** (portal blocked with HTTP 403/404/timeout in fetcher runs or requires live tribunal credentialing; tracked in the Sandbox Verification Checklist and `TODO(legal)`).

| System | Official Filing API Availability | Accreditation Requirements | Authentication & Signer | Robot / ToS Rules & Enforcement Examples | CAPTCHA & Volume Limits | Chosen ActaZ Channel |
| --- | --- | --- | --- | --- | --- | --- |
| **PJe / MNI (2.2.2 & 3.0)** | **SOAP/WSDL MNI 2.2.2** (`entregarManifestacaoProcessual`) widely deployed; **MNI 3.0** rolling out in newer PJe instances. Availability to *private* lawyers varies by tribunal (**unverified** per tribunal without live WSDL check). | Lei 11.419/2006 Art. 2 (prior Judiciary credentialing); Res. CNJ 185/2013 (PJe governance); tribunal-specific MNI activation (some restrict MNI to public bodies/procuradorias). | ICP-Brasil **A1 or A3**; web UI uses **PJeOffice Pro** (local desktop signer) or cloud A3 desktop companion (BirdID/VIDaaS/SafeID); SSO (`sso.cloud.pje.jus.br`) with optional 2FA; MNI uses CPF/password or mTLS/client cert (**unverified** per tribunal). | Per-tribunal enforcement: **TRT-6** restricts automated queries/robots using lawyer credentials that degrade availability; **TRT-4** blocks above ~1,500 third-party queries/30 days; **TJPB** enforces CAPTCHAs against bots (secondary). | CAPTCHAs on login/petitioning in several TJs/TRTs; per-tribunal session/rate caps and maintenance windows. | **Primary:** MNI 2.2.2/3.0 (`entregarManifestacaoProcessual`) where tribunal permits lawyer credentials.<br>**Secondary:** Controlled browser RPA (lawyer's credentials) where MNI is closed.<br>**Fallback:** Assisted Filing (#212). |
| **PDPJ-Br / Jus.br** | Structuring APIs exist for **court-to-court** integration (Res. CNJ 335/2020; Portal de Serviços `jus.br` expanded by **Res. CNJ 624/2025**, amending Res. CNJ 455/2022). Unified initial & intercurrent petitioning launched on `jus.br` web portal (2025/2026). **No confirmed public filing API for private SaaS** (`docs.pdpj.jus.br` returned HTTP 403 in prior fetcher runs). | Res. CNJ 335/2020 & Res. CNJ 624/2025 (Portal de Serviços); CNJ SCA Corporativo (Portaria CNJ 316/2023, amended by Portaria CNJ 244/2024) and PDPJ-Br public data APIs (Portaria CNJ 316/2024) (**unverified** full text). | **Gov.br Ouro** or **ICP-Brasil digital certificate** (via PJeOffice Pro / cloud A3 bridge) on `jus.br` web portal. | CNJ aims to replace scraping with official APIs (2022 ConJur report, **unverified** as binding ban); Portaria CNJ 316/2023 (SCA Corporativo) & Portaria CNJ 316/2024 (PDPJ-Br data APIs) (**unverified**). | SSO rate limits and anti-bot challenges on `jus.br` portal (**unverified** exact thresholds). | **Primary (when opened):** Official PDPJ-Br/Jus.br filing API if CNJ opens private-lawyer access.<br>**Interim:** Controlled browser RPA only where no CAPTCHA/Gov.br interactive block prevents it.<br>**Fallback:** Assisted Filing (#212). |
| **e-SAJ** (TJSP legacy/transition, TJSC, TJCE, TJAL, TJMS, etc.) | **No public lawyer filing API.** Softplan MNI connectors are court-side / institutional only. | Lei 11.419/2006 Art. 2; per-tribunal lawyer registration on e-SAJ portal. | ICP-Brasil **A1/A3** via **Web Signer** (Softplan browser extension + native host) or CPF/OAB + password for login + certificate for signing. | Tribunal ToS prohibit abusive/high-volume automated traffic; TJSP migrating from e-SAJ to eproc under Res. TJSP 963/2025. | Frequent reCAPTCHA/hCaptcha on search and filing endpoints; strict per-session/IP throttling; PDF size caps (typically 30 MB total / per-file limits vary by TJ). | **Primary:** Controlled browser RPA with lawyer's own credentials (A1 or local desktop agent for Web Signer).<br>**Fallback:** Assisted Filing (#212) immediately on any CAPTCHA or Web Signer block. |
| **eproc** (TRF4, TRF2, TRF6, TJRS, TJSC, TJTO, TJSP rollout, etc.) | **No public lawyer filing API.** MNI endpoints exist for institutional integration (procuradorias, MP, courts). | Lei 11.419/2006 Art. 2; per-tribunal eproc registration + mandatory 2FA enrollment in major courts (TJSP, TJPR, TRF4). | CPF/OAB + password (or ICP-Brasil cert) + **mandatory 2FA (TOTP)** in TJSP/TJPR/TRF4 manuals; signing via password-authenticated session or ICP-Brasil cert depending on tribunal/act. | **TJSP Res. 963/2025 (Arts. 37–39):** Art. 37 defines *"uso inadequado"* (disproportionate computational load) triggering preventive, temporary, total access block (`parágrafo único`); Art. 38 provides STI reactivation and referral to OAB/Corregedoria; Art. 39 tasks the Presidency with automated-query procedures and potential fee-based mass API access (Rec. CNJ 74/2020). | Strict rate caps; TOTP 2FA on login; session expiry; anti-abuse IP/account blocks. | **Primary:** Controlled browser RPA with conservative per-court rate limits and explicit lawyer-approved session/TOTP handoff (never storing/bypassing CAPTCHAs).<br>**Fallback:** Assisted Filing (#212). |
| **Projudi** (TJPR, TJGO, TJAM, TJRO, TJPA, legacy TJBA, etc.) | **No public lawyer filing API.** MNI / WebServices restricted to court-to-court (e.g., TJGO → STJ) or limited public query endpoints. | Lei 11.419/2006 Art. 2; per-tribunal Projudi credentialing. | Login + password + **2FA (TOTP)** (e.g., TJPR) and/or **ICP-Brasil A1/A3** certificate (Java/local signer or browser cert depending on state fork). | State-specific tribunal ToS against abusive traffic and credential sharing; forks differ significantly across TJPR, TJGO, TJAM, etc. | Varies by state fork; CAPTCHAs and strict session timeouts common; small per-file PDF limits. | **Primary:** Controlled browser RPA per major state fork (starting with TJPR/TJGO), using lawyer's own credentials.<br>**Fallback:** Assisted Filing (#212). |
| **STF** (e-STF / Portal de Serviços STF) | **MNI 2.2.2** exists for **courts and public bodies** (remessa de recursos, procuradorias) via formal *convênio*, IP allow-list, and mTLS (**secondary**). **No public filing API for private law firms.** | Formal STF integration agreement for MNI (public bodies only); individual lawyer registration at STF portal with ICP-Brasil cert. | **ICP-Brasil A3** (or A1 where accepted by e-STF) required for authentication and PDF signing (PAdES/CAdES). | STF explicitly restricts scraping of `/processos` (see Spike 0092 & `docs/domain/stf-aggregators.md`); strict availability/security rules. | High-security portal; strict certificate validation; low-volume/high-stakes filings. | **Primary:** **Assisted Filing (#212)** by default (high-stakes appellate filings, strict STF anti-scraping stance).<br>**Optional later:** Local desktop signer agent or official API if STF opens private-lawyer MNI. **No server-side RPA scraping.** |
| **STJ** (Central do Processo Eletrônico — CPE) | **MNI** used for court-to-court remessa and public bodies. **No public filing API for private law firms.** | Individual lawyer credentialing in STJ CPE with ICP-Brasil certificate (and Gov.br options for certain flows). | **ICP-Brasil A3/A1** digital certificate (token/smartcard or cloud A3 bridge) via STJ CPE web interface. | Tribunal security/availability rules; high-stakes appellate filings. | Strict certificate & session checks; PDF formatting/size validation. | **Primary:** **Assisted Filing (#212)** by default.<br>**Optional later:** Controlled browser RPA or local desktop agent only after sandbox/homologation validation and per-act confirmation. |

> **Key takeaway on STF & STJ:** Because appellate filings in STF and STJ are lower volume, legally high-stakes (STJ Súmula 115: *"Na instância especial é inexistente recurso interposto por advogado sem procuração nos autos"*), and STF explicitly bars automated scraping of its portal, ActaZ defaults STF and STJ to **Assisted Filing (#212)** until either an official private-lawyer API is opened or a local desktop signing agent is built.

---

## 2. Market Benchmark & "Parity or Better" Definition

### 2.1 Market Players

| Player | Observed / Documented Flow | Certificate Custody & Access Model | Strengths | Risks & Gaps |
| --- | --- | --- | --- | --- |
| **N3 Wizards** (`n3wizards.com`, fetched 2026-12-10) | Batch and single e-filing, case queries, and custom automation across PJe, eproc, e-SAJ, Projudi, Themis, and Jus.br. Claims API availability (no public API docs found). | Stores client credentials/certificates in a vendor-managed "audited vault"; **RPA inferred** (access method not disclosed publicly). | Broad multi-tribunal coverage; battle-tested batch workflows. | Opaque access method (no public proof of official channel vs. RPA); third-party credential custody outside the firm's direct cryptographic control; no public pricing or SLA. |
| **Thomson Reuters Legal One ("Peticionamento Inteligente")** (product page fetched 2026-12-10) | Add-on with a filing queue, unitary or batch filing in supported launch courts, audit trail, and automatic receipt attachment to the case GED (1,500 credits in top tier). | Vendor-managed execution (exact custody/channel architecture not publicly documented). | Seamless ERP/GED receipt linkage; queue UX for high-volume offices. | Proprietary lock-in; limited launch court matrix; opaque failure/CAPTCHA handling; lacks ActaZ's two-person segregation of duties (ADR 0015). |
| **Judit / Oystr / Projuris (PeticionaMais) / Intelligenti / Intima.ai** (research & snippets) | Automated filing and monitoring bots across PJe, e-SAJ, eproc, Projudi. Projuris PeticionaMais holds certificates in the cloud; Projuris ADV uses local A1; Intelligenti offers RPA filing bots; Judit and Intima.ai accept uploaded A1 (`.pfx`) certificates. | Predominantly **uploaded A1 (`.pfx` + PIN)** stored in vendor cloud + headless browser RPA / MNI where available. | Frictionless unattended/batch execution across fragmented state courts. | High custody risk (copied A1 + PIN lets anyone act as the lawyer); batch filing without per-act human confirmation; some vendors attempt CAPTCHA-solving services or aggressive scraping that triggers court blocks. |

### 2.2 What "Parity or Better" Means for ActaZ

ActaZ achieves **market parity** on court coverage and end-to-end automation (queue → pre-flight → submit → receipt in GED/Vault → deadline workflow update) while delivering **strictly stronger legal, ethical, and security guarantees**:

1. **Per-act human confirmation (`AGENTS.md §5.6`):** No petition is ever signed or submitted autonomously by an LLM agent or unattended batch job without an explicit, logged human confirmation of the exact petition package (CNJ number, target court, document SHA-256 digests, and linked deadline).
2. **Cloud A3 `signHash` preferred; A1 strictly opt-in & revocable:** Unlike market players that default to copying A1 files into a vendor vault, ActaZ prefers Cloud A3 per-act `signHash` (ADR 0056) and gates A1 custody behind explicit firm opt-in + individual lawyer consent + per-firm envelope encryption + immediate purge on revocation.
3. **Zero CAPTCHA solving & zero block circumvention:** ActaZ never integrates third-party CAPTCHA-solving farms, never rotates IPs to evade court rate limits, and never bypasses explicit court blocks (such as TJSP Res. 963/2025 Art. 37 blocks). Any block or CAPTCHA triggers an immediate, safe handoff to **Assisted Filing (#212)**.
4. **Per-court rate limits & operating schedules:** Token-bucket rate limiters per `(tribunal, system)` and optional off-peak scheduling prevent triggering tribunal overload thresholds (e.g., TRT-4/TRT-6/TJSP Res. 963/2025).
5. **Automatic receipt → Vault + `FilingProof` + Deadline Workflow (ADR 0015 & ADR 0047):** Every automated filing captures both the official court protocol receipt PDF and execution screenshots, stores them encrypted in the Vault as a `FilingProof`, links them to the deadline workflow (preserving ADR 0015's two-person double-check), and never auto-mutates statutory fatal dates.
6. **Full append-only audit trail:** Every attempt, confirmation, credential access, failure, and handoff is recorded in append-only tables (`filing_attempts`, `certificate_usage_logs`, `activity_log`) without ever logging credentials, PINs, or sealed-case contents.

---

## 3. Normative Sources Reviewed & Verification Status

| Normative Source | Key Provisions Relevant to Court Filing | Verification Status |
| --- | --- | --- |
| **Lei 11.419/2006** (Electronic Process Law) | **Art. 1º §2º III:** electronic signature via ICP-Brasil or Judiciary registration. **Art. 2º:** prior credentialing with the Judiciary. **Art. 3º:** electronic protocol receipt (*recibo eletrônico de protocolo*). **Art. 10:** filings timely until 24:00 of the last day; system unavailability extends deadline to next business day. | **Verified** (fetched from `planalto.gov.br` 2026-12-02 / 2026-12-10). |
| **MP 2.200-2/2001** (ICP-Brasil) | **Art. 10 §1º:** legal presumption of veracity for ICP-Brasil digital signatures. Exclusive key-control requirements in ITI DOC-ICP norms. | **Partially verified** (Art. 10 verified in ADR 0056; exact exclusive-key-control sub-clauses in ITI DOC-ICP-04/15 marked `TODO(legal)`). |
| **Res. CNJ 185/2013** (PJe) | Establishes PJe governance, mandatory electronic filing rules, certificate requirements, and interoperability directives. | **Unverified full text** (CNJ portal returned HTTP 403/timeout in prior fetcher runs; verify consolidated text in `#81` review). |
| **Res. CNJ 335/2020** (PDPJ-Br) | Establishes the *Plataforma Digital do Poder Judiciário Brasileiro* (PDPJ-Br) as a microservice architecture for courts to integrate structuring services. | **Unverified full text** (`docs.pdpj.jus.br` and CNJ act page returned HTTP 403 in prior fetcher runs; core scope confirmed via CNJ news & Res. 624/2025). |
| **Res. CNJ 624/2025** (amending Res. 455/2022) | Expands the *Portal de Serviços do Poder Judiciário* (`jus.br`) to internal and external users for unified initial and intercurrent petitioning, case queries, and DJEN/Domicílio access. | **Verified** via compiled Res. 455/2022 (Spike 0007) and CNJ publication summary (2026-12-19). |
| **MNI 2.2.2 & MNI 3.0** (`entregarManifestacaoProcessual`, `consultarProcesso`) | National Interoperability Model SOAP/WSDL (2.2.2) and evolved XML/JSON schemas (3.0) for case consultation and filing of initial/incidental petitions. | **Partially verified** (operation names and roles confirmed; tribunal-by-tribunal WSDL URLs, XSDs, and private-lawyer credential acceptance remain **unverified** due to HTTP 403 on PJe wiki / `docs.pdpj.jus.br` — requires Sandbox Verification Checklist below). |
| **TJSP Res. 963/2025** (eproc governance) | **Art. 2º III:** automation principle. **Art. 37:** defines *"uso inadequado"* (disproportionate computational load) subject to preventive, temporary, total block (`parágrafo único`). **Art. 38:** STI reactivation contact and referral to OAB/Corregedoria. **Art. 39:** tasks Presidency with procedures for automated query tools and considering fee-based mass API access (Rec. CNJ 74/2020). | **Secondary** (confirmed from TJSP published summary; verify primary Diário text before enabling TJSP eproc adapter). |
| **Portaria CNJ 316/2023** (SCA Corporativo) & **Portaria CNJ 316/2024** (PDPJ-Br data APIs) | Two distinct acts: **Portaria 316/2023** (amended by Portaria 244/2024) governs corporate identity/access management on CNJ SCA Corporativo; **Portaria 316/2024** governs consolidated public judicial data/*datalake* APIs under PDPJ-Br. | **Unverified** full text (exact texts blocked/not retrieved; queued for `#81` review). |
| **EOAB (Lei 8.906/1994), CED & OAB Provimentos** | Personal and non-transferable nature of the lawyer's digital certificate and court credentials; STJ Súmula 115 (signature must match lawyer with valid *procuração*). | **Secondary / `TODO(legal)`** (exact CED articles and current CFOAB electronic petitioning provimento number to be verified in `#81`). |

> **Transparency note on prior fetcher blocks:** Official endpoints `docs.pdpj.jus.br`, the CNJ PJe wiki (`docs.pje.jus.br`), and several `atos.cnj.jus.br` PDFs returned HTTP 403 or timed out during automated research fetches (2026-12-10). Rather than guessing undocumented parameters, all unverified MNI WSDL/XSD fields and tribunal-specific authentication quirks are isolated in the **Sandbox Verification Checklist** (§4) and must be confirmed against a real homologation endpoint before any production adapter is enabled.

---

## 4. Sandbox-Only PoC Plan (Throwaway Validation Protocol)

Production court filing starts **only** in the follow-up implementation issue(s) after ADR 0079 and `#212` land. Before enabling any real court adapter, engineering runs a strictly isolated, throwaway sandbox validation:

### 4.1 Hard Rules
- **Never target production court endpoints** during PoC or automated CI tests.
- **Never use real client data, real CNJ case numbers, or real lawyer production credentials/certificates.**
- **CI tests (`make test`) never touch the network** (`src/testing.rs` rule): all automated tests run against `FakeCourtFiler` and a local MNI SOAP/HTTP mock server with recorded, anonymized fixtures.

### 4.2 Sandbox Verification Checklist
1. **Local MNI 2.2.2 / 3.0 SOAP Mock:**
   - Stand up a local mock WSDL endpoint implementing `entregarManifestacaoProcessual` and `consultarProcesso` using the official CNJ MNI 2.2.2 XSD.
   - Verify Rust XML/MTOM serialization of a PDF/A petition + attachments, SHA-256 verification, timeout handling, and idempotent retry behavior (never double-filing on network timeout without checking protocol receipt first).
2. **PJe Homologation / Training Environment (`pje-treinamento` / tribunal homologation):**
   - Using a **test certificate** (self-signed or tribunal-issued homologation credential) on a public PJe training instance, verify:
     - Whether private-lawyer credentials can invoke MNI `entregarManifestacaoProcessual` directly or are restricted to institutional accounts.
     - Exact SOAP fault codes for invalid CNJ number, oversized PDF, missing *tipoDocumento*, and session expiry.
     - Exact receipt structure (`recibo` / `numeroProtocolo` / timestamp) returned on success.
3. **Headless Browser RPA Dry-Run (PJe Training / Local HTML Fixture):**
   - Validate headless browser worker isolation (ephemeral browser context per filing attempt, zero persistent profile/cookies across tenants, zero disk writes of plaintext sealed PDFs).
   - Validate screenshot capture on pre-submit confirmation, receipt page, and error states.
   - Validate **CAPTCHA / block detector**: confirm that encountering a CAPTCHA element (`g-recaptcha`, `h-captcha`, `cf-turnstile`, image challenge) or HTTP 403/429 immediately aborts the attempt, marks status `handoff_required`, and routes the lawyer to **Assisted Filing (#212)** without attempting to solve or retry.
4. **MNI `consultarProcesso` *Ciência* Safety Check:**
   - Verify on the training environment that calling `consultarProcesso` with `movimentos = true`, `incluirCabecalho = true`, `incluirDocumentos = false` returns case metadata and movement history **without** marking any pending intimation as *lida*/*ciente*.

---

## 5. Certificate Custody Comparison & Binding Rules

| Criterion | Option 1: Cloud A3 per-act `signHash` (CSC API) — **Preferred** | Option 2: Firm-Opted-In A1 Custody (KMS/Envelope) — **Allowed (Conditional)** | Option 3: Local Firm Desktop Agent — **Deferred Follow-Up** |
| --- | --- | --- | --- |
| **Providers / Mechanism** | BirdID (Soluti), VIDaaS (Valid), SafeID (Safeweb) via CSC API (`/credentials/authorize`, `/signatures/signHash`). | Lawyer's `.pfx`/`.p12` + PIN uploaded into ActaZ's per-firm encrypted credential vault. | Lightweight native binary installed on firm workstation talking to local OS keystore / PKCS#11 USB token (A3) or local A1. |
| **Key Exposure** | **Zero.** Private key stays inside the PSC's accredited HSM; only SHA-256/SHA-384 digest leaves ActaZ. | **Server-side ephemeral decryption.** Decrypted in memory only during an approved signing/mTLS/browser act, then zeroized (`zeroize` crate). | **Zero on ActaZ servers.** Private key and PIN never leave the firm's machine. |
| **Court Compatibility** | High for PDF signing (PAdES) + MNI payload signing; **limited** for browser portals that require local PJeOffice Pro / Web Signer unless paired with a desktop bridge. | **Highest** for server-side MNI mTLS and headless browser RPA across PJe, e-SAJ, eproc, and Projudi. | **High** for physical A3 tokens and portals requiring local signers (Web Signer, PJeOffice Pro), but requires workstation online & running. |
| **UX & Latency** | Mobile push/biometric approval per act (5–20 s). | Seamless after in-app per-act confirmation (and optional re-auth/2FA). | Requires desktop agent installation, OS maintenance, and active workstation. |
| **OAB / Ethical Risk** | **Lowest** — lawyer keeps sole cryptographic control (SCAL2) on every signature. | **Moderate** — requires strict opt-in, explicit lawyer consent, per-act confirmation, and revocation/purge controls (queued for `#81` OAB review). | **Low** — key stays physically with the lawyer/firm. |
| **Sealed Cases (Art. 189 CPC)** | **Safe** (hash-only to PSC; plaintext stays in Vault until transmitted to the authorized target court). | **Safe** (plaintext stays inside ActaZ encrypted infrastructure except when transmitted to the authorized target court portal/MNI). | **Safe** (plaintext stays between ActaZ Vault, the firm workstation, and the authorized target court). |
| **ActaZ Decision** | **Preferred default** wherever the lawyer has Cloud A3 and the channel supports hash signing. | **Allowed** under ADR 0079's binding custody rules (firm opt-in + lawyer consent + envelope encryption + `sealed:rotate-keys` + immediate purge + full audit). | **Planned follow-up issue** in M10 for physical A3 token holders and zero-cloud-custody firms. |

### Binding A1 Custody Controls (Detailed in ADR 0079)
1. **Two-gate opt-in:** Disabled globally per firm by default. Requires (a) firm Administrator enabling `court_filing_a1_custody_enabled` with an explicit liability acknowledgement, AND (b) the individual lawyer explicitly consenting to upload their own A1 certificate (no admin may upload another lawyer's personal e-CPF without that lawyer's authenticated consent).
2. **Per-firm envelope encryption:** `.pfx`/`.p12` bytes and PIN are encrypted with a fresh random 256-bit DEK using AES-256-GCM, with GCM AAD bound to `(firm_id, credential_id, user_id, purpose)` (matching ADR 0047's pattern), and the DEK is wrapped with a domain-separated KEK derived from `APP_KEY` (or external KMS when configured).
3. **Key rotation:** Covered by `sealed:rotate-keys` (`APP_PREVIOUS_KEYS` supported) so DEK wrapping rotates cleanly without re-uploading certificates.
4. **Memory & log hygiene:** Never logged, never flashed in sessions (`dont_flash`), never returned to the frontend (write-only after upload; UI shows only CN, OAB/CPF masked, issuer, serial, expiry, and status), and zeroized in memory immediately after use.
5. **Instant revocation & purge:** The lawyer or firm Administrator can revoke at any time; revocation immediately hard-deletes the ciphertext and wrapped DEK (`actaz.erasure = 'on'`) and appends a `revoked` row to the append-only `certificate_usage_logs`.
6. **Per-use audit:** Every decrypt/sign/auth event appends an immutable row to `certificate_usage_logs` (`firm_id`, `credential_id`, `user_id`, `filing_attempt_id`, `action`, `outcome`, `created_at`) — never key material, PINs, or sealed case titles.

---

## 6. Partner / Sub-Processor Evaluation (N3 Wizards & Similar Vendors)

External filing vendors (N3 Wizards, Projuris, Intelligenti, etc.) are evaluated strictly against the **five mandatory clauses** in [`docs/domain/stf-aggregators.md`](../domain/stf-aggregators.md) plus ActaZ's filing guardrails:

| # | Mandatory Clause / Gate | N3 Wizards Assessment (Public Info, 2026-12-10) | Status |
| --- | --- | --- | --- |
| 1 | **Sub-processor DPA (LGPD Art. 39):** acts solely on ActaZ's documented instructions. | Not publicly published; requires negotiated B2B contract. | **Unverified / Blocker** |
| 2 | **Lawful origin & official channel guarantee:** express warranty of no ToS breach, no unauthorized access, and **official court channels only** (no undisclosed RPA/CAPTCHA bypass). | Public site claims multi-court automation & APIs, but does **not** disclose whether filing uses official APIs or RPA. | **Not met (RPA inferred)** |
| 3 | **Ban on data/portfolio reuse:** no profiling, resale, or sharing of case numbers, petitions, or client data. | Requires explicit contractual clause. | **Unverified / Blocker** |
| 4 | **Incident notification (24–48 h) & deletion on termination** (LGPD Arts. 46 & 48). | Requires explicit contractual clause. | **Unverified / Blocker** |
| 5 | **Firm subcontracting authorization:** ActaZ's firm contract names the vendor category and purpose. | Controlled by ActaZ ToS update before any partner launch. | **Pending** |
| 6 | **Per-act lawyer confirmation & non-custodial signing** (`AGENTS.md §5.6`, ADR 0056). | N3 Wizards uses a vendor-managed credential vault; unclear whether per-act lawyer confirmation + Cloud A3 `signHash` is supported. | **Unverified / Blocker** |

**Verdict:** **Do not integrate N3 Wizards or any third-party filing partner in the initial M10 rollout.** Build ActaZ's own `CourtFiler` adapters (MNI + controlled RPA + Assisted Filing fallback) first so ActaZ owns the security boundary, sealed-case confidentiality, and per-act confirmation guarantees. A partner adapter may only be reconsidered later behind `CourtFiler` if the vendor signs all five clauses, proves official-channel execution, and supports per-act human confirmation without holding sealed-case plaintext outside LGPD controls.

---

## 7. Read-Only PJe MNI `consultarProcesso` as a Monitoring Source Candidate

Research (`docs/research/legal-ai-landscape.md §4.1`) identified PJe MNI 2.2.2 `consultarProcesso` (using the lawyer's own credential) as a candidate complement to Judit (`ProcessDataSource`, ADR 0073) for PJe courts.

### 7.1 Architectural Fit
- Plugs behind ADR 0073's existing `ProcessDataSource` trait (`src/services/process_monitoring/`) as an opt-in `PjeMniProcessDataSource` adapter.
- Uses the lawyer's own authenticated credential (from ADR 0079's credential vault) directly against the tribunal's MNI endpoint — **no third-party commercial aggregator receives the CNJ number**, which reduces third-party processor exposure compared to Judit.
- **Movements never create deadlines** (ADR 0011, ADR 0073 §7): imported movements stay informational (`nova` / `lida` / `triada`) and never touch the deterministic deadline engine.

### 7.2 Mandatory *Ciência* Avoidance Rules (ADR 0020 Alignment)
Under **Res. CNJ 455/2022 Art. 20** and **Lei 11.419/2006 Art. 5º**, accessing the full content (*inteiro teor*) of an electronic intimation via an authenticated lawyer credential can legally register ***ciência*** and immediately start a procedural deadline. Therefore, any future `PjeMniProcessDataSource` MUST enforce the following invariants by construction (verified by unit tests against a fake MNI client, mirroring ADR 0020):

1. **Metadata and movements only:** Every automated `consultarProcesso` request MUST hard-code:
   - `incluirCabecalho = true`
   - `movimentos = true`
   - `incluirDocumentos = false` (NEVER request document binaries or `inteiro teor` in a background sweep).
2. **Never call `consultarAvisosPendentes` / `consultarTeorComunicacao` in background jobs:** Pending-intimation endpoints that open or acknowledge communications are strictly forbidden in automated monitoring.
3. **Whitelisted response parser:** Deserialize only case header metadata and movement summaries (`dataHora`, `codigoNacional`, `descricao`); discard any unexpected document payloads or links.
4. **Per-tribunal rate caps & sealed-case rule:** Enforce conservative per-tribunal caps (well below TRT-4's ~1,500/30-day threshold) and keep sealed-case monitoring governed by ADR 0073's amendment (disabled until explicitly approved by owner & legal in `#204`).
5. **Sandbox proof required:** Must pass the Sandbox Verification Checklist (§4.2 item 4) confirming zero *ciência* side effects on a PJe training instance before production enablement.

---

## 8. Legal Questions for `#81` Final Review (`TODO(legal)`)

Per `AGENTS.md §6` and `docs/owner-decisions.md`, these questions do **not** block engineering, but are queued for the next `#81` Gemini legal-review round and final counsel review:

1. **OAB / EOAB / CED & Personal Certificate Custody:** Under Lei 8.906/1994 (EOAB), the *Código de Ética e Disciplina* (CED), and the applicable CFOAB electronic petitioning *Provimento*, what specific disclosures, consent wording, and technical controls are required for a SaaS platform to hold an opted-in lawyer's ICP-Brasil A1 (`.pfx` + PIN) encrypted per firm solely for executing lawyer-confirmed filings? Does per-act confirmation with full audit satisfy the personal-responsibility duty?
2. **STJ Súmula 115 & Signer Attribution:** Confirm that ActaZ's pre-flight check requiring the confirming lawyer to match the certificate holder (and flagging whether the lawyer is listed as constituted counsel on the case) adequately mitigates Súmula 115 STJ risks.
3. **Court ToS & CNJ Governance (Res. CNJ 185/2013, 335/2020, 624/2025, Portarias CNJ 316/2023 & 316/2024, TJSP Res. 963/2025):** Verify the consolidated official text of CNJ Res. 185/2013, Res. 335/2020, Portarias CNJ 316/2023 and 316/2024, and TJSP Res. 963/2025 Arts. 37–39 to confirm that low-volume, lawyer-authenticated, human-confirmed filing automation (with zero CAPTCHA bypass and per-court rate limits) complies with tribunal availability rules.
4. **MNI 2.2.2 / 3.0 *Ciência* Side Effects:** Confirm whether PJe MNI `consultarProcesso` with `incluirDocumentos = false` is guaranteed under CNJ/PJe rules never to register *ciência* of pending intimations across all PJe versions.
5. **LGPD Lawful Basis & Retention for Certificate Vault:** Confirm the LGPD lawful basis (Art. 7º V / VI) and retention/purge rules for `certificate_usage_logs` (proposed: 5 years after the linked case's final archiving or 5 years after the operation, matching ADR 0020's audit trail, while the `.pfx`/PIN ciphertext itself is purged immediately on revocation).

---

## 9. Proposed Follow-Up Implementation Issues (Milestone M10)

All implementation issues below plug into `#212`'s `CourtFiler` trait, petition package, human confirmation flow, and `FilingProof`/Vault receipt capture:

1. **M10-1 (First bot executor — Core + PJe): `Certificate Custody Vault (Cloud A3 + Opt-In A1) and PJe CourtFiler (MNI 2.2.2/3.0 + Controlled Browser RPA)`**
   - Implements the per-firm encrypted `filing_credentials` / A1 custody vault (firm opt-in, lawyer explicit consent, AES-256-GCM + AAD envelope encryption, `sealed:rotate-keys` coverage, instant revocation & purge, append-only `certificate_usage_logs`).
   - Integrates Cloud A3 per-act `signHash` (CSC API) as the preferred signer and opt-in A1 as secondary.
   - Implements `PjeMniCourtFiler` (MNI 2.2.2/3.0 `entregarManifestacaoProcessual` behind `#212`'s `CourtFiler` trait) and `PjeBrowserCourtFiler` (ephemeral headless browser RPA with per-court rate limiter, screenshot + receipt → `FilingProof`/Vault, CAPTCHA/block detection → automatic fallback to Assisted Filing `#212`).
   - Tested exclusively against local MNI mocks and fake browser fixtures (zero network in `make test`).
2. **M10-2: `CourtFiler Adapters for eproc and e-SAJ (Controlled Browser RPA + 2FA/TOTP Handoff)`**
   - Adds `EprocCourtFiler` (respecting TJSP Res. 963/2025 rate caps and explicit lawyer TOTP handoff) and `EsajCourtFiler` (with immediate CAPTCHA/Web Signer fallback to `#212`).
3. **M10-3: `CourtFiler Adapter for Projudi (State-Fork Profiles: TJPR, TJGO)`**
   - Adds configurable state-fork browser automation profiles for Projudi (starting with TJPR and TJGO) with automatic fallback to `#212`.
4. **M10-4: `Local Firm Desktop Signer Agent (Physical A3 USB Token & Zero-Cloud-Custody Bridge)`**
   - Adds an optional local desktop agent (Windows/macOS/Linux) that pairs with ActaZ via short-lived per-act challenges so private keys on physical A3 tokens (or local A1) never leave the firm's workstation; also unlocks assisted/automated signing for STF, STJ, and Web Signer / PJeOffice Pro flows.
5. **M10-5: `Read-Only PJe MNI ProcessDataSource (consultarProcesso with Strict Ciência Guard)`**
   - Adds `PjeMniProcessDataSource` behind ADR 0073's `ProcessDataSource` trait with compile-time/test-enforced `incluirDocumentos = false` and zero intimation-opening calls (ADR 0020 alignment).

---

## 10. Sources

- Lei nº 11.419/2006 (Electronic Process Law): `https://www.planalto.gov.br/ccivil_03/_ato2004-2006/2006/lei/l11419.htm` (verified)
- MP nº 2.200-2/2001 (ICP-Brasil): `https://www.planalto.gov.br/ccivil_03/mpv/antigas_2001/2200-2.htm` (partially verified, see ADR 0056)
- Lei nº 8.906/1994 (EOAB): `https://www.planalto.gov.br/ccivil_03/leis/l8906.htm` (verified)
- Res. CNJ nº 185/2013, Res. CNJ nº 335/2020, Res. CNJ nº 455/2022 & nº 624/2025, Portarias CNJ nº 316/2023 & nº 316/2024: `https://atos.cnj.jus.br/` and `https://docs.pdpj.jus.br/` (Res. 455/624 verified/secondary; others HTTP 403/timeout in prior fetcher runs, see §3)
- CNJ PJe / MNI documentation: `https://docs.pje.jus.br/` (HTTP 403/unverified per tribunal, see §4)
- TJSP Resolução nº 963/2025 (eproc): `https://www.tjsp.jus.br/` (secondary summary; verify primary Diário text)
- Market references: N3 Wizards (`https://n3wizards.com`), Thomson Reuters Legal One ("Peticionamento Inteligente"), Judit, Oystr, Projuris, Intelligenti, Intima.ai (see `docs/research/legal-ai-landscape.md` §6).
