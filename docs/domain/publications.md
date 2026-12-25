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
| `publication_import_runs` | One audit row per source query, with a redacted query key (`SP/…01`, `8.26/…0100`, `party:<hash8>`, `term:<hash8>`), the date range, HTTP status, requests, items seen, kept, new, changed and cancelled, and any error. |
| `publication_deadlines` | The deadlines created from a publication. #91 uses it to flag deadlines of cancelled or changed publications. |
| `publication_watchlists` | Firm-scoped party-name (`contact`) and custom-term (`custom_term`) DJEN monitoring entries with LGPD purpose limitation (`purpose_note` required for custom terms) (#217). |
| `publication_watchlist_hits` | Staged hits from watchlist queries (`status`: `pending_review`, `linked`, `dismissed`, `expired`), with `homonym_warning = true`, explicit `homonym_confirmed`, and 30-day expiry for unlinked hits (#217). |

`publication_date` is **computed**, never read from the source. The import runs the deadline engine (`TriggerKind::Availability`, with the court taken from the CNJ number) and stores the engine's `publication_date` along with `publication_rule_version`. It stays null if the engine cannot compute it.

## 3. Import

1. **Schedule.** A daily job, `ImportPublications`, runs at 03:15 America/Sao_Paulo. The scheduler works in UTC, so it is registered at 06:15 and 07:15 UTC, and a `when` predicate keeps only the run that falls in the local 03:00 hour. The DJEN cadernos are ready "a partir das 03:00". The job runs when `DJEN_IMPORT_ENABLED` is true, which is the default since #107 (#81 round 2, F1: the import may run for a commercial SaaS under the limits of §3.1); set it to false to turn it off. It is scheduled with `on_one_runner` and `without_overlapping`.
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

### 3.1 Limits under which the import is on (#107; #81 round 2, F1, G4, G5)

Gemini's F1 answer (implemented as given) allows the DJEN import for a commercial SaaS under these limits, each one
enforced in code and covered by a test:

| Limit | Where | Test |
| --- | --- | --- |
| Query **only** by `numeroOab` + `ufOab` of the firm's **active** members' **active** registrations, and by `numeroProcesso` of **registered** active or suspended cases. No query by tribunal, text, party name or date alone | `Matcher::queries`, `MemberOabRegistration::active_pairs`, `queried_case_numbers` (`src/services/publications/import.rs`) | `tests/djen_source.rs::the_import_is_on_by_default_and_queries_only_the_firms_keys`, `tests/publications_import.rs::queries_use_active_members_pairs_and_case_numbers_only_when_planned` |
| No query by the firm's own registration (sociedade): owner decision B7, the firm does not ask for intimations in its name | — | — |
| Every DJEN API call goes through the one process-wide limiter (token bucket + exponential backoff, below) | `djen.rs` (search), `freshness.rs` (tribunal list), `reconciliation.rs` (caderno metadata) | `rate_limiter.rs` unit tests, `tests/djen_source.rs` |
| Only publications linked to the firm (by CNJ number or a member's OAB pair) are stored; everything else is dropped in memory, without a row, a revision or a log | `store()` in `import.rs` | `tests/publications_import.rs::items_matching_nothing_leave_no_trace`, `tests/djen_source.rs` (default-on job) |
| **No whole cadernos** (F1). The #89 caderno reconciliation downloads a tribunal's entire day (about 130 MB for TJSP), so it stays off: it needs its own `DJEN_CADERNO_ENABLED=true`, which must not be set while F1 stands, and `DJEN_IMPORT_ENABLED` never turns it on | `ReconcileCadernos` checks both flags; `DJEN_CADERNO_ENABLED` defaults to false | `tests/caderno_reconciliation.rs::turning_the_import_on_never_downloads_cadernos` |
| The freshness check (#90) stays allowed: one small request a day for DJEN's tribunal list, no communications | `CheckTribunalFreshness` | `tests/tribunal_freshness.rs` |

**Rate limiter** (`src/services/publications/rate_limiter.rs`, spike 0007 "Global rate limiter"). One serialised
limiter per process (`DJEN_LIMITER`), one request at a time from one egress IP:

- a token bucket of 20 requests refilled at one every 3 s (20 a minute, the budget seen in spike 0007), so the
  import stays under DJEN's limit even when no `x-ratelimit-remaining` header comes back;
- a 60 s pause once `x-ratelimit-remaining` reaches 0;
- exponential backoff on consecutive HTTP 429s: 1, 2, 4, 8 and at most 16 minutes, never less than the minute the
  DJEN spec asks for ("Ao receber um erro 429 orienta-se aguardar 1 minuto"); any other answer resets it. A page is
  tried at most 3 times.

The caderno file itself is downloaded from a presigned object-storage URL, not from the DJEN API, so that one
download does not take a limiter token; the caderno is off anyway (F1).

**Purpose (LGPD).** Publications are processed to monitor the firm's own cases and the intimations of its own
lawyers (LGPD Art. 7º VI and IX; Art. 6º III for the minimisation above). The purpose is recorded in the
[ROPA](ropa.md), rows 4 and 5.

**B11 (OAB suffix formats), checked live on 03/12/2026.** Three read-only queries to `comunicaapi.pje.jus.br`, nothing
stored, only the shapes of the values inspected:
- one SP number over 01–02/12/2026 returned 24 communications listing 892 lawyers. `numero_oab` came as plain digits
  (3 to 6 places, no zero padding), `uf_oab` in uppercase, and one registration had a trailing letter (`99999B`);
- querying that registration **with** the letter returned its 16 communications; the same digits **without** it returned
  1 other communication; a lowercase letter matched like an uppercase one.

So a letter suffix identifies a different registration, and the normaliser (`support::oab::normalize_number`) keeps one
trailing letter, uppercased; the import queries with it. Earlier samples were zero-padded with a lowercase state
(`"0999001"`, `"sp"`); both shapes normalise to the same key. Tested in `support::oab`.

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
  - **Open deadlines stay behind (#519, [ADR 0101](../adr/0101-deadlines-of-a-moved-publication.md)).** A deadline made from the publication never moves with it. The form lists the open ones before saving (title, fatal date, responsible person, whether the client sees it in the portal), and the move is refused if one was not listed. Afterwards each asks for a person to check it ([deadline workflow](deadline-workflow.md) §9). A `processed` publication goes back to `matched` when the new case has no live deadline from it.
- **Dismiss** (`POST …/{id}/descarte`) with a required reason. This applies to pending publications only. **Restore** (`DELETE …/{id}/descarte`) puts the publication back to `matched` or `unmatched`.
- **Create a deadline** (`POST …/{id}/prazos`) also requires `law.cases.manage`.
  - The publication must be linked to a case and must not be cancelled.
  - The trigger is fixed: `trigger_kind = availability`, with `trigger_date` set to the publication's availability date. The court (`J.TR`) comes from the publication's CNJ number, or the case's when the publication has none.
  - **Comarca or unit (#430).** The form offers the active units of that court only; `court_ref` keeps the choice (`J.TR/unit_id`). The server refuses a unit of another court and never adds one by itself: an empty field means none. The field comes filled in with the unit named by the organ, else with the place of the case when the organ is of the first instance (#519): not a câmara, a turma, a turma recursal, an organ without a name or one that names another known comarca, as in a carta precatória. A box, never ticked in advance, keeps the choice for the next deadlines of the case (`remember_place`), and it shows only while the case has no place. A publication of a superior court (`tribunal`) counts there, whatever its CNJ number says, and so does its publication date (`support::tribunals::publishing_court`).
  - **Criminal case (#519).** The form starts with the criminal count and asks about CPP art. 798-A when the time meets 20/12 to 20/01.
    - The field is filled in only when the publication's órgão (`court_unit`, DJEN `nomeOrgao`) is the full name of exactly one active unit, ignoring case and spacing, and the form says it was filled from the órgão. Partial names never match, and two units with that name leave it empty.
    - The case number's origin code (`OOOO`) is **not** used: the repository has no official table from it to a unit, and it names the forum of origin, not where the case is now (spike 0008 §7.2). `idOrgao` and `court_units.external_code` are different namespaces and are not compared.
    - DJEN órgãos usually name a vara, so the field is often left empty. Choosing a unit moves the fatal date later on its city holidays; leaving it empty keeps the earlier date and shows the `court_unit_not_chosen` warning. A unit with no calendar of its own shows `court_unit_without_calendar` (court-calendar.md §4).
  - The user confirms the title, kind, length, unit, doubling, assignee and soft-target offset. The page shows the engine's live preview, from `/erp/juridico/prazos/calculo`.
  - The deadline is created through `create_deadline_for_case`, linked in `publication_deadlines`, and the publication becomes `processed`. When its only live deadline is cancelled by hand, it goes back to `matched` (`publication.reopened`, #519), unless the court cancelled the publication itself.
  - To use any other trigger, use the general deadline form.

The text is shown as plain text, extracted from the tribunal HTML server-side; source HTML is never rendered. The inbox list never sends the text or the payload.

**Sealed cases (#28).** Every case-linked query (listing, showing, linking and creating deadlines) goes through `visible_cases(user_id, firm_id)` in `src/http/handlers/law/publications/mod.rs`, which applies `LegalCase::visible_to`. Case titles and numbers are read only through `case_summary()`, which uses `LegalCase::text()`.

- Matching at import time uses a separate, system-level lookup with no user: `find_case_by_cnj(firm_id, number)` in `src/services/publications/import.rs`, through the blind index (`LegalCase::cnj_condition`). A sealed case still matches; only displaying the link is restricted. The weekly catch-up reads case numbers through `queried_case_numbers()`, with `LegalCase::text()`.
- A publication linked to a sealed case is stored encrypted: text, payload and CNJ number live in `sealed_content`, revisions in `sealed_payload` (`docs/domain/sealed-cases.md`). Read them with `Publication::content()`, `real_case_number()` and `PublicationRevision::payload()`.

### Tribunal freshness (#90)

The inbox shows an amber warning, "Tribunais sem publicações recentes no DJEN", when a tribunal of the user's active
cases has had no DJEN batch for `DJEN_FRESHNESS_BUSINESS_DAYS` business days (default 2), counted with the court
calendar. Data comes from a daily check of DJEN's tribunal list, stored in the global `djen_tribunals` table. The
check runs only with `DJEN_IMPORT_ENABLED=true` and `DJEN_FRESHNESS_ENABLED=true`. The same list is on Início.
Beside it, a warning counts the active and suspended judicial cases that the user may see and whose number no key
opens (#519): the import cannot search for them, so somebody has to follow them at the court. It needs no DJEN list.
See [ADR 0016](../adr/0016-publication-operations.md), decision 2.

### Caderno reconciliation (#89)

**Off (F1, #107):** downloading whole cadernos is ruled out, so this stays off; see §3.1. With
`DJEN_IMPORT_ENABLED=true` and `DJEN_CADERNO_ENABLED=true`, a daily job would download the previous business day's
caderno (DJEN's full daily file) of each tribunal where the firm has active cases, checks its SHA-256 and reads it
as a stream. Only communications of the firm's case numbers or of its members' OAB registrations are kept; the rest
is discarded as it is read. Those the targeted queries had already stored are only counted; the others are imported
through the normal pipeline and counted as **missed**. Administrators (`law.publications.audit`) see each run at
**Publicações → Auditoria da reconciliação dos cadernos**. See [ADR 0016](../adr/0016-publication-operations.md),
decision 3.

### Party-name and custom-term monitoring (#217)

Route `/erp/juridico/publicacoes/monitoramento-nomes`; viewing requires `law.publications.view`, creating/toggling/deleting entries and linking/dismissing hits requires `law.publications.manage`.

- **LGPD purpose limitation:** a `contact` entry must reference an active (non-anonymized) lead or client of the firm (`nomeParte`, min 5 chars); a `custom_term` entry (`texto`, min 5 chars) must carry a `purpose_note` (min 5 chars) explaining the firm's legal purpose.
- **Feature gate & rate limiter:** the scheduled job `ImportPublicationWatchlists` (`publications.watchlist.import`) is off by default (`DJEN_WATCHLIST_ENABLED=false`) while DJEN commercial terms remain tracked under #81. All calls share `DJEN_LIMITER`, and `PublicationImportRun.query_key` stores only a hashed digest (`party:<hash8>` / `term:<hash8>`), never raw names or terms.
- **Homonym-review staging:** hits are staged in `publication_watchlist_hits` with `status = 'pending_review'` and `homonym_warning = true`. Linking to a visible case or contact requires explicit `homonym_confirmed = true` (422 otherwise) and optimistic-locking `revision` checks (409 on conflict). Cases and deadlines are **never** created automatically.
- **Retention & LGPD lifecycle:** unlinked/dismissed/expired hits expire after 30 days (`purge_expired_hits` in `ApplyRetention`); linked hits follow case/contact retention. Contact erasure removes watchlists and hits, contact merge re-points and deduplicates them, member removal clears actor user IDs, and LGPD Art. 18 exports include only verified `linked` non-sealed hits (never unverified homonyms).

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
  - `publication.imported`, `.revised`, `.cancelled`, `.matched`, `.linked`, `.dismissed`, `.restored`, `.reopened` and `.deadline_created`;
  - `oab_registration.created`, `.activated`, `.deactivated` and `.deleted`.

## 8. Out of scope

- STF, Domicílio (#82) and DataJud (#92, #93 and the spike drafts).
- Matching on the society's name or registration (CPC Art. 272 §1º): see TODO(legal).

## 9. TODO(legal)

1. ~~DJEN API terms of use for automated commercial use~~: decided in #81 round 2 (F1); the import is on under the limits of §3.1 (#107).
2. ~~The format of OAB numbers with letter suffixes (B11).~~ Checked live on 03/12/2026: the suffix is significant and kept (§3.1).
3. A retention period for `unmatched` and `dismissed` publications and their revisions (LGPD Art. 15–16).
4. Publications in the society's name (CPC Art. 272 §1º): not needed by owner decision (B7, 2026-12-03): the firm does not ask for intimations in its name.
5. Publication date and local holidays: the computed date uses the court calendar hook (`court_calendar()`, extended by #25). Spike 0007 TODO(legal) 3 still applies.
