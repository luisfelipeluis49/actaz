# ADR 0066: Document templates, clause library, and draft generation

- **Status:** Accepted
- **Date:** 2026-12-06 (PDF output amended 2026-12-22 by [ADR 0088](0088-pdf-engine.md))
- **Issue:** [#66](https://github.com/luisfelipeluis49/actaz/issues/66)
- **Related:** [ADR 0027](0027-crm-proposals-and-fee-engine.md) (proposal templates, unchanged), [ADR 0028](0028-crm-intake-checklists.md) (checklists), [ADR 0047](0047-vault.md) (Vault), [ADR 0064](0064-confidentiality-and-lgpd-controls.md) (confidentiality), [ADR 0065](0065-ged-document-lifecycle-retention.md) (GED lifecycle, `rascunho`), [ADR 0019](0019-retention-and-erasure.md) (retention and erasure)

## Context

Law firms draft the same documents again and again: powers of attorney, fee contracts, declarations, notices. Until now
ActaZ had only proposal templates ([ADR 0027](0027-crm-proposals-and-fee-engine.md)) and intake checklists. This ADR adds
a clause library and document templates with immutable versions, and deterministic drafts that enter the Vault as
`rascunho` ([ADR 0065](0065-ged-document-lifecycle-retention.md)). No AI is involved. Generation is a pure function of
the template version, the pinned clause versions, and the values used, and every draft records all three.

*Starter content (the two templates and five clauses) is a neutral starting point, not legal advice. It is marked
"modelo inicial: revisar antes do uso" in the migration-free loader, in each item's change note, and in the UI. Every
legal statement in it is to be validated by a lawyer before launch.*

## Decision

### 1. Clause library (`document_clauses`, `document_clause_versions`)

- A clause has a category (`honorarios`, `confidencialidade`, `foro`, `rescisao`, `lgpd`, `procuracao`, `outros`), a title,
  tags, an optional "applies to" area, and an `active` switch. The switch is not versioned.
- Every content edit (title, category, tags, area, body) inserts a new immutable row in `document_clause_versions`,
  with the author, timestamp, and change note. The clause row caches the current values and points to the current
  version.
- Version rows are append-only. A trigger rejects `UPDATE`, `DELETE`, and `TRUNCATE`.
- Each mutation locks the clause row (`SELECT … FOR UPDATE`), then checks the caller's `expected_revision` (409 on a
  stale tab), all in one transaction.

### 2. Templates (`document_templates`, `document_template_versions`, `document_template_publications`)

