# Court calendar (Calendário forense)

> Issue #25 (`needs-legal-review`). Design: [ADR 0012](../adr/0012-per-court-calendar.md). Research and sources:
> [spike 0008](../spikes/0008-court-calendar-sources.md). Engine: [deadlines.md](deadlines.md).
>
> Code: `src/support/deadlines/court_calendar.rs` (pure, in-memory), `src/models/calendar_entry.rs` (loader and
> writes), `src/models/deadline_review.rs` (recalculation), `src/services/tjsp_calendar.rs` (importer),
> `database/seeders/court_calendar.rs` (reference data). Tests: `tests/court_calendar_engine.rs` (rules),
> `tests/court_calendar.rs` (HTTP, tenancy, reviews) and `tests/tjsp_calendar_import.rs` (importer).

## 1. Legal basis

Statutory text is quoted from planalto.gov.br as verified on 2026-12-02 (see [deadlines.md §1](deadlines.md) and spike
0008 §1); it was not re-fetched for #25.

- **CPC Art. 216:** "Além dos declarados em lei, são feriados, para efeito forense, os sábados, os domingos e os dias
  em que não haja expediente forense." Every court-declared *suspensão do expediente* is therefore a non-business day.
- **CPC Art. 219:** "Na contagem de prazo em dias, estabelecido por lei ou pelo juiz, computar-se-ão somente os dias
  úteis."
- **CPC Art. 224 §1º:** "Os dias do começo e do vencimento do prazo serão protraídos para o primeiro dia útil seguinte,
  se coincidirem com dia em que o expediente forense for encerrado antes ou iniciado depois da hora normal ou houver
  indisponibilidade da comunicação eletrônica."
- **CPC Art. 1.003 §6º** (Lei 14.939/2024): "O recorrente comprovará a ocorrência de feriado local no ato de interposição
  do recurso, e, se não o fizer, o tribunal determinará a correção do vício formal, ou poderá desconsiderá-lo caso a
  informação já conste do processo eletrônico." This is why every entry requires a legal basis and a source link.
- **Lei 11.419/2006, Art. 10 §2º:** "se o Sistema do Poder Judiciário se tornar indisponível por motivo técnico, o prazo
  fica automaticamente prorrogado para o primeiro dia útil seguinte à resolução do problema."
- **Res. CNJ 185/2013, Art. 11** and **Res. CNJ 455/2022, Art. 8º** set when an outage qualifies (more than 60 minutes
  between 6h and 23h, or any outage between 23h and 24h). Since #98 the entry records both facts and whether a court
  act grants the extension, and the engine applies the "or" rule; see [deadlines.md §2a, item 6](deadlines.md) and
  TODO(legal) L6 and L10.
- **CPC Art. 220** and **Res. CNJ 244/2016, Art. 3º**: the 20/12–20/01 suspension is applied by the engine itself, so it
  is never stored as a calendar entry.

## 2. Data model

| Table | Tenancy | Purpose |
| --- | --- | --- |
| `courts` | global | `segment` (J), `tribunal_code` (TR), acronym, name, UF. Seeded: TJSP 8.26, TRF3 4.03, TRT2 5.02. |
| `court_units` | global | Optional hierarchy (`parent_id`): comarca, foro regional, subseção, fórum, vara… `external_code` holds the court's own code (TJSP municipality `7066`). |
| `court_calendar_years` | global | A year whose calendar is complete for the court (its statewide act transcribed). Seeded: TJSP 2026 and 2027. |
| `calendar_entries` | global (`firm_id NULL`) or firm | One row per **revision** (see below). |
| `deadline_reviews` | firm | Proposed recalculations awaiting a decision. |

Each `calendar_entries` row has:

