# ADR 0081 — Federal Legislation Corpus & Native Agent Lookup Tools

- **Status:** Accepted
- **Date:** 2026-12-20
- **Issue:** #216

## Context

ERP AI agents (`processo`, `prazos`, and `documentos`) frequently need exact statutory wording from Brazilian federal legislation (e.g., CPC/2015, LGPD, Estatuto da OAB, Código Civil, Constituição Federal) — including specific articles, paragraphs (`§`), incisos, alíneas, revocation notes, and `redação dada por` amendments.

Relying on LLM parametric memory risks hallucinated article numbers or outdated wording. Relying on third-party OCR corpora (such as `ctresb/leis`) or an external Python MCP sidecar introduces unacceptable OCR/encoding corruption, provenance gaps, operational complexity, and security surface.

## Decision

### 1. Official-Sources-Only Federal Corpus (No Third-Party OCR, No MCP Sidecar)
ActaZ maintains its own versioned **federal legislation corpus** imported exclusively from official Brazilian federal HTTPS hosts:
- `www.planalto.gov.br`
- `legislacao.planalto.gov.br`
- `www.lexml.gov.br`
- `normas.leg.br`

Third-party OCR datasets (e.g. `ctresb/leis`), plain HTTP URLs, IP literals, non-443 ports, credential-bearing URLs, and HTTP redirects (`Policy::none()`) are rejected at validation and import time.

Agent access is implemented as **native Rust tools** inside `src/services/agent_runtime/tools/legislation.rs` (`buscar_norma`, `ler_artigo`) — no external MCP client or Python sidecar is deployed or called.

Official HTTP refresh (`OfficialHttpLegislationSource`) is **off by default** (`FEDERAL_LEGISLATION_SYNC_ENABLED=false`), enforces a 15-second timeout and 5 MiB response cap, disables redirects, and is hard-disabled in `Environment::Testing`.

### 2. Global Firm-Agnostic Schema & Zero Client Data
Tables `federal_norms`, `federal_norm_articles`, and `federal_norm_revisions` intentionally have **no `firm_id` column**:
- Brazilian federal legislation is uniform public reference law (Art. 8º, IV, Lei nº 9.610/1998) and contains zero firm, client, contact, or sealed-case data.
- Lookup queries carry norm names, numbers, and article references **only** — never client facts. Both `search_norms` and the `buscar_norma` / `ler_artigo` agent tools reject queries containing recognized personal/process identifiers (CPF, CNPJ, CNJ, OAB, email, phone, or redaction placeholders) via `crate::services::pii_redaction::recognizers::find_spans`.
- Read-only staff views (`/erp/juridico/legislacao`, `/erp/juridico/legislacao/{id}`) remain gated behind authenticated firm membership and `FederalNormPolicy::view_any` (`law.cases.view`).

### 3. Import Text-Quality & OCR-Error Gate
Every imported norm and article passes through `services::federal_legislation::quality` before persistence. Records are rejected (and counted in `SyncReport.rejected_quality`) if they contain:
- Unicode replacement characters (`\u{FFFD}`)
- Common UTF-8/Latin-1 mojibake sequences (`Ã§`, `Ã£`, `Ã©`, `Ã³`, `Ã¡`, `Ã­`, `Ãº`, `Â§`, `Âº`, `Âª`)
- Disallowed ASCII control characters (`< 0x20` other than `\n`, `\r`, `\t`)
- Broken OCR line-break hyphenation (`"-\n"` splitting a word across lines) or excessive isolated single-letter OCR noise
- Empty or suspiciously truncated article bodies (`caput.len() < 8` or empty `full_text`)

### 4. Amendment, Revocation & Revision Tracking
- `federal_norms` tracks canonical LexML `urn`, `norm_type`, `code`, `number`, `year`, `title`, `ementa`, `source_url`, `content_sha256`, `validity_status` (`vigente` | `parcialmente_revogada` | `revogada` | `nao_verificada`), `validity_checked_at` (required by DB `CHECK` whenever `validity_status = 'vigente'`), and `fetched_at`.
- `federal_norm_articles` stores structured `caput`, `paragraphs_json`, `incisos_json` (including nested `alineas`), `full_text`, `revoked`, `revoked_by`, `redacao_dada_por`, `source_url`, `content_sha256`, and `fetched_at`.
- `federal_norm_revisions` records `norm_updated`, `article_added`, `article_amended`, and `article_revoked` transitions with `previous_sha256`, `new_sha256`, `redacao_dada_por`, `revoked_by`, `source_url`, and `detected_at`. A PostgreSQL `BEFORE UPDATE` trigger enforces immutability while retaining `ON DELETE CASCADE` for teardown.
- `RefreshFederalLegislation` runs on a weekly schedule (`on_one_runner`, `without_overlapping_for(2h)`, gated by `FEDERAL_LEGISLATION_SYNC_ENABLED=true`) and uses `INSERT ... ON CONFLICT DO NOTHING` + `SELECT ... FOR UPDATE` for safe concurrent upserts.

### 5. Native Rust Agent Tools & Anti-Fabrication Citations
- `SubagentType::Processo`, `SubagentType::Prazos`, and `SubagentType::Documentos` receive read-only tools `buscar_norma` and `ler_artigo`.
- On any unknown norm, article, paragraph, inciso, or alínea, `ler_artigo` returns an explicit `"não encontrado"` response (`found: false`) instructing the agent never to guess statutory wording.
- Every hit emits a `ToolCitation` (`[norma:ID]` / `[artigo:ID]`) carrying `source_url`, `retrieved_at` (formatted in `dd/MM/yyyy` in labels/citations), `validity_status`, `validity_checked_at`, and `validity_warning` (highlighting `revoked`/`revoked_by`, `redacao_dada_por`, and unverified validity).
- `find_fabricated_citations` checks both `"norma:"` and `"artigo:"` prefixes so any invented `[norma:ID]` or `[artigo:ID]` not produced by a tool in that run is flagged in `fabricated_citations`.

## Consequences
- Agents cite exact federal articles, paragraphs, incisos, and alíneas with retrieval date, amendment/revocation warnings, and anti-fabrication enforcement.
- Corrupted OCR/mojibake imports and PII-bearing queries are rejected deterministically before touching storage or returning results.
- Offline tests and curated fixtures run with zero network access while keeping live sync strictly opt-in behind `FEDERAL_LEGISLATION_SYNC_ENABLED`.