- A template has a name, a document type (the #65 list, `DOCUMENT_KINDS`), and a `restricted` flag.
- Each template version stores the source text, the required merge fields, and the **pinned clause references**
  (`clause_id → clause_version_id`). Versions are immutable, like clauses.
- Publishing sets `document_templates.published_version_id`. Only the published version generates documents. The
  publication log (`document_template_publications`) is append-only: publish and unpublish are both recorded, so
  unpublishing keeps history.
- **Publication guards:** publishing refuses (422) a version that is already live, a version that pins an inactive
  clause, and a version whose pinned clause has since been edited. A new template version must re-pin the new clause
  version. Every mutation requires `expected_revision` (409 on a stale tab).

### 3. Merge-field grammar (`services/document_templates/grammar.rs`)

Tokens are the only syntax:

| Token | Meaning |
| --- | --- |
| `{{campo}}` | A whitelisted merge field (section 4) |
| `{{#se campo}} … {{/se}}` | A conditional block, shown only when the field has a value |
| `{{clausula:<id>}}` | A clause reference, in template bodies only |

Limits, all enforced on save: source at most 64 KiB (clause bodies 20,000 bytes), at most 2,000 nodes, conditional
nesting depth 2, at most 50 clause references, ad-hoc values at most 2,000 characters, rendered output at most 512 KiB.
Unknown fields, unbalanced markers, and `{{` inside a token are rejected with 422. There is no expression language.

- **No recursion by construction.** Clause bodies may not reference clauses. Rendering a clause therefore cannot reach
  another clause, and the render depth is bounded by the grammar.
- **Single pass, values never reparsed.** Rendering writes substituted values to the output and does not parse them
  again. A client name containing `{{processo.numero}}` comes out as literal text (unit-tested).
- **Escaping.** The output is plain text. The page source escapes HTML, drops control and invisible characters, and shows
  characters the font lacks as `?` ([ADR 0088](0088-pdf-engine.md)). Markup such as `<script>` is stored as text and never executed.

### 4. Merge fields and resolution (`services/document_templates/fields.rs`)

The catalogue is fixed and documented in the UI (`FIELDS`):

| Field | Source | Visibility rule |
| --- | --- | --- |
| `cliente.nome` | contact | `ContactPolicy::view`; anonymized contacts yield nothing |
| `cliente.documento` | `finance_contact_documents` ([ADR 0095](0095-client-registration-and-document.md)) | Masked to the last four digits unless the user has `modelos.gerir` or `crm.contacts.manage` |
| `cliente.endereco` | `finance_contact_documents` | Missing, so manual, unless the user has `modelos.gerir` or `crm.contacts.manage` |
| `processo.numero`, `processo.tribunal`, `processo.area`, `processo.parte_contraria`, `honorarios.contratados` | legal case | Only when `case_data_visible` holds (below) |
| `advogado.nome`, `advogado.oab` | responsible lawyer and their active principal OAB registration | Same gate as the case |
| `escritorio.nome`, `escritorio.endereco`, `escritorio.oab` | firm | Always |
| `escritorio.cnpj` | none stored | Always manual (see gaps) |
| `data.hoje` | server date, `dd/MM/yyyy` | Always |

`case_data_visible` is the gate for every case-derived value:

- Sealed cases (`is_sealed`) yield nothing, ever, even to the responsible lawyer. The user types those values.
- Sigiloso cases yield nothing unless the user has `law.cases.all.view` or `law.cases.sealed.manage`.
- Confidencial cases yield data only to the responsible lawyer, a case member, a holder of an active break-glass grant,
  or a user with `law.cases.all.view` or the confidential view-all permission. This re-applies the Vault's rules,
  because `LegalCase::visible_to` does not enforce the confidencial level.
- An invisible or cross-firm case returns **404**, the same as a missing one. A contact that is not visible also
  returns 404. A contact that disagrees with the case's linked contact returns 422.

**Missing fields.** Fields with no value are listed before generation. Generation returns 422 until every missing field
is filled. Users fill them ad hoc, but only for fields the template uses that no source resolved. A user cannot override
a resolved value. The review page (`GET …/gerar`) shows each field as `preenchido`, `ausente`, or `opcional`
(only inside a conditional block).

**Gaps.** The contact model stores no structured address and the firm stores no CNPJ. Those two fields are always
manual until the data exists. This is a known limitation, not a silent blank.

### 5. Generation (`services/document_templates/generation.rs`)

- **Output format: PDF.** `vault::store_bytes` and `prepare_document` accept only PDF, JPEG, and PNG (sniffed from magic
  bytes). A DOCX would be rejected by the Vault, so PDF is the only format that enters the Vault as-is. Drafts are
  A4 PDF/A-2b files drawn by the PDF Worker ([ADR 0088](0088-pdf-engine.md)), with no images, scripts,
  links, or forms. The metadata are the title, ActaZ as creator, the engine's name, and the time, so the draft carries no
  machine or author data. When the Worker does not answer, nothing is stored and the user can try again.
- **Idempotent and atomic.** `request_id` (8–64 characters, client-supplied) is the idempotency key. In one transaction the
  generation row is claimed (`INSERT … ON CONFLICT (firm_id, request_id) DO NOTHING RETURNING id`), the Vault document
  and its initial version are inserted, the document is set to `rascunho` with `draft_author_id`, and the generation row
  is linked to the document. On conflict or error, the prepared object is discarded.
- **Replay.** A repeated request returns the same document. Only the user who made the request may replay it. Another
  user gets 404. A request that has not finished returns 409.
- **Confidentiality inherited.** The draft's `confidentiality_level` is the stricter of the case's effective level and the
  firm default for the Vault (`level_rank`).
- **No external call.** No model, agent, RAG, or search is called. The module-level test scans the source for those paths,
  and `llm_path_guard` is unchanged.
- **Vault integration.** The draft is downloaded, versioned, and transitioned through the existing Vault and GED routes
  (ADR 0065). This issue adds no new download route. Drafts are not RAG-indexed (`dispatch_rag_index` is not called), since
  indexing would be a model-side use of the draft.
- **Reproducibility.** The generation row records the template version, the pinned clause version ids, the case and
  contact ids, the Vault document id, and the resolved values (encrypted, section 6).

### 6. Permissions

| Permission | Default holders | Grants |
| --- | --- | --- |
| `modelos.gerir` | Administrator, AutonomousLawyer | Create, edit, publish, and unpublish templates and clauses; full CPF/CNPJ |
| `modelos.usar` | Administrator, AutonomousLawyer, SupervisedLawyer | Preview and generate drafts from published templates |

"Who may use it" is an explicit template flag, `restricted`. A restricted template can be generated only by holders of
`modelos.gerir`. Collaborators hold neither permission. Every endpoint returns 403 when the permission is missing and
404 for another firm's records. Pages and API responses are served with `encrypt_history(true)` and
`cache-control: private, no-store`.

### 7. Encryption, rotation, erasure, and export

- The only encrypted column is `document_generations.values_encrypted`: the resolved values as JSON, encrypted with
  `APP_KEY`. It stays out of the append-only version tables, so scrubbing it needs no GUC bypass.
- `sealed:rotate-keys` re-wraps it (`generation::rotate_encrypted_fields`). The row is covered by the console summary.
- **Contact erasure** (`partial_anonymize_contact_in`) sets `values_encrypted = NULL` and `scrubbed_at` for the
  contact's generations. The generation record and the Vault draft are kept, as the Vault's own retention rules require.
- **Contact merge** repoints `document_generations.contact_id` with the other contact-linked tables.
- **LGPD export (#76)** includes draft metadata only: template name, version, date, and Vault document id. It excludes
  field values, and it excludes generations linked to sealed or sigiloso cases.
- The new tables have no foreign keys to `contacts` or `vault_documents`, so erasure and disposal never block on them.
  `tests/contact_consent_migration.rs` drops `document_generations` in its legacy-shape setup.

### 8. Migration and permissions

- Migration `2026_12_06_001800_create_document_templates` (main is at `…001700`; PR #68 uses `…001900`).
- The migration seeds `modelos.gerir` and `modelos.usar` and grants them to the default profiles above.
- Starter content is loaded on demand by an idempotent action (`POST /erp/juridico/modelos/carregar-iniciais`), so no
  firm gets content it did not ask for.

## Consequences

- Clause and template history is append-only, enforced by the database. Edits never overwrite a version.
- Drafts enter the Vault as `rascunho` with the case's confidentiality. Lawyers edit them offline and upload a new
  version through [ADR 0065](0065-ged-document-lifecycle-retention.md), since there is no in-browser editor in this issue.
- Known limitations: no structured client address or firm CNPJ yet (manual entry); no `.docx` output (Vault limitation);
  template authors are staff user ids, which are kept (not pseudonymized on member removal, as with other firm work
  product), and this is a follow-up; no e-signature ([#67](https://github.com/luisfelipeluis49/actaz/issues/67)); no
  alerts ([#68](https://github.com/luisfelipeluis49/actaz/issues/68)).
- Starter clauses and templates, and the grammar's legal references (for example CPC art. 105), are to be validated by a
  lawyer before launch (`TODO(legal)`).
