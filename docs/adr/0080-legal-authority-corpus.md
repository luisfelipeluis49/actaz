# ADR 0080 — Legal-Authority Corpus (STF/STJ)

- **Status:** Accepted
- **Date:** 2026-12-20
- **Issue:** #215

## Context

ERP AI agents (`processo` and `documentos`) need to ground legal analysis in official Brazilian superior-court precedent (STF Súmulas, Súmulas Vinculantes, Repercussão Geral; STJ Súmulas, Jurisprudência em Teses, Temas Repetitivos) without hallucinating enunciados, citing stale or cancelled súmulas as active, or relying on unverified third-party dataset compilations.

## Decision

### 1. Official-Sources-Only Policy
Only official STF and STJ endpoints are permitted as authority sources:
- STF: `portal.stf.jus.br`, `jurisprudencia.stf.jus.br`, `www.stf.jus.br`
- STJ: `scon.stj.jus.br`, `processo.stj.jus.br`, `www.stj.jus.br`

Third-party compilations (such as Hugging Face datasets like Dvellame or `advocacia-aberta` mirrors), plain HTTP URLs, IP literals, and credential-bearing URLs are rejected at both validation and import layers.

### 2. Source Terms-of-Use & Legal Review
Under Lei nº 9.610/1998 (Lei de Direitos Autorais), art. 8º, IV, official judicial decisions and acts of public authority are excluded from copyright protection, whereas third-party editorial compilations or proprietary headnotes may carry independent rights or restrictive license terms.

Official sync (`OfficialHttpAuthoritySource`) is **off by default** (`LEGAL_AUTHORITIES_SYNC_ENABLED=false`), enforces polite rate limiting, disables HTTP redirects (`Policy::none()`), caps response payloads to 5 MiB, and accesses only the allowlisted official STF/STJ HTTPS hosts. `RefreshLegalAuthorities` ships with an empty default endpoint list until official STF/STJ structured feed endpoints are verified in `#81`.

`TODO(legal)`: Confirm final terms-of-use compliance for automated periodic polling of `portal.stf.jus.br`, `jurisprudencia.stf.jus.br`, `scon.stj.jus.br`, and `processo.stj.jus.br` in the open legal-review round (#81) before enabling `LEGAL_AUTHORITIES_SYNC_ENABLED=true` in production.

### 3. Global Firm-Agnostic Schema & Confidentiality Isolation
Tables `legal_authorities` and `legal_authority_revisions` intentionally have **no `firm_id` column**:
- Public superior-court enunciados are uniform reference law across all Brazilian law firms and contain zero firm, client, contact, or sealed-case data.
- Sealed-case content (`is_sealed = true`, Art. 189 CPC) and firm-private documents are **never** indexed into `legal_authorities`; they remain isolated in firm-scoped tables and subject to `LegalCase::visible_to` and `VaultDocument` confidentiality controls.
- Read-only staff views (`/erp/juridico/autoridades`, `/erp/juridico/autoridades/{id}`) remain gated behind authenticated firm membership and `LegalAuthorityPolicy::view_any`.

### 4. Strict Provenance Invariants
Every `legal_authorities` row must carry complete provenance:
- Non-empty `court` (`STF` | `STJ`), `kind` (`sumula` | `sumula_vinculante` | `tese` | `tema_repetitivo` | `repercussao_geral`), `identifier`, `title`, `enunciado`, `source_url` (DB `CHECK` requires `https://%`, and provenance validation strictly binds `STF` to STF hosts and `STJ` to STJ hosts), `edition`, `published_on`, `retrieved_at`, and 64-character canonical SHA-256 `text_sha256`.
- `validity_status` (`vigente` | `cancelada` | `superada` | `nao_verificada`) is enforced by a database `CHECK` constraint: `validity_status = 'vigente'` **requires** `validity_checked_at IS NOT NULL`. Unchecked records MUST be stored as `'nao_verificada'` and surfaced with an explicit validity warning so neither agents nor staff ever claim an unchecked authority is `vigente`.

### 5. Change & Cancellation Detection
The refresh pipeline (`sync_from_records` / `RefreshLegalAuthorities`) never relies on record counts alone. For each `(court, kind, identifier)` locked with `FOR UPDATE`:
- Canonicalizes `enunciado` (trimmed, CRLF normalized to LF) and computes `text_sha256`.
- Compares both `text_sha256` and `validity_status` against the stored row.
- Whenever text, validity status, or both change (e.g., `vigente` -> `cancelada` or `superada`), writes an append-only row into `legal_authority_revisions` recording `previous_enunciado`, `new_enunciado`, `previous_sha256`, `new_sha256`, `previous_status`, `new_status`, `change_kind`, `source_url`, and `detected_at`. A PostgreSQL `BEFORE UPDATE` trigger (`legal_authority_revisions_immutable_update`) blocks updates to `legal_authority_revisions`, while `ON DELETE CASCADE` on `legal_authority_id` is retained for clean table and test teardown.

### 6. Agent Integration, Citation Verification & OAB Ethics
- Specialized subagents `processo` and `documentos` gain the read-only tool `buscar_autoridade_juridica`, backed by PostgreSQL `portuguese` full-text search with exact-identifier fallback.
- Returned citations use `[autoridade:{id}]` (`kind = "legal_authority"`, `href = "/erp/juridico/autoridades/{id}"`) and carry optional provenance fields (`source_url`, `retrieved_at`, `validity_status`, `validity_checked_at`, `validity_warning`) directly in `ToolCitation`. The UI renders provenance in `AssistenteSession`, `AssistenteAudit`, and `Erp/Law/LegalAuthorities/{Index,Show}`.
- `find_fabricated_citations` checks the `"autoridade:"` prefix so any `[autoridade:ID]` not returned by `buscar_autoridade_juridica` in that run is flagged as fabricated.
- In accordance with OAB ethics and `AGENTS.md §5.6`, precedent results are drafts for attorney review; human lawyers must independently verify current validity before citing any authority in court filings or client advice.

## Consequences
- Agents can cite official STF/STJ precedent with verifiable provenance and anti-fabrication guarantees.
- Stale, cancelled, or unverified authorities are visibly flagged instead of silently presented as binding law.
- Offline tests and curated fixtures run with zero network access while keeping live sync strictly opt-in behind `LEGAL_AUTHORITIES_SYNC_ENABLED`.
