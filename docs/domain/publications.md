# Publications: capture, matching and triage

- **Issue:** #27 (includes spike 0007 follow-up drafts 1, the DJEN connector, and 2, lawyers' OAB registrations)
- **Architecture:** [ADR 0013](../adr/0013-publication-sources.md)
- **Research:** [spike 0007](../spikes/0007-publication-sources.md). The legal quotes below are taken from it (checked 2026-12-02) unless another date is given.

## 1. Legal basis

- **Res. CNJ 455/2022, Art. 11 §3º** (wording given by Res. 569/2024): "Nos casos em que a lei não exigir vista ou intimação pessoal, os prazos processuais serão contados a partir da publicação no DJEN, na forma do art. 224, §§ 1º e 2º, do CPC […]". The DJEN is therefore the source of record for lawyers' intimations.
- **Res. CNJ 455/2022, Art. 12 §1º:** the intimation must state, "sob pena de nulidade, a indicação do tribunal, do órgão julgador, o número único do processo, os nomes das partes, de seus advogados e os respectivos números de inscrição na OAB […]". The CNJ number and the lawyers' OAB numbers are therefore always present, and they are the matching keys.
- **CPC Art. 224 §2º:** "Considera-se como data de publicação o primeiro dia útil seguinte ao da disponibilização da informação no Diário da Justiça eletrônico." **§3º:** "A contagem do prazo terá início no primeiro dia útil que seguir ao da publicação." Lei 11.419/2006, Art. 4º §§3º-4º has the same wording.
- **Lei 8.906/1994 (EOAB), Art. 10** (planalto.gov.br, checked 2026-12-03):
  - caput: "A inscrição principal do advogado deve ser feita no Conselho Seccional em cujo território pretende estabelecer o seu domicílio profissional […]";
  - §2º: "Além da principal, o advogado deve promover a inscrição suplementar nos Conselhos Seccionais em cujos territórios passar a exercer habitualmente a profissão […]".
  
  OAB numbers are unique only within a section, so the matcher keys on the pair (number, state).
- **LGPD Art. 6º III (necessidade):** process only the minimum data needed. Items that match nothing are dropped.

## 2. Data model

All tables are tenant-owned (`firm_id NOT NULL`). See migrations `2026_12_03_000500` and `000501`.

| Table | Purpose |
| --- | --- |
| `member_oab_registrations` | `(firm_id, user_id, number, state, kind principal\|supplementary, active)`. Unique on `(firm_id, number, state)`. |
| `publications` | One row per firm and source item. Holds the verbatim `raw_text` (tribunal HTML) and `raw_payload` (full JSON), the parsed fields, `content_sha256`, the cancellation fields, the match (`legal_case_id`, `match_reason`, `suggested_user_id`), `status` and `seen_at`. Unique on `(firm_id, source, source_id)`. |
| `publication_revisions` | Append-only. The previous payload and hash, saved whenever the content changes. |
| `publication_import_runs` | One audit row per source query, with a redacted query key, the date range, HTTP status, requests, items seen, kept, new, changed and cancelled, and any error. |
| `publication_deadlines` | The deadlines created from a publication. #91 uses it to flag deadlines of cancelled or changed publications. |

`publication_date` is **computed**, never read from the source. The import runs the deadline engine (`TriggerKind::Availability`, with the court taken from the CNJ number) and stores the engine's `publication_date` along with `publication_rule_version`. It stays null if the engine cannot compute it.

## 3. Import

