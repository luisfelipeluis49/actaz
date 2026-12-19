# ADR 0056: ICP-Brasil A3 Signing in a Cloud Multi-Tenant App

- **Status:** Proposed
- **Date:** 2026-12-06
- **Issue:** [#9](https://github.com/luisfelipeluis49/actaz/issues/9)
- **Related:** [ADR 0047](0047-vault.md) (Vault), [ADR 0050](0050-agent-plan-approval.md) (Agent plan approval), [AGENTS.md §5](../../AGENTS.md)

## Context

ICP-Brasil A3 certificates store their private keys on tamper-resistant cryptographic hardware—either physical USB tokens/smartcards on the lawyer's machine or Hardware Security Modules (HSMs) operated by an accredited Trust Service Provider (*Prestador de Serviço de Confiança*, PSC). Because a multi-tenant cloud application like ActaZ cannot read a user's local USB token directly, the GED module (Law 12.682/2012, Decree 10.278/2020, MP 2.200-2/2001, Law 14.063/2020) needs an architecture that lets lawyers sign contracts and legal documents with their own ICP-Brasil certificates without compromising private keys, tenant isolation, or sealed-case confidentiality.

Per `AGENTS.md §5.6` and [ADR 0050](0050-agent-plan-approval.md), **agents must never sign**: every signature is an explicit, auditable human action. Additionally, while court-filing integration (PJe, e-SAJ, Projudi) is out of scope for this spike, the chosen architecture must not block or conflict with how lawyers use their certificates in court portals.

---

## Legal & Technical Baseline

| Norm / Standard | Role in ActaZ | Source (accessed 2026-12-06) |
| --- | --- | --- |
| **MP 2.200-2/2001 (Art. 10, §1º e §2º)** | Establishes ICP-Brasil; §1º grants legal presumption of veracity to ICP-Brasil signatures; §2º allows other electronic means if accepted by the parties as valid. | [Planalto MP 2.200-2/2001](https://www.planalto.gov.br/ccivil_03/mpv/antigas_2001/2200-2.htm) |
| **Law 14.063/2020** | Classifies electronic signatures into **Simples**, **Avançada** (e.g. Gov.br Prata/Ouro), and **Qualificada** (ICP-Brasil). | [Planalto Lei 14.063/2020](https://www.planalto.gov.br/ccivil_03/_ato2019-2022/2020/lei/l14063.htm) |
| **Law 12.682/2012 & Decree 10.278/2020** | Governs digitization with legal equivalence to paper originals; requires ICP-Brasil signature, PAdES-class integrity, mandatory metadata, and long-term preservation (timestamping). | [Planalto Lei 12.682/2012](https://www.planalto.gov.br/ccivil_03/_ato2011-2014/2012/lei/l12682.htm), [Planalto Decreto 10.278/2020](https://www.planalto.gov.br/ccivil_03/_ato2019-2022/2020/decreto/d10278.htm) |
| **ITI DOC-ICP-15** | Defines ICP-Brasil digital signature standards: **PAdES** (PDF), **CAdES** (CMS / `.p7s`), and **XAdES** (XML), verifiable at ITI's official validator. | [ITI Legislação](https://www.gov.br/iti/pt-br/assuntos/legislacao/documentos-principais), [Validar ITI](https://validar.iti.gov.br/) |
| **CSC API Specification** | Open REST standard by the Cloud Signature Consortium for remote HSM signing (`/info`, `/credentials/list`, `/credentials/authorize`, `/signatures/signHash`). | [CSC API Specifications](https://cloudsignatureconsortium.org/resources/download-api-specifications/) |

---

## Options Comparison

### 1. Cloud / Remote ICP-Brasil A3 Certificates (PSCs)
Providers such as **BirdID** (Soluti), **VIDaaS** (Valid / IntegraICP), and **SafeID** (Safeweb) host the lawyer's A3 key in an accredited cloud HSM and expose OAuth 2.0 + REST / CSC-compatible APIs.
- **Validity:** Qualificada (ICP-Brasil A3).
- **Formats & LTV:** Supports **PAdES** and **CAdES**; `signHash` lets ActaZ assemble the PDF/CMS container locally and attach an RFC 3161 timestamp (*carimbo do tempo*) + `/DSS` revocation data for PAdES-LTV.
- **UX:** No USB token or browser extension required. User clicks "Assinar" in ActaZ, authorizes via push/biometrics/OTP on their smartphone app, and the signature completes.
- **Cost (BRL):** Individual cloud A3 certificates for lawyers typically cost ~R$ 120–180/year (1-year e-CPF; entry/limited plans from ~R$ 49,90–95,00) via accredited RAs. **B2B API / integrator transaction fees** for BirdID Pro, VIDaaS/IntegraICP, and SafeID are **unverified** (require direct commercial quote).
- **API Maturity & Sandbox:** Mature REST/OAuth 2.0 APIs; sandbox/homologation credentials available after partner onboarding.
- **Lock-in & LGPD:** Low lock-in when using CSC `signHash` (only the SHA-256/SHA-384 digest leaves ActaZ—plaintext contracts and sealed-case documents stay in ActaZ's Vault).

### 2. Local Desktop Signing Agent / Browser Bridge for Physical A3 Tokens
Tools such as **Lacuna Web PKI** (paired with **Rest PKI Core** or a custom backend) use a browser extension + native desktop host to talk to local USB tokens/smartcards via PKCS#11 / Windows CSP.
- **Validity:** Qualificada (ICP-Brasil A3).
- **Formats & LTV:** Full **PAdES**, **CAdES**, and **LTV** support via Rest PKI Core / PKI SDK.
- **UX:** Requires installing a browser extension and native component on every workstation; works poorly on mobile/tablets and locked-down corporate browsers.
- **Cost (BRL):** Lacuna Web PKI is free on `localhost` for development; cloud transactional plans start around **R$ 200/month** minimum consumption (with an initial free trial block, e.g. 150 transactions), while on-premises server licenses and exact per-signature tiers are **unverified** (custom commercial quote).
- **API Maturity & Sandbox:** Very mature in Brazil; `localhost` dev mode + cloud sandbox available.
- **Lock-in & LGPD:** Moderate lock-in to Lacuna's client SDK/license key; supports hash-only flows so documents need not leave ActaZ if self-hosted or hash-integrated.

### 3. Provider-Hosted Signing Platforms via API (Clicksign, D4Sign, ZapSign)
External e-signature SaaS platforms manage the signing room, multi-party notifications, and ICP-Brasil A3/A1 orchestration via REST APIs and webhooks.
- **Validity:** Supports Simples, Avançada, and Qualificada (ICP-Brasil A1/A3—often requiring Web PKI on the signer's browser for physical A3).
- **Formats & LTV:** Provider-managed PAdES/LTV (exact per-plan LTV/TSA guarantees for external API callers are **unverified** without checking each contract).
- **UX:** Redirects or embeds an external signing UI; convenient for multi-party client/counterparty signing, less seamless for internal lawyer-only signatures.
- **Cost (BRL):**
  - **Clicksign:** API from Start plan (**R$ 69/month**, 5 users); Plus **R$ 99/month**; Automação **R$ 135/month** (per-ICP-Brasil-signature surcharges on high-volume/API tiers **unverified**).
  - **D4Sign:** Básico **R$ 39,90/month**, Avançado **R$ 59,90/month**, Profissional **R$ 79,90/month** (unlimited users; API access and ICP-Brasil A3 surcharge details **unverified**).
  - **ZapSign:** API from Equipe plan (**R$ 69,90/month** for 20 docs/month, or ~R$ 49,90/month annual); ICP-Brasil certificate signatures carry an operational surcharge around **R$ 0,50/signature** in standard plans.
- **API Maturity & Sandbox:** High maturity, REST + webhooks, sandbox environments available.
- **Lock-in & LGPD:** High lock-in and **high LGPD/confidentiality impact**—the full plaintext PDF must be uploaded to the third-party platform, making this **unsuitable for sealed cases** (`is_sealed = true`, Art. 189 CPC) or sensitive firm documents.

### 4. A1 Software Certificates Stored by ActaZ
Uploading a firm's or lawyer's `.pfx`/`.p12` (A1) certificate and password into ActaZ, encrypted at rest with `APP_KEY` (similar to Vault key wrapping in [ADR 0047](0047-vault.md)).
- **Validity:** Qualificada (ICP-Brasil A1, 1-year validity).
- **Formats & LTV:** Full **PAdES** / **CAdES** + **LTV** in pure Rust (e.g. `pdf_signer`, `underskrift`, RustCrypto `cms`).
- **UX:** Frictionless one-click approval in ActaZ (with re-authentication / 2FA).
- **Cost (BRL):** No per-signature API fee; firm pays only for its A1 certificate (~R$ 150–250/year, **unverified** exact market range) and an optional TSA (*Carimbo do Tempo*) subscription.
- **Acceptability:** **Not acceptable as a replacement for a lawyer's personal A3 (e-CPF)** because storing a lawyer's personal private key in a multi-tenant cloud server undermines sole-control guarantees and increases liability if the server is compromised. **Acceptable only as an optional, explicit firm-level e-CNPJ** for automated/organizational seals (e.g., GED digitization receipts under Decree 10.278/2020) with strict admin controls and human approval.

### 5. Simple / Advanced Electronic Signatures (Law 14.063/2020) as Fallback
Using non-ICP-Brasil electronic signatures: **Gov.br Avançada** (Prata/Ouro) or an ActaZ-native **Simple/Advanced** audit-backed signature (OTP/email/2FA + IP/timestamp/SHA-256 evidence).
- **Validity:** **Simples** or **Avançada** (valid for most private contracts under MP 2.200-2/2001 Art. 10 §2º and Law 14.063/2020, but **not** accepted where *Qualificada* / ICP-Brasil is required by law or court rules).
- **Formats & LTV:** Gov.br API signs SHA-256 hashes in PKCS#7/PDF; however, **Gov.br's official API** requires Login Único integration and, under Portaria SGD/MGI nº 7.076/2024, production access is generally restricted to official public-sector domains (`.gov.br`, `.jus.br`, etc.), making it **unavailable for private SaaS ERPs**. An ActaZ-native Simple/Advanced fallback embeds a cryptographic audit page + SHA-256 hash into the PDF.
- **Cost (BRL):** R$ 0 per signature for ActaZ-native Simple/Advanced fallback.
- **Lock-in & LGPD:** Zero external lock-in; all data stays inside ActaZ.

### Summary Comparison Table

| Option | Validity (Law 14.063) | PAdES / CAdES + LTV | UX | Published Cost (BRL) | Sandbox / API | Lock-in | LGPD / Sealed Cases |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **1. Cloud A3 PSCs** (BirdID, VIDaaS, SafeID) | Qualificada | Yes (via `signHash` + Rust PAdES + TSA) | Mobile push / biometrics | ~R$ 120–180/yr user cert; B2B API fees **unverified** | Mature OAuth/REST/CSC; sandbox via partner onboarding | Low (CSC standard) | **Best** (hash-only; plaintext stays in Vault) |
| **2. Local A3 Bridge** (Lacuna Web PKI) | Qualificada | Yes | Browser ext + native app | Cloud from ~R$ 200/mo; on-prem **unverified** | Mature; free `localhost` dev + cloud sandbox | Moderate | Good (supports hash-only) |
| **3. Hosted Platforms** (Clicksign, D4Sign, ZapSign) | Simples / Avançada / Qualificada | Provider-managed (details **unverified**) | External signing room | R$ 39,90–135+/mo (+ ~R$ 0,50/ICP sig on ZapSign) | Mature REST + webhooks + sandbox | High | **Poor for sealed cases** (uploads full PDF) |
| **4. Stored A1 (`.pfx`)** | Qualificada (A1) | Yes (pure Rust) | One-click + 2FA | R$ 0 API fee (TSA cost **unverified**) | N/A (internal) | None | Acceptable **only** for firm e-CNPJ, **not** personal e-CPF |
| **5. Simple / Advanced Fallback** | Simples / Avançada | Audit trail + hash (Gov.br API restricted to `.gov.br`) | Email/OTP in ActaZ | R$ 0 (ActaZ-native) | N/A (internal) | None | **Best** (all data stays in ActaZ) |

*Sources (all accessed 2026-12-06):* [BirdID / Soluti IdTech](https://idtech.soluti.com.br/), [Valid Certificadora](https://validcertificadora.com.br/), [Safeweb](https://www.safeweb.com.br/), [Lacuna Docs](https://docs.lacunasoftware.com/), [Clicksign Developers](https://developers.clicksign.com/), [D4Sign API](https://docapi.d4sign.com.br/), [ZapSign Docs](https://docs.zapsign.com.br/), [Manual Assinatura Gov.br](https://manual-integracao-assinatura-eletronica.servicos.gov.br/), [pdf_signer crate](https://docs.rs/pdf_signer/latest/pdf_signer/), [underskrift crate](https://docs.rs/underskrift/latest/underskrift/).

---

## Court-Filing Needs (PJe, e-SAJ, Projudi)

Court-filing integration is out of scope for this spike, but GED signing choices must remain compatible with Brazilian court portals:
- **PJe (`PJeOffice Pro`):** CNJ's desktop signer reads certificates from the OS certificate store / PKCS#11 ([PJe Portal](https://www.pje.jus.br/), accessed 2026-12-06).
- **e-SAJ (`Web Signer` / `SAJ Signer`) & `Projudi`:** Rely on local browser/desktop signers accessing the OS/hardware keystore.
- **Cloud A3 Compatibility:** BirdID, VIDaaS, and SafeID provide desktop companion apps (e.g., DesktopID / BirdID Desktop) that project the cloud A3 certificate into the local OS store after mobile authorization, allowing lawyers to use the **same** cloud A3 certificate in both ActaZ and PJeOffice Pro / e-SAJ. However, individual courts (TJs/TRTs/TRFs) occasionally enforce local-token restrictions or experience plugin quirks, so ActaZ must never forbid physical A3 tokens and must keep Vault documents exportable as standard PDF/PAdES files for manual or future automated court filing.

---

## Security Analysis

1. **Key & PIN Custody:** For A3 (cloud or physical), private keys and PINs **never** touch ActaZ's servers, logs, or database. Cloud A3 keys remain in the PSC's HSM; physical A3 keys remain on the USB token/smartcard.
2. **What ActaZ Must Never Store:** Personal A3 private keys, PINs/PUKs, OTP seeds, or unconstrained long-lived signing tokens. OAuth access/refresh tokens for PSCs must be scoped strictly to `(firm_id, user_id)`, encrypted at rest with `APP_KEY` (same AEAD pattern as [ADR 0047](0047-vault.md)), and revocable immediately.
3. **Human-Only Per-Signature Authorization (`AGENTS.md §5.6`):** LLM agents may draft documents or propose a `SignatureRequest` (analogous to [ADR 0050](0050-agent-plan-approval.md)), **never** initiate or approve a cryptographic signature. Every signing operation requires:
   - An authenticated human session in ActaZ with explicit confirmation of document title + SHA-256 digest.
   - Out-of-band SCAL2-style authorization on the lawyer's PSC mobile app (or local PIN prompt for physical A3) bound to the exact hash.
4. **Hash-Only Privacy & Sealed Cases:** For all `CloudCscSigner` flows, ActaZ computes the PDF `/ByteRange` SHA-256/SHA-384 digest in Rust and sends **only the hash** (`signHash`) to the PSC. Plaintext PDFs—especially for `is_sealed = true` cases (Art. 189 CPC)—never leave ActaZ. Provider-hosted platforms (Option 3) must be blocked for sealed-case documents.
5. **Audit Trail & Revocation:** Append-only `signature_events` + `activity_log` record `firm_id`, `user_id`, `vault_document_id`, `provider`, `pre_sign_sha256`, `post_sign_sha256`, `certificate_serial`, `tsa_timestamp`, and `status`—never keys, PINs, or sealed-case titles. Signing verifies CRL/OCSP status and embeds `/DSS` + RFC 3161 timestamp for PAdES-LTA.
6. **Tenant Isolation:** Every signing credential, request, and event carries `firm_id` and enforces policies returning `404` on cross-firm access.

---

## Decision (Recommended Architecture)

### 1. Provider-Agnostic `Signer` Abstraction in Rust

Create a `src/services/signing/` module with a `Signer` trait that decouples **PDF/PAdES container assembly** (handled inside ActaZ in Rust, e.g. via `pdf_signer` or `underskrift`) from **digest signing**:

```rust
pub enum SigningKind {
    QualifiedCloudA3,   // CSC / PSC OAuth (BirdID, VIDaaS, SafeID)
    QualifiedLocalA3,   // Browser/desktop bridge (Lacuna Web PKI)
    QualifiedFirmA1,    // Explicit opt-in firm e-CNPJ only
    AdvancedFallback,   // Law 14.063/2020 audit-backed fallback
}

pub trait Signer: Send + Sync {
    fn kind(&self) -> SigningKind;
    async fn begin_authorization(&self, ctx: &SignContext, digest: &[u8]) -> Result<AuthChallenge, SignError>;
    async fn sign_hash(&self, ctx: &SignContext, auth_proof: &AuthProof, digest: &[u8]) -> Result<RawSignature, SignError>;
}
```

### 2. Text Flow Diagram (Cloud A3 `signHash` PAdES Flow)

```text
[Lawyer (Browser)]          [ActaZ Rust Backend + Vault]           [PSC (BirdID / VIDaaS / SafeID)]
       |                                  |                                        |
       |-- 1. Click "Assinar (A3)" ------>|                                        |
       |                                  |-- 2. Decrypt Vault PDF, build PAdES    |
       |                                  |      placeholder & compute SHA-256     |
       |                                  |-- 3. POST /credentials/authorize ----->|
       |<-- 4. Redirect / Push prompt ----|<----- (OAuth / push challenge) --------|
       |                                  |                                        |
       |-- 5. Approve on PSC mobile app (biometrics/PIN bound to hash) ----------->|
       |                                  |                                        |
       |                                  |-- 6. POST /signatures/signHash ------->|
       |                                  |<----- 7. Raw CMS/PKCS#1 signature -----|
       |                                  |-- 8. Embed sig + RFC 3161 TSA + /DSS   |
       |                                  |-- 9. Re-encrypt signed PDF to Vault    |
       |<-- 10. Signed Vault doc ready ---|      & append signature_events         |
```

### 3. Data Model Sketch

- `signing_credentials`: `id`, `firm_id`, `user_id` (nullable for firm e-CNPJ), `provider` (`birdid` | `vidaas` | `safeid` | `lacuna_webpki` | `firm_a1`), `subject_cn`, `certificate_serial`, `expires_at`, `oauth_tokens_encrypted` (`APP_KEY`), `revoked_at`, `created_at`.
- `signature_requests`: `id`, `firm_id`, `vault_document_id`, `requested_by_user_id`, `signer_user_id`, `signing_kind`, `pre_sign_sha256`, `status` (`pending` | `authorized` | `signed` | `failed` | `cancelled`), `expires_at`, `created_at`.
- `signature_events` (append-only, protected by DB triggers like `vault_access_logs`): `id`, `firm_id`, `signature_request_id`, `user_id`, `provider`, `post_sign_sha256`, `tsa_authority`, `outcome`, `created_at`.

### 4. Phased Rollout

1. **Phase 1 (MVP):** Integrate **BirdID (Soluti)** and **VIDaaS (Valid / IntegraICP)** via the `Signer` trait (`signHash` + Rust PAdES-B-T/LTA assembly + RFC 3161 timestamping), plus **ActaZ-native Simple/Advanced fallback** for routine private contracts where ICP-Brasil is not mandatory.
2. **Phase 2:** Add **SafeID (Safeweb)** and a **local A3 hardware-token bridge** (e.g., Lacuna Web PKI) for lawyers who only hold physical USB tokens/smartcards.
3. **Phase 3 (Optional):** Add a **hosted-platform adapter** (ZapSign / Clicksign / D4Sign) strictly for non-sealed, multi-party external counterparty contracts if firms prefer outsourcing counterparty UX.

---

## Open Questions for Owner Decision

1. **Commercial Contracts & Budget:** Which PSCs (Soluti/BirdID, Valid/IntegraICP, Safeweb/SafeID) and TSA (*Autoridade de Carimbo do Tempo*) should we engage first for sandbox credentials and B2B per-signature pricing?
2. **Physical A3 Priority:** Should Phase 1 include Lacuna Web PKI (~R$ 200/month minimum) or defer physical USB-token support to Phase 2 while prioritizing cloud A3 + Simple/Advanced fallback?
3. **External Counterparty Signing:** For bilateral client contracts, should clients sign in ActaZ's Client Portal (Simple/Advanced or their own PSC) or via a Phase 3 hosted-platform adapter (Clicksign/ZapSign/D4Sign)?
4. **Firm e-CNPJ A1:** Should firms be allowed to upload an optional firm-level A1 e-CNPJ (encrypted in ActaZ) solely for automated Decree 10.278/2020 digitization seals?

---

## Owner decisions (2026-12-06)

- **First signing release (when signing is built; not part of M5 beyond this spike):** use cloud A3 if it can be had at no cost at the start, otherwise integrate a hosted signing platform first. Research here shows cloud A3 sandbox/homologation credentials come after partner onboarding, while per-user certificates (about R$ 120-180/year, paid by each lawyer) and B2B API/transaction fees are not free or are unverified. The decision therefore needs a free-tier check with the providers before building: if no provider offers a free tier or free sandbox-to-production path for ActaZ's volume, the hosted platform route (Clicksign, D4Sign or ZapSign) is the first release, with the `Signer` abstraction keeping cloud A3 as a later adapter.
- Questions 2 (physical A3 via Lacuna Web PKI), 3 (client-side signing channel) and 4 (firm e-CNPJ A1) remain open and are not needed before signing work is scheduled.

## Consequences

- Lawyers keep sole control of their A3 private keys and PINs; ActaZ never handles personal A3 key material.
- Plaintext contracts and sealed-case documents remain encrypted inside ActaZ's Vault ([ADR 0047](0047-vault.md)) because only hashes leave the server in Phase 1.
- The `Signer` abstraction allows adding PSCs, local bridges, or hosted platforms without changing GED or Vault workflows, and preserves full compatibility with court portals (PJeOffice Pro, e-SAJ, Projudi).

## Implementation note (2026-12-06)

The first release is implemented by [ADR 0068](0068-electronic-signatures.md) (#67): a hosted-platform adapter (ZapSign first) behind the `Signer` abstraction. Cloud A3 (CSC `signHash`) remains a later adapter. Questions 2, 3 and 4 above remain open.

## Amendment (2026-12-19): A1 certificate custody for court filing (#211, ADR 0079)

Per the owner decision of 2026-12-10 ([`docs/owner-decisions.md`](../owner-decisions.md)) and [ADR 0079](0079-court-filing-automation.md) ([#211](https://github.com/luisfelipeluis49/actaz/issues/211)), **Cloud A3 per-act `signHash` remains the preferred signing method** wherever the lawyer has one and the target channel supports it.

However, the categorical prohibition in Option 4 above on storing a lawyer's personal A1 (`.pfx`/`.p12`) certificate in ActaZ is **amended strictly for court-filing automation**, where Brazilian court portals frequently require A1 credentials for MNI/RPA execution. Opt-in A1 custody is permitted only under ADR 0079's binding controls:

- **Firm opt-in + individual lawyer explicit consent** (disabled by default; admins cannot upload another lawyer's personal e-CPF without that lawyer's authenticated consent).
- **Per-firm KMS / envelope encryption** (AES-256-GCM with AAD binding firm, credential, user, and purpose) covered by `sealed:rotate-keys`.
- **Write-only, never logged, zeroized in memory** after each approved act.
- **Revocable at any time with immediate cryptographic purge** of ciphertext and wrapped keys.
- **Per-act human confirmation** (`AGENTS.md §5.6`) and **append-only audit logging** of every use (`certificate_usage_logs`).

All other rules in this ADR (physical A3 non-custody, hash-only preference for Cloud A3, sealed-case protection, and human-only signing) remain unchanged.