- **Identity:** `entry_key` (UUID, stable across revisions), `revision` (from 1, unique with the key) and `is_current`.
- **Scope:** `scope` = `national` | `segment` (`segment`) | `tribunal` (`court_id`) | `unit` (`court_unit_id`; also
  applies to the unit's descendants).
- **Records:** `applies_to` = `all` | `electronic` | `physical`.
- **Type:** `entry_type` (§3).
- **Dates:** `starts_on`..`ends_on` (inclusive civil dates in São Paulo), plus `starts_at`/`ends_at` for partial hours
  and outages.
- **Outage details (#98):** `outage_daytime_minutes`, `outage_late_night`, `outage_extension_granted`, only for
  `system_unavailability`. All NULL = recorded before #98, treated as "a court act grants the extension".
- **Provenance:** `title`, `legal_basis` (act, number, date), `source_url` (required on every entry created in the UI),
  `created_by_id`, `change_reason` (required for revisions and revocations).
- **Status:** `suggested` | `active` | `revoked` | `rejected` (the spec's three statuses plus `rejected`, which records
  a firm's decision not to use a suggestion so the inbox stops showing it).
- **Import dedup:** `import_source` (`seed`, `tjsp_json`) and `import_external_id`.

**Append-only.** Content is never updated in place. Revising or revoking inserts a new revision; only the previous
row's `is_current` flag flips, inside a transaction. The old revision keeps its dates, basis and author.

## 3. Entry types and their effect on the engine

| `entry_type` | Engine kind | Business day for publication (Art. 224 §2º)? | Counted (Art. 219)? | Start/end day |
| --- | --- | --- | --- | --- |
| `holiday` | `CourtHoliday` (#98) | no | no | skipped |
| `no_court_business` (Art. 216) | `NoForensicBusiness` | no | no | skipped |
| `recess` (court recess, e.g. RITJSP Art. 116 §2º) | `CourtHoliday` (#98) | no | no | skipped |
| `deadline_suspension` (court open) | `DeadlineSuspension` | yes (TODO(legal) L4) | no | skipped |
| `partial_hours` | `PartialHours` | yes | **yes** | moved to the next business day (Art. 224 §1º) |
| `system_unavailability` | `SystemUnavailable` | yes | **yes** | moved to the next business day (Art. 224 §1º), **only if it qualifies** (#98: act grants, or > 60 min 6h–23h, or any 23h–24h); otherwise no effect |

`CourtHoliday` behaves like `Holiday` for procedural deadlines; it only matters for extrajudicial substantive deadlines,
which a court-only day never extends (#98; [deadlines.md §2a, item 2](deadlines.md)).

**Safety rule:** an outage or partial-hours entry never makes the engine skip a day in the middle of a count, because
that would make the date later (the unsafe direction). Partial hours and outages are single-day entries with a time.

When several sources cover one day, national statutory days from code win, then the most excluding entry:
holiday → recess → no court business → suspension → partial hours → outage.

## 4. How a deadline uses the calendar

`models::deadline::court_calendar(firm_id, &court, from)` loads, **before** calling the engine:

- the court row for `J.TR` and, for a `J.TR/unit_id` reference, the unit and its ancestors;
- the current, `active` entries that are global or the firm's own, end on or after the trigger date, and match by
  scope (national; same segment; same tribunal; the unit or one of its ancestors);
- the court's complete years.

It returns a pure `CourtCalendar` (delegating national days to `NationalCalendar`); `CourtCalendar::calculate` runs the
engine and adds coverage warnings. Entries limited to electronic or physical records are **not applied** while cases
do not record their medium (earlier date, conservative); they appear in the `court_calendar_records_specific` warning.

**Warnings:**

- `court_calendar_missing` and `movable_court_holidays_not_applied` are removed when the court has at least one
  complete year.
- `court_calendar_year_missing` names any year of the calculation window without a complete calendar (e.g. a TJSP
  deadline reaching 2028).
- TRT2 and TRF3 have no complete year yet, so their deadlines keep `court_calendar_missing`.

**Trail:** each calculation stores `calendar_entries: [{entry_key, revision}]`, the revisions in force during its
window (rule version `2026-12-03.2`). Skipped days cite the entry's legal basis.

**Deadline form:** the free-text `court_ref` is now a select of seeded courts and units (`TJSP — 8.26`,
`TJSP — Comarca de São Paulo — 8.26/12`). Empty means "Tribunal não informado": the court in the case's CNJ number is
used, as before, or national rules only.

## 5. Recalculation: a fatal date never changes silently

When an entry becomes active (created, approved), is revised or is revoked, `recalculate_for_entry_change`:

1. selects open deadlines with stored engine inputs, of the entry's firm (or every firm for a global entry), whose
   window `[trigger_date, fatal_deadline]` intersects the old or new revision's dates and whose court the scope can
   match;
2. recomputes each one with the current calendar;
3. marks earlier pending reviews of that deadline `superseded`;
4. if the fatal date differs, stores a `pending` `deadline_reviews` row (old and new fatal and soft dates, reason, new
   trail) and logs `deadline.review_created`.

The deadline itself is untouched. The **Prazos** page lists pending reviews to everyone with `law.cases.view`; a user
with `law.cases.manage` accepts (the deadline gets the new dates and trail; `deadline.recalculation_accepted`) or
dismisses (`deadline.recalculation_dismissed`). A proposal that moves the date earlier is highlighted.

Only fatal-date changes create reviews. A change that only moves the internal target leaves the deadline as it is.

## 6. Who maintains what (owner decisions, 2026-12-03)

| Action | Who | Log |
| --- | --- | --- |
| View the calendar and suggestions | `law.calendar.view` (Administrator, Advogado Autônomo, Advogado Supervisionado) | — |
| Create, revise, revoke **firm** entries; approve or reject suggestions | `law.calendar.manage` (Administrator; admins can grant it to other profiles) | `calendar_entry.*` |
| Change **global** entries | nobody through the UI (403): seeds and the importer only | revision rows |
| Accept or dismiss a recalculation | `law.cases.manage` | `deadline.recalculation_*` |

There is no second-person verification: an entry takes effect when saved. Approving a global suggestion copies it into
an **active entry owned by the firm**; the global suggestion stays for other firms. Rejecting records a `rejected`
firm entry with the same import identity.

## 7. TJSP importer

`jobs::ImportTjspCalendar` runs daily at 05:00 and returns immediately unless `TJSP_CALENDAR_IMPORT_ENABLED=true`
(default false). `TJSP_CALENDAR_MUNICIPALITIES` (comma-separated, default `São Paulo`) lists the municipalities to
query, for the current and next year:

1. `POST /AutoComplete/ListarMunicipios` (`texto`) for the municipality code;
2. `GET /CanaisComunicacao/Feriados/PesquisarFeriados` and `PesquisarSuspensoes` (`nomeMunicipio`, `codigoMunicipio`,
   `ano`).

Rules:

- The `Data` text is parsed (`dd/MM/yyyy` or `dd/MM/yyyy a dd/MM/yyyy`), never the `/Date(ms)/` epoch.
- Suspension rows that lie inside 07–20/01 and do not close the court (no "expediente") are dropped, because Art. 220
  CPC already applies.
- Rows are deduplicated by a normalized key: kind, date text, description, and the municipality for municipal rows.
  Statewide (`PROVIMENTO CSM`) and national (`CNJ` + `TERRITÓRIO NACIONAL`) rows omit the municipality. Rows already
  covered by an active global entry with the same scope and dates are skipped.
- Each new row becomes a **global `suggested`** entry with a guessed scope (national, tribunal or the comarca),
  type and records. The reviewer must check them: suspensions are often limited to listed varas.
- Tests use `client::fake()` with fixtures in `tests/fixtures/tjsp/` and `prevent_stray_requests()`.

## 8. Seeded reference data

Seeded by `database/seeders/court_calendar.rs` (idempotent by `import_source = "seed"` and a stable key; existing
rows are never updated). Dates applied by code are not repeated.

- **TJSP 2026, active:** Provimento CSM nº 2.813/2025 (DJE 25/11/2025), as amended by Provimento CSM nº 2.845/2026:
  Carnaval 16–17/02; Quarta-feira de Cinzas 18/02 from 13h (partial hours); 02/04 and 03/04; 20/04; 04/06; 05/06;
  09/07 Data Magna; 10/07; **30/10** Dia do Servidor (moved from 28/10); 07/12; 08/12; recess 01–06/01 and 20–31/12
  (RITJSP Art. 116 §2º); São Paulo city anniversary 25/01 for the Comarca de São Paulo.
- **TJSP 2027, active:** Provimento CSM nº 2.850/2026 (DEJESP 17/11/2026): 08–09/02; 10/02 from 13h; 25/03; 26/03;
  27/05; 28/05; 09/07; 06/09; 11/10; 28/10; 01/11; 08/12; recess 01–06/01 and 20–31/12.
- **TRT2, active, year not complete:** 01/11/2026 (Todos os Santos) and the recess 20/12/2026–06/01/2027, from TRT2's
  official calendar page.
- **TRF3, suggested only:** 02/03/2026 (Portaria CATRF3R 53/2026), 20/04 and 05/06/2026 (Portaria CATRF3R 48/2025). The
  TRF3 hosts were unreachable during the spike, so none of this is confirmed.
- **CNJ Portaria Presidência 551/2026** (12–13/11/2026, national deadline suspension), **suggested only** (TODO(legal)
  L9).

The TJSP data comes from TJSP's own feed as recorded in spike 0008 (2026-12-02). It was not re-fetched for #25.

## 9. TODO(legal)

The spike's list (L1–L11) still applies. Items that the implementation depends on:

- **L2:** whether Law 5.010/1966 Art. 62 binds the regional labour courts. TRT2's 01/11 and recess come from its own
  calendar. Since #98 the engine applies Art. 62 to the TST (and STJ, TSE, STM), because the article names the
  "Tribunais Superiores"; see [deadlines.md §2a](deadlines.md).
- **L4:** whether a court-open `deadline_suspension` day counts as a business day for the publication date (Art. 224
  §2º). The engine treats it as a business day.
- **L5:** whether entries limited to physical or electronic records, or in-person-only suspensions, affect other cases.
  Medium-specific entries are not applied until cases record their medium (TODO(#23)).
- **L6, L10:** which outages qualify (Res. 185 "ou" vs Res. 455 "e"; start day vs end day only; whether the court's
  certidão suffices). Since #98 the entry records the facts and the engine applies "or" (later date), with a warning
  giving the unextended date when only one condition is met and no act grants it. A qualifying outage moves both the
  start and the end day; a non-qualifying one moves neither (earlier date). Open: the "or" reading itself, and
  whether the compiled Res. 455 changed Art. 8º (the CNJ site returns 403 to our fetcher).
- **L9:** whether CNJ Portaria 551/2026 binds every segment. Seeded as a suggestion.
- **L11:** whether SP Law 9.497/1997 (Data Magna) is in force. TJSP lists 09/07 in its own Provimentos.
- **New, L12:** Recurring municipal holidays (e.g. São Paulo's 25/01) were seeded only for the year the feed returned
  (2026); the importer suggests later years.
