# ADR 0068: Electronic Signatures Through a Hosted Provider

- **Status:** Accepted
- **Date:** 2026-12-06
- **Issue:** [#67](https://github.com/luisfelipeluis49/actaz/issues/67)
- **Related:** [ADR 0056](0056-icp-brasil-a3-cloud-signing.md) (ICP-Brasil options and owner decision), [ADR 0047](0047-vault.md) (Vault), [ADR 0050](0050-agent-plan-approval.md) (agents never act alone), [ADR 0064](0064-confidentiality-and-lgpd-controls.md) (confidentiality, sealed documents), [ADR 0065](0065-ged-document-lifecycle-retention.md) (GED lifecycle, `em_assinatura` and `assinado`), [ADR 0067](0067-expiration-and-obligation-alerts.md) (pattern for append-only trails and member removal)

## Context

ADR 0056 compared the ways a lawyer can sign with an ICP-Brasil A3 certificate and left the first release to the owner's
free-path check with the providers. That check found no free B2B path for the cloud A3 providers (BirdID, VIDaaS, SafeID)
and no confirmed free sandbox for the hosted platforms. The owner's decision is therefore: the first release is a hosted
signing platform behind a provider-agnostic `Signer` abstraction, with cloud A3 (CSC `signHash`) kept as a later adapter.
ZapSign is the first adapter because it is the cheapest option with per-signature ICP-Brasil support.

This ADR records the design. Its main trade-off is privacy: a hosted platform receives the full PDF, and that conflicts
with the sealed-case rules (Art. 189 CPC) and with the hash-only design of ADR 0056. The consequences below keep that
conflict contained.

## Decision

### 1. `Signer` abstraction (`src/services/signing/`)

- `Signer` is a dyn-compatible trait with two operations: `send` (returns the provider's reference) and `fetch`
  (returns `Pending`, `Refused`, or `Signed(bytes)`).
- `ZapSignSigner` is a thin adapter. The endpoint shapes are isolated in `zapsign.rs` and marked as unverified against a
  sandbox (see the PR's known gaps).
- `FakeSigner` and `NoNetworkSigner` never touch the network. Tests inject `FakeSigner` through `SignerOverride`, which
  is a container service. Without an override and without `ZAPSIGN_API_TOKEN`, the feature is disabled and the page says
  "Assinatura não configurada".
- Nothing is placed under `src/services/agents/`. The agent module keeps its two files.

### 2. Who may act

- Creating, sending, consulting and cancelling need the `assinaturas.gerir` permission. Only human members hold it.
- Agents and the LLM paths never create a request or send a document. `tests/llm_path_guard.rs` is unchanged.
- Viewing the page needs active membership. Rows whose document the viewer cannot see are left out, as the Vault leaves
  them out.

### 3. Which documents may go out

- Only a PDF in `aprovado` state, with `confidentiality_level = normal`, whose legal case (if any) is not sealed.
- Any other case returns the same 404 as a document that does not exist. That covers `sigiloso`, `confidencial`, sealed
  cases, and cross-firm and unknown ids. Nothing reveals that the document exists.
- The gate runs at create time and again at send time, under `FOR UPDATE`.

### 4. State machine (`signature_requests.status`)

`pending` → `sending` → `sent` → `signed` | `refused` | `failed`; `pending` or `sent` → `cancelled`.

- Terminal states are `signed`, `refused`, `cancelled` and `failed`. A terminal request rejects every transition with a
  409. A replayed callback or consultation is a 200 no-op that appends no event.
- Send runs in three steps so that no row lock is held during the provider call: (1) claim under lock, which checks the
  revision, the status, the confirmed SHA-256 and the document gates, then sets `sending`; (2) the provider call on the
  exact pinned bytes; (3) record `sent` with the provider reference, or `failed`.
- Every mutation is an atomic `UPDATE ... WHERE status = …` inside the transaction that checked the revision.
- Stale tabs are refused: each action carries `revision`, and a mismatch is a 409.

### 5. The pinned digest and the confirmation

- A request pins `vault_version_number` and `pre_sign_sha256`. Send reads the current version and refuses to go out if
  either has changed, or if the bytes read do not match the digest.
- The member must type the SHA-256 shown on the page. A wrong digest is refused before anything leaves ActaZ.

### 6. The callback

- `POST /webhooks/assinaturas/zapsign?secret=…` is outside the session and CSRF middleware, under a body limit and a
  per-IP throttle.
- The per-request secret is 256 random bits. Only its SHA-256 is stored. Verification is constant-time
  (`subtle::ConstantTimeEq`).
- An unknown provider reference and a wrong secret return the same 404. That makes the endpoint an oracle for neither
  reference nor secret.
- On `signed`, the signed PDF is attached as a NEW Vault version and the document moves to `assinado`. The lifecycle log
  records the change with the sender as the actor. The stored `signed_sha256` is the hash of the bytes actually stored.
- The attachment is refused, and the request becomes `failed`, if the document changed while the provider was signing.
  The signed file is discarded in that case (see the gaps).
- The manual "consultar" action runs the same path, so a lost callback can be recovered.

### 7. Personal data and the trail

- Signer names and e-mails are sealed with APP_KEY (`name_encrypted`, `email_encrypted`) and optionally linked to a
  contact (`contact_id`).
- `signature_events` is append-only, enforced by a trigger that rejects UPDATE and DELETE unless `actaz.erasure` is set
  in the transaction. Events contain no personal data. Member removal is the only writer that changes events: it sets
  the actor to NULL and the pseudonym (`pseudonymize_member_in`, inside `with_erasure`).
- The provider receives the plaintext PDF, the signer names and e-mails, and an `external_ref` built from the request
  id. It does not receive the document title.
- The title, the signer details and the events are never placed in an activity record or a notification.

### 8. Lifecycle coverage

| Event | Effect on signatures |
| --- | --- |
| Vault document erasure | `vault_document_id` is set to NULL; the request keeps its status and digest. |
| Contact erasure | Signer names and e-mails become `[removido]`; `contact_id` is cut. |
| Contact merge | Signers follow the target contact. |
| LGPD export | A numbered section lists the request and signer status and the signing date. It never includes document content. |
| Member removal | Actor references become NULL and the pseudonym is recorded in the trail. |
| `sealed:rotate-keys` | `rotate_encrypted_fields` re-wraps signer names and e-mails. |
| Retention and disposal | The `erase_document_and_versions_in` path runs the link scrub. The disposal future is boxed (see Consequences). |

## Consequences

- Lawyers keep control of their A3 keys. ActaZ never handles key material, PINs, or OAuth tokens for a PSC.
- The full PDF of an approved, normal-confidentiality document leaves ActaZ. This is the price of the hosted-first
  decision. It is accepted only for normal documents, and it is recorded in the ROPA as a processing operation by an
  operator (row 22). The operator entry must be reviewed with the owner before launch. TODO(legal): confirm the
  basis for transfer to a hosted signing provider (Art. 7º V or VI, Art. 33) before the feature is enabled for a firm.
- Sealed and confidential documents are excluded at every layer, and the exclusion is a uniform 404.
- A signed version becomes the document's current version and keeps the original versions in the history.
- A cloud A3 adapter (CSC `signHash`) can be added later behind the same trait without changing the page or the state
  machine.
- The disposal path in GED (`ged.rs`) now boxes the erasure future. Without the box, `ged_lifecycle` overflows the
  default test stack. The overflow appeared once the Vault erasure gained one more awaited query.

## Known gaps (not in this release)

- The ZapSign endpoints, status names and the callback payload are not verified against a sandbox. The adapter is
  isolated so that correction touches one file.
- A `sending` request whose process dies between the claim and the provider call stays `sending`. There is no reaper
  yet.
- Cancelling a `sent` request is local. The provider-side cancellation and the provider's own copy are not handled.
- A signed file for a document that changed while signing is discarded and the request is `failed`. Attaching it as a
  separate, linked record is a follow-up.
- Erasure of a Vault document does not ask the provider to delete its copy.
- Client-side signing channel, physical A3 (Lacuna Web PKI), firm e-CNPJ A1, and court filing remain out of scope (as in
  ADR 0056).