1. **Schedule.** A daily job, `ImportPublications`, runs at 03:15 America/Sao_Paulo. The scheduler works in UTC, so it is registered at 06:15 and 07:15 UTC, and a `when` predicate keeps only the run that falls in the local 03:00 hour. The DJEN cadernos are ready "a partir das 03:00". The job runs only when `DJEN_IMPORT_ENABLED=true`, which defaults to false until the API terms are legally reviewed (#81). It is scheduled with `on_one_runner` and `without_overlapping`.
2. **Window.** Each run's OAB queries re-query from 3 business days before today (national calendar) up to today. This picks up late items and cancellations. The weekly CNJ-number queries use a longer window (below), so consecutive catch-ups leave no gap.
3. **Queries per firm.** The job sends targeted queries, never bulk ones:
   - one `ByOab` query for each distinct active (number, state) pair of an active member;
   - on Mondays only, one `ByCaseNumber` query for each active or suspended case with a CNJ number, covering the last 8 calendar days (a full week since the previous Monday, plus one day of margin). This is a weekly catch-up for publications where the firm's lawyer is not listed, for example after a substabelecimento.
   
   Results come in pages of 100, the API maximum.
4. **Matching** is deterministic and never uses an LLM:
   1. The publication's CNJ number equals a firm case's `case_number`. It gets `matched`, with `match_reason = cnj_number`.
   2. Otherwise, a recipient lawyer's (OAB number, state) equals an active member's pair. It gets `unmatched`, with `match_reason = oab` and that member as `suggested_user_id`.
   3. Otherwise the item is **dropped**. It never reaches the database, the revisions or the logs; the audit row only counts it in `items_seen`.
   
   If a later run finds a case whose number now matches an `unmatched` publication, it links the two automatically.
5. **Idempotency and revisions.** Items are upserted on `(firm_id, source, source_id)`.
   - If the content hash is unchanged, only `last_seen_at` moves.
   - If it changed, the previous payload goes to `publication_revisions` and the row is updated. The hash covers the content fields only (text, status, cancellation, dates, the sorted recipients), so bookkeeping fields such as `updated_at` never create revisions.
6. **Cancellation.** A publication counts as cancelled when the source sets `ativo = false`, `data_cancelamento` or `motivo_cancelamento`. The row keeps its case link. The cancellation is logged as `publication.cancelled`, and the UI shows a red banner. Open deadlines already created from it get a publication review (#91, [publication-reviews.md](publication-reviews.md)); nothing is changed automatically.
7. **Per-firm storage.** A communication that concerns two firms is stored twice, once per firm.

## 4. Inbox (Jurídico > Publicações)

Route `/erp/juridico/publicacoes`; requires `law.publications.view`.

### Inbox filters

| Filter | Query |
| --- | --- |
| Pendentes (default) | `status IN (matched, unmatched)`: awaiting triage |
| Novas | awaiting triage and never opened (`seen_at IS NULL`). Opening the detail page sets `seen_at`. |
| Vinculadas | `status = matched` |
| Sem processo | `status = unmatched` |
| Descartadas | `status = dismissed` |
| Processadas | `status = processed`: a deadline was created from it |
| Todas | everything visible |

### Triage

The triage actions require `law.publications.manage`.

- **Link to a case** (`POST …/{id}/processo`): the case must be one of the user's visible cases. Linking sets `match_reason = manual` and `matched_by_user_id`, and an `unmatched` publication becomes `matched`.
- **Dismiss** (`POST …/{id}/descarte`) with a required reason. This applies to pending publications only. **Restore** (`DELETE …/{id}/descarte`) puts the publication back to `matched` or `unmatched`.
- **Create a deadline** (`POST …/{id}/prazos`) also requires `law.cases.manage`.
  - The publication must be linked to a case and must not be cancelled.
  - The trigger is fixed: `trigger_kind = availability`, with `trigger_date` set to the publication's availability date. The court comes from the CNJ number.
  - The user confirms the title, kind, length, unit, doubling, assignee and soft-target offset. The page shows the engine's live preview, from `/erp/juridico/prazos/calculo`.
  - The deadline is created through `create_deadline_for_case`, linked in `publication_deadlines`, and the publication becomes `processed`.
  - To use any other trigger, use the general deadline form.

The text is shown as plain text, extracted from the tribunal HTML server-side; source HTML is never rendered. The inbox list never sends the text or the payload.

**Sealed cases (#28).** Every case-linked query (listing, showing, linking and creating deadlines) goes through `visible_cases(user_id, firm_id)` in `src/http/handlers/law/publications/mod.rs`, which applies `LegalCase::visible_to`. Case titles and numbers are read only through `case_summary()`, which uses `LegalCase::text()`.

- Matching at import time uses a separate, system-level lookup with no user: `find_case_by_cnj(firm_id, number)` in `src/services/publications/import.rs`, through the blind index (`LegalCase::cnj_condition`). A sealed case still matches; only displaying the link is restricted. The weekly catch-up reads case numbers through `queried_case_numbers()`, with `LegalCase::text()`.
- A publication linked to a sealed case is stored encrypted: text, payload and CNJ number live in `sealed_content`, revisions in `sealed_payload` (`docs/domain/sealed-cases.md`). Read them with `Publication::content()`, `real_case_number()` and `PublicationRevision::payload()`.

### Tribunal freshness (#90)

The inbox shows an amber warning, "Tribunais sem publicações recentes no DJEN", when a tribunal of the user's active
cases has had no DJEN batch for `DJEN_FRESHNESS_BUSINESS_DAYS` business days (default 2), counted with the court
calendar. Data comes from a daily check of DJEN's tribunal list, stored in the global `djen_tribunals` table. The
check runs only with `DJEN_IMPORT_ENABLED=true` and `DJEN_FRESHNESS_ENABLED=true`. The same list is on the dashboard.
See [ADR 0016](../adr/0016-publication-operations.md), decision 2.

### Caderno reconciliation (#89)

With `DJEN_IMPORT_ENABLED=true` and `DJEN_CADERNO_ENABLED=true`, a daily job downloads the previous business day's
caderno (DJEN's full daily file) of each tribunal where the firm has active cases, checks its SHA-256 and reads it
as a stream. Only communications of the firm's case numbers or of its members' OAB registrations are kept; the rest
is discarded as it is read. Those the targeted queries had already stored are only counted; the others are imported
through the normal pipeline and counted as **missed**. Administrators (`law.publications.audit`) see each run at
**Publicações → Auditoria da reconciliação dos cadernos**. See [ADR 0016](../adr/0016-publication-operations.md),
decision 3.

## 5. OAB registrations (ADM > Usuários)

Managed by users with `adm.users.manage`:
- `POST /adm/users/{member_id}/oab` creates a registration;
- `PATCH /adm/oab/{id}` activates or deactivates it;
- `DELETE /adm/oab/{id}` removes it.

Rules:
- The state must be one of the 27 OAB sections (26 states and DF).
- The number is normalised to digits plus an optional final letter, without leading zeros.
- Each (number, state) is unique per firm.
- A member may have only one active principal registration.

Nothing is backfilled. Only active registrations of active members are queried and matched.

## 6. Permissions

| Permission | Administrator | Autonomous lawyer | Supervised lawyer | Collaborator |
| --- | --- | --- | --- | --- |
| `law.publications.view` | ✓ | ✓ | ✓ | ✓ |
| `law.publications.manage` | ✓ | ✓ | ✓ | — |
| `law.publications.audit` (caderno reconciliation, #89) | ✓ | — | — | — |
| `adm.users.manage` (OAB registrations) | ✓ | — | — | — |

## 7. Privacy and logging

- Publication text, names and full OAB/CNJ numbers never appear in `activity_log` metadata, in error messages or in logs.
  - The audit rows store redacted query keys (`SP/…01`, `8.26/…0100`).
  - DJEN client errors are mapped to a `SourceError` that holds only the query kind, the HTTP status and a fixed reason, never the URL or the body.
- Logged actions:
  - `publication.imported`, `.revised`, `.cancelled`, `.matched`, `.linked`, `.dismissed`, `.restored` and `.deadline_created`;
  - `oab_registration.created`, `.activated`, `.deactivated` and `.deleted`.

## 8. Out of scope

- STF, Domicílio (#82) and DataJud (#92, #93 and the spike drafts).
- Matching on the society's name or registration (CPC Art. 272 §1º): see TODO(legal).

## 9. TODO(legal)

1. DJEN API terms of use for automated commercial use (#81). The connector is off until this is cleared.
2. The format of OAB numbers for supplementary and intern registrations, i.e. letter suffixes. The normaliser accepts one trailing letter.
3. A retention period for `unmatched` and `dismissed` publications and their revisions (LGPD Art. 15–16).
4. Publications in the society's name (CPC Art. 272 §1º): whether the firm must also match on the society registration. Not implemented.
5. Publication date and local holidays: the computed date uses the court calendar hook (`court_calendar()`, extended by #25). Spike 0007 TODO(legal) 3 still applies.
