# Court calendar (Calendário forense)

> Issue #25 (`needs-legal-review`). Design: [ADR 0012](../adr/0012-per-court-calendar.md). Research and sources:
> [spike 0008](../spikes/0008-court-calendar-sources.md). Engine: [deadlines.md](deadlines.md).
>
> Code: `src/support/deadlines/court_calendar.rs` (pure, in-memory), `src/models/calendar_entry/mod.rs` (loader and
> writes), `src/models/deadline_review.rs` (recalculation), `src/services/tjsp_calendar.rs` (importer),
> `src/services/calendar_refresh.rs` (yearly coverage check, #102), `database/seeders/court_calendar/` (reference
> data). Tests: `tests/court_calendar_engine.rs` (rules), `tests/court_calendar/` (HTTP, tenancy, reviews),
> `tests/court_calendar_2027.rs` (2026–2027 seeds, #97), `tests/court_calendar_expanded.rs` (#102) and
> `tests/tjsp_calendar_import.rs` (importer).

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
| `courts` | global | `segment` (J), `tribunal_code` (TR), acronym, name, UF, `time_zone` (IANA, nullable, #103). Seeded (18 courts): TJSP 8.26, TRF3 4.03, TRT2 5.02, STF 1.00, STJ 3.00, TST 5.00, TSE 6.00, STM 7.00, TJRJ 8.19, TJMG 8.13, TJRS 8.21, TRF1 4.01, TRF2 4.02, TRF4 4.04, TRT1 5.01, TRT3 5.03, TRT4 5.04, TRT15 5.15 (#102). |
| `court_units` | global | Optional hierarchy (`parent_id`): comarca, foro regional, subseção, fórum, vara… `external_code` holds the court's own code (TJSP municipality `7066`). `time_zone` (nullable) when the unit's differs from the court's (#103). |
| `court_calendar_years` | global | A year whose calendar is complete for the court (its annual act transcribed). Seeded: TJSP, TRF3, TRT2, STJ and TST for 2026 and 2027 (#97, #102, #104). |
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
which a court-only day never extends (#98; [deadlines.md §2a, item 2](deadlines.md)). A `holiday` entry marked
**`civil_holiday`** ("Também é feriado civil" on the form) is a state or municipal civil holiday: the engine reads it as
`Holiday`, so it does extend extrajudicial deadlines (owner decision 2026-12-03). Mark it only when the law makes the day
a holiday in the whole scope of the entry. The flag is ignored on other entry types; changing it creates a revision
like any other edit, and the seeder appends a revision to databases seeded before the flag existed.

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
- `court_unit_not_chosen` (#430): the court has at least one active unit-scoped entry the firm can see (global or its
  own), and the calendar was loaded without a unit (none chosen, or one that is not of this court), so city holidays
  are not in it. Forward deadlines may come out early; counting back from a hearing they may come out **late**, and
  the message says so. It is stored in the calculation trail like every warning.
- `court_unit_without_calendar` (#430): a unit was chosen but, for a year of the calculation window, has no active
  unit-scoped entry of its own that the firm can see and the engine applies (e.g. the JFSP subseções of Santos and
  Campinas, the JFSP subseção of São Paulo in 2027, or a TJSP comarca whose imported rows are still suggestions). The
  message names the years. An entry of another year, or one limited to electronic or physical records, covers nothing.
  A parent's days do not count as the unit's, so a fórum that only inherits its city's days warns too. Same direction
  rule as above.
- Both came with `rule_version` `2026-12-22.1`. They change no date, and deadlines stored before do not gain them.
- TJSP, TRF3 and TRT2 have complete years for 2026 and 2027 (#97); a deadline reaching 2028 gets
  `court_calendar_year_missing`.

**Trail:** each calculation stores `calendar_entries: [{entry_key, revision}]`, the revisions in force during its
window (rule version `2026-12-03.2`). Skipped days cite the entry's legal basis.

**Deadline form:** the free-text `court_ref` is now a select of seeded courts and units (`TJSP — 8.26`,
`TJSP — Comarca de São Paulo — 8.26/12`). Empty means "Tribunal não informado": the court in the case's CNJ number is
used, as before, or national rules only. Since #519 the comarca written on the case chooses the unit too, when it is
exactly one known place; otherwise the form asks once and the case keeps the answer (`models::case_court`,
[ADR 0098](../adr/0098-criminal-deadlines-and-the-calendar-of-a-case.md)). The comarca counts only while the case is in the
first instance, and a superior court named on the case or the act wins over the CNJ number. The publication forms offer only the units of the case's court
(publications.md, "Triage"; publication-reviews.md §3).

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
dismisses (`deadline.recalculation_dismissed`). While a filing of the deadline waits for its double check, the proposal waits too. An acceptance counts the deadline again and is
refused when the date changed after the proposal, or when the count now gives another date than the proposal (a portal date may
have reached the deadline). It enters the history of the deadline. A deadline whose date was set by hand gets no proposal
(#519, [ADR 0097](../adr/0097-changing-a-deadline.md)). A proposal that moves the date earlier is highlighted.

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

Seeded by `database/seeders/court_calendar.rs`, idempotently by `import_source = "seed"` and a stable key. Rows are
never updated in place. A seed with a `revision_reason` whose content differs from the stored current revision gets
a new revision (append-only); #97 used this to turn the #25 TRF3 suggestions into entries and to fix the TRT2 basis
text. Dates applied by code are not repeated:

- national holidays, for every court;
- Lei 5.010/1966 Art. 62 (Carnaval, Holy Week Wednesday to Sunday, 11/08, 01/11, 08/12, 20/12–06/01), for J = 4
  only.

Every source below is official and was read on **2026-12-03**, except where noted.

### TJSP (8.26), complete for 2026 and 2027

- **2026:** Provimento CSM nº 2.813/2025 (DJE 25/11/2025), as amended by Provimento CSM nº 2.845/2026:
  - Carnaval 16–17/02;
  - Quarta-feira de Cinzas 18/02 from 13h (partial hours);
  - 02/04 and 03/04;
  - 20/04, 04/06, 05/06;
  - 09/07 Data Magna and 10/07;
  - **30/10** Dia do Servidor (moved from 28/10);
  - 07/12 and 08/12;
  - recess 01–06/01 and 20–31/12 (RITJSP Art. 116 §2º).
- **2027:** Provimento CSM nº 2.850/2026 (DEJESP 17/11/2026): 08–09/02; 10/02 from 13h; 25/03; 26/03; 27/05; 28/05;
  09/07; 06/09; 11/10; 28/10; 01/11; 08/12; recess 01–06/01 and 20–31/12.
- **Comarca de São Paulo (7066):** 25/01/2026 (source: spike 0008) and 25/01/2027 (#97). The TJSP feed
  `PesquisarFeriados` returns "FUNDAÇÃO DA CIDADE DE SÃO PAULO 25/01/2027" for municipality 7066 and year 2027.
- TJSP data comes from <https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ExpedienteForense>.

### TRF3 (4.03), complete for 2026 and 2027

J.TR 4.03 covers both the Tribunal and the first instance (Seções Judiciárias de SP and MS). Each instance has its own
annual act, and both acts list the same court-wide days for 2026 and for 2027. Entries cite both.

| Year | Tribunal | First instance |
| --- | --- | --- |
| 2026 | [Portaria CATRF3R nº 48, de 29/08/2025](https://www.trf3.jus.br/documentos/seju/Feriados/2025/Portaria_CATRF3R_12304053.pdf), amended by [CATRF3R nº 58, de 07/07/2026](https://www.trf3.jus.br/documentos/seju/Feriados/2025/SEI_13298862_Portaria_CATRF3R_58.pdf) | [Portaria CJF3R nº 764, de 29/08/2025](https://web.trf3.jus.br/atos-normativos/atos-normativos-dir/Conselho%20da%20Justi%C3%A7a/Portarias/2025/Portaria0764.htm) |
| 2027 | [Portaria CATRF3R nº 59, de 27/08/2026](https://www.trf3.jus.br/documentos/seju/Feriados/2027/Portaria_CATRF3R_13451408.pdf) (DE Adm. nº 161, 01/09/2026) | [Portaria CJF3R nº 867, de 27/08/2026](https://web.trf3.jus.br/atos-normativos/atos-normativos-dir/Conselho%20da%20Justi%C3%A7a/Portarias/2026/Portaria0867.htm) (same DE) |

The Tribunal also publishes the calendar PDFs on <https://www.trf3.jus.br/seju/calendario-dos-feriados>:
[2026, updated 25/06/2026](https://www.trf3.jus.br/documentos/seju/Feriados/2025/2026_-_calendario_de_feriados_-_at_25.06.2026.pdf)
and
[2027, updated 01/09/2026](https://www.trf3.jus.br/documentos/seju/Feriados/2027/2027_calendario_de_feriados_de_2027-_made_01.09.2026.pdf).
The 2027 file name says `made`, not `atualiz`. The TRF3 hosts answer only to requests with browser-like headers.

- **Court-wide, 2026:**
  - 18/02 partial hours from 14h in SP and 13h in MS. Both are 17:00 UTC (Art. 3º).
  - 20/04 and 05/06 (Art. 2º; these were the #25 suggestions, now revision 2).
  - 04/06 Corpus Christi and 30/10 Dia do Servidor (Art. 1º).
- **Court-wide, 2027:**
  - 10/02 partial hours from 14h in SP and 13h in MS (Art. 3º).
  - 27/05 Corpus Christi (Art. 1º).
  - 28/05, 06/09 and 11/10 (Art. 2º). 11/10 closes the whole court. In MS it is also the state's creation holiday:
    Art. 1º lists it and Art. 2º §2º says so. It is **not** MS-only.
  - 29/10 Dia do Servidor (Art. 1º).
- **Units**, created by the seeder with `external_code`:
  - **Sede do Tribunal em São Paulo (`trf3-sede-sp`):**
    - 09/07/2026, under CATRF3R 58, which limited it to the seat and excluded MS;
    - 25/01/2027 and 09/07/2027 (CATRF3R 59);
  - **Edifício Sede — Torre Sul (`trf3-sede-torre-sul`, `kind = "forum"`, child of `trf3-sede-sp`, #102 / #81 I9):**
    - 02/03/2026, Portaria CATRF3R nº 53/2026: **active** deadline suspension scoped strictly to this building unit so
      it never extends deadlines on parent `trf3-sede-sp` or `jfsp`.
  - **Turma Regional de Mato Grosso do Sul (`trf3-turma-ms`):** 26/08/2026 (CATRF3R 58) and 26/08/2027 (CATRF3R 59),
    the anniversary of Campo Grande.
  - **Seção Judiciária do Estado de São Paulo (`jfsp`):** 09/07/2026 and 09/07/2027 (CJF3R 764 and 867, "somente no
    Estado de São Paulo").
  - **1ª Subseção — São Paulo (`jfsp-01`, child of `jfsp`):** 25/01/2026 is **active** (`civil_holiday: true`,
    [Portaria DFORSP 338/2026](https://www.jfsp.jus.br/servicos-judiciais/calendarios-dos-feriados/)); 25/01/2027 stays
    a **suggestion** until the 2027 Portaria DFORSP is published in January (tracked by the yearly refresh checklist).
  - **2ª Subseção — Santos (`jfsp-02`)** and **5ª Subseção — Campinas (`jfsp-05`)**: seeded as children of `jfsp` to
    support multi-subseção scoping (#102).
- **Not seeded:**
  - Portarias CATRF3R 56 and 57/2026 (World Cup days, 24/06 and 29/06/2026). They allow remote work and shorten
    in-person service, but they do not close the court or suspend deadlines (see L5).
  - 24/12 and 31/12, which Art. 62 I already covers.

### TRT2 (5.02), complete for 2026 and 2027

Sources are the TRT2's own acts in its normative repository (Basis). The annexes match the calendar page
<https://ww2.trt2.jus.br/servicos/agenda/feriados-e-suspensoes-de-expediente>, which cites the act for every event.

- [Portaria GP nº 50, de 02/10/2025](https://basis.trt2.jus.br/handle/123456789/17686) (DEJT-2 Adm. nº 4322) sets the
  2026 calendar.
- [Portaria GP nº 19, de 12/08/2026](https://basis.trt2.jus.br/handle/123456789/18580) (DEJT-2 Adm. nº 4537) sets the
  2027 calendar.
- [Portaria GP/CR nº 15/2025](https://basis.trt2.jus.br/handle/123456789/17736) and
  [Portaria GP/CR nº 30/2026](https://basis.trt2.jus.br/handle/123456789/18973) add deadline suspensions after the
  recess.

Lei 5.010/1966 Art. 62 is not applied by code to J = 5 (L2), so every region-wide day in the annexes is seeded except
the national holidays:

- **2026:**
  - recess 01–06/01;
  - deadline suspension 21–23/01 (GP/CR 15/2025);
  - Carnaval 16–17/02, and 18/02 (a full suspension of business, not partial hours);
  - Semana Santa 01–05/04;
  - 20/04, 05/06, 09/07 and 10/07;
  - **10/08** (Cursos Jurídicos, brought forward from 11/08) and 30/10;
  - 01/11;
  - **07/12** (Dia da Justiça, brought forward; TRT2 works on 08/12/2026);
  - recess 20/12/2026–06/01/2027.
- **2027:**
  - deadline suspension 21–22/01 (GP/CR 30/2026);
  - Carnaval 08–09/02, and 10/02 (full suspension);
  - Semana Santa 24–28/03;
  - 28/05, 09/07, 11/08, 06/09, 11/10 and 29/10;
  - 01/11 and 08/12;
  - recess 20–31/12.
- **Município de São Paulo (sede) (`trt2-sao-paulo`):** 25/01 and Corpus Christi (04/06/2026, 27/05/2027).
  GP/CR 30/2026 Art. 1º parágrafo único confirms that counting resumes in the city on 26/01/2027 because of the
  25/01 holiday.
- **Fórum-level child units under `trt2-sao-paulo` (#102 / #81 I9):** `trt2-forum-rui-barbosa` (Fórum Trabalhista Ruy
  Barbosa), `trt2-forum-zona-sul` (Fórum Trabalhista da Zona Sul) and `trt2-forum-zona-leste` (Fórum Trabalhista da Zona
  Leste), `kind = "forum"`, so single-building suspensions can be recorded without affecting the whole region.
- **Other TRT2 municipalities (#102):** 20 major Grande SP & Baixada Santista municipalities seeded under TRT2
  (`trt2-guarulhos`, `trt2-santos`, `trt2-osasco`, `trt2-barueri`, `trt2-santo-andre`, `trt2-sao-bernardo`,
  `trt2-sao-caetano`, `trt2-diadema`, `trt2-maua`, `trt2-mogi-das-cruzes`, `trt2-suzano`, `trt2-carapicuiba`,
  `trt2-cotia`, `trt2-taboao-da-serra`, `trt2-praia-grande`, `trt2-sao-vicente`, `trt2-cubatao`, `trt2-guaruja`,
  `trt2-santana-de-parnaiba`, `trt2-poa`) citing Portarias GP 50/2025 & GP 19/2026. Only holidays backed by a verified
  municipal law carry `civil_holiday: true` — including Corpus Christi only on São Paulo capital, Guarulhos (Lei
  7.470/2016), Santos, Osasco (Lei 984/1970), Barueri, Santo André (Lei 2.634/1967) and São Bernardo do Campo (Lei
  1.493/1967), plus verified fixed holidays (Santos 26/01 Lei Orgânica & 08/09, Guarulhos 08/12, Osasco 19/02 Lei
  3.830/2004, Barueri 24/06 Lei 21/1967, Santo André 08/04, São Bernardo 20/08, Diadema 08/12 Lei 280/1967, Mauá 08/12
  Lei 1.235/1972, and Cotia 08/09 Lei 1.484/2009). All other TRT2 municipal holidays and Corpus Christi entries keep
  `civil_holiday: false` with `TODO(legal)` so procedural deadlines honor TRT2 closures without wrongly extending
  extrajudicial substantive deadlines; Guarujá 30/06 and Poá 24/06 stay `suggested` (`civil_holiday: false`) pending
  legal confirmation.
- **TJSP interior/metro comarcas (#102):** 12 major comarcas (`tjsp-guarulhos`, `tjsp-santos`, `tjsp-osasco`,
  `tjsp-barueri`, `tjsp-santo-andre`, `tjsp-sao-bernardo`, `tjsp-campinas`, `tjsp-ribeirao-preto`, `tjsp-sorocaba`,
  `tjsp-sao-jose-dos-campos`, `tjsp-jundiai`, `tjsp-bauru`) for 2026 & 2027 without duplicating statewide Provimento CSM
  days, following the same conservative `civil_holiday` rule (`civil_holiday: true` only for verified municipal laws;
  Campinas 08/12 and other unverified interior comarcas stay `active` with `civil_holiday: false` and `TODO(legal)`).
- **Not seeded:**
  - fórum-level suspensions of in-person service (Portarias GP/CR, e.g. 3/2026 Edifício Sede, 7/2026 Zona Sul,
    20/2026 12ª VT) are never applied court-wide; firms record them on the matching fórum unit when relevant.
- The two #25 rows `trt2-2026-todos-os-santos` and `trt2-2026-recesso` got revision 2. Their dates did not change;
  the basis now cites the portarias instead of "não confirmada".

### São Paulo capital (Lei Municipal nº 14.485/2007, Art. 10)

The [Câmara Municipal text](https://saopaulo.sp.leg.br/iah/fulltext/leis/L14485.pdf) says: "São considerados feriados
no Município da Capital, para efeito do que determina o art. 2° da Lei Federal n° 9.093, de 12 de setembro de 1995,
os dias 25 de janeiro, 02 de novembro, 20 de novembro, sexta-feira da Semana Santa e Corpus Christi." 02/11 and 20/11
are national holidays.

| Day | TJSP | TRF3 | TRT2 |
| --- | --- | --- | --- |
| 25/01 | Comarca 7066 (2026, 2027) | Sede (2027; 2026 was a Sunday); 1ª Subseção 2027 is a suggestion | `trt2-sao-paulo` (2026, 2027) |
| Sexta-feira Santa | Statewide (Provimentos CSM) | Code (Art. 62 II) | Region-wide (Semana Santa) |
| Corpus Christi | Statewide | Court-wide (CATRF3R/CJF3R) | `trt2-sao-paulo` |

### STF (1.00), #104 — no year marked complete

Sources (read 2026-12-03): RISTF (local copy of the official PDF); STF news on noticias.stf.jus.br.

- RISTF art. 78: "O ano judiciário no Tribunal divide-se em dois períodos, recaindo as férias em janeiro e julho.
  § 1º Constituem recesso os feriados forenses compreendidos entre os dias 20 de dezembro e 6 de janeiro, inclusive."
  (Emenda Regimental 50/2016.)
- RISTF art. 105: "Não correm os prazos nos períodos de férias e recesso, salvo as hipóteses previstas em lei ou neste
  Regimento. § 1º Nos casos deste artigo, os prazos começam ou continuam a fluir no dia de reabertura do expediente."

| Entries | Type | Basis |
| --- | --- | --- |
| Recess 01–06/01 and 20–31/12, 2026 and 2027 | `recess` | RISTF art. 78 §1º |
| Férias 07–31/01/2026 | `deadline_suspension` | RISTF arts. 78 and 105; STF announced deadlines suspended to 31/01/2026 (the act itself was not found) |
| Férias 02–31/07/2026 | `deadline_suspension` | Portaria STF 124, de 08/06/2026 (Diretoria-Geral), per STF news of 01/07/2026 |
| Férias 07–31/01/2027 and 02–31/07/2027 | `deadline_suspension`, **active** | RISTF arts. 78 and 105 only: the 2027 act is not published (checked 2026-12-03); the entry's basis says so |
| 2026: Semana Santa 01–03/04, 04–05/06, 10/08, 11/08, 30/10 | `no_court_business` / `holiday` | Portaria GDG 189, de 26/09/2025, as announced in STF news |
| Carnaval, Semana Santa, 11/08, 01/11, 02/11, 08/12 and 20/12–06/01, every year | none: applied by code | Lei 5.010/1966 Art. 62, at the STF since rule `2026-12-04.7` (#81 round 2, H4). 2027 closures outside Art. 62 wait for the STF's 2027 act |

### STJ (3.00), #104 — 2026 and 2027 complete

The recess and the Art. 62 days are applied by code (#98). Source for the rest: the STJ's 2026 calendar
(stj.jus.br, `Calendario_STJ_2026.pdf`, which also lists the 2027 holidays).

| Entries | Type | Basis |
| --- | --- | --- |
| Férias 07–31/01/2026 | `deadline_suspension` | Portaria STJ/GP 941/2025 (suspension 20/12/2025–31/01/2026), via STJ news republished by ARPEN-SP |
| Férias 02–31/07/2026 | `deadline_suspension` | Portaria STJ/GP 455/2026 (STJ news, 29/06/2026); LC 35/1979 Art. 66 §1º; RISTJ arts. 81 and 106 |
| Férias 07–31/01/2027 and 02–31/07/2027 | `deadline_suspension`, active | RISTJ arts. 81 and 106 (Regiment basis; the 2027 portarias are not published) |
| Corpus Christi 04/06/2026 and 27/05/2027 | `no_court_business` | STJ calendar (the only STJ day the code doesn't know) |

RISTJ art. 81 (férias 2–31/01 and 2–31/07; recess 20/12–06/01) and art. 106 ("Não correm os prazos no período aludido
no art. 81, § 2º, inciso I, e nas férias, salvo nas hipóteses previstas em lei.") were read from secondary sources:
the STJ's own RISTJ PDF returned 404 (TODO(legal)).

### TST (5.00), #102 — 2026 and 2027 complete

Lei 5.010/1966 Art. 62 (Carnaval, Semana Santa, 11/08, 01/11, 08/12, 20/12–06/01) is applied by code to the TST, so only
court-specific days from the official joint acts are seeded:

- **2026 (`Ato Conjunto TST.CSJT.GP nº 61, de 17/10/2025`):** Quarta-feira de Cinzas 18/02 (`partial_hours` from 14h),
  20/04 (`no_court_business`), Corpus Christi 04/06 (`no_court_business`), 05/06 (`no_court_business`), 10/08
  (`no_court_business`), Dia do Servidor moved to 30/10 (`no_court_business`), 07/12 (`no_court_business`).
- **2027 (`Ato Conjunto TST.CSJT.GP nº 63, de 06/11/2026` + `Ato Conjunto TST.CSJT.GP nº 82/2026`):** deadline
  suspension 21–22/01 (`deadline_suspension`, Ato Conjunto 82/2026), Quarta-feira de Cinzas 10/02 (`partial_hours` from
  14h), Corpus Christi 27/05 (`no_court_business`), 28/05 (`no_court_business`), 06/09 (`no_court_business`), 11/10
  (`no_court_business`), Dia do Servidor 29/10 (`no_court_business`).

### TSE (6.00) and STM (7.00), #102 — no year marked complete

Lei 5.010/1966 Art. 62 is applied by code to both courts. Because only partial acts were verified, neither court has a
`court_calendar_years` row yet (`court_calendar_year_missing` remains active):

- **TSE:** Portaria TSE nº 732/2026 recess (20/12/2026–06/01/2027, `recess`, `active`) and deadline suspension
  (07/01/2027–31/01/2027, `deadline_suspension`, `active`, citing Portaria TSE nº 732/2026, CPC Art. 220 and Res. TSE
  nº 23.478/2016 — note that peremptory electoral-period deadlines are excluded from suspension); Corpus Christi and Dia
  do Servidor for 2026 and 2027 seeded as `suggested` (`TODO(legal)` — verify full annual act).
- **STM:** Corpus Christi and Dia do Servidor for 2026 and 2027 seeded as `suggested` (`TODO(legal)` — verify full
  annual act).

### Additional regional and state courts (#102) — no year marked complete

Seeded in `courts` with confirmed recesses, state civil holidays (`civil_holiday: true`) and labor segment suspensions,
without `court_calendar_years` rows until each court's full annual holiday act is transcribed:

- **TJRJ (`8.19`):** recess 20/12–06/01 (`Ato Normativo Conjunto TJ/CGJ/2VP nº 17/2026`; `Ato Executivo 173/2026`);
  Dia de São Jorge 23/04 (`civil_holiday: true`, `Lei Estadual RJ nº 5.198/2008`).
- **TJMG (`8.13`):** recess 20/12–06/01 (`Portaria Conjunta TJMG nº 1.891/PR/2026`; `Resolução TJMG nº 969/2021`).
- **TJRS (`8.21`):** recess 20/12–06/01 (`Ato TJRS nº 013/2024-OE`); Revolução Farroupilha 20/09 (`civil_holiday: true`,
  `Constituição RS Art. 6º` & `Lei Estadual RS nº 9.093/1995`).
- **TRF1 (`4.01`):** Corpus Christi 04/06/2026 and 27/05/2027 (`suggested`, `TODO(legal)`). Art. 62 (including recess
  20/12–06/01) applied by code.
- **TRF2 (`4.02`):** Corpus Christi 2026/2027 (`suggested`, `TODO(legal)`). Art. 62 applied by code.
- **TRF4 (`4.04`):** Corpus Christi 2026/2027 (`suggested`, `TODO(legal)`). Art. 62 (including recess 20/12–06/01)
  applied by code.
- **TRT1 (`5.01`), TRT3 (`5.03`), TRT4 (`5.04`), TRT15 (`5.15`):** recess 20/12–06/01 (`Lei 5.010/1966 Art. 62 I`;
  `Resolução CSJT`), labor deadline suspension 21–22/01/2027 (`Ato Conjunto TST.CSJT.GP nº 82/2026`), plus state civil
  holidays for RJ (23/04 on TRT1), RS (20/09 on TRT4) and SP (09/07 on TRT15).

### Yearly calendar refresh job (#102)

`services::calendar_refresh::check_next_year_calendar_coverage(today)` (dispatched by
`jobs::CheckCourtCalendarCoverage`, scheduled on Mondays at 11:00 UTC in Q4/January via `.on_one_runner()` and
`.without_overlapping_for(1h)`) inspects active courts used by each firm's open cases and deadlines (plus default courts
TJSP, TRF3 and TRT2) for `today.year() + 1`. When any active court lacks a `court_calendar_years` row or has pending
`suggested` entries for next year (such as `jfsp-01` 25/01 awaiting the yearly Portaria DFORSP), it sends one idempotent
in-app notification (`kind = "calendar.next_year_missing"`, deduped per `(firm_id, user_id, next_year)`) to active firm
members with `law.calendar.manage`, linking to `/erp/juridico/calendario/sugestoes`.

### National

**CNJ Portaria Presidência 551/2026** (12–13/11/2026, national deadline suspension) is seeded as a **suggestion**
only (TODO(legal) L9).

## 9. TODO(legal)

A stored `legal_basis` keeps its `TODO(legal)` pointer until the final legal review, but no page shows it:
`support::legal_notes` turns it into "a confirmar" where calculations, calendar entries and review reasons are sent to a
page (#426).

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
- **L12:** Recurring municipal holidays are seeded only for years an official source confirms. São Paulo's 25/01 is
  now seeded for 2026 and 2027 at TJSP, TRF3 (seat) and TRT2. At the TRF3 first instance, 2027 is a suggestion until
  the DFORSP portaria is published.
- **New, L13 (#97):** TRF3 J.TR 4.03 covers two instances with separate acts (CATRF3R and CJF3R). The court-wide days
  match in 2026 and 2027. If a later year diverges, court-wide entries would need instance units.
- **New, L14 (#97):** TRT2's region-wide days that cite Lei 5.010/1966 (Carnaval, Semana Santa, 11/08, 01/11, 08/12,
  recess) come from its Portaria GP, not from code. The question of whether Art. 62 binds J = 5 (L2) does not change
  the result while the portaria lists them.
- **New, L15 (#97):** Ash Wednesday is partial hours at TRF3 (business from 14h; Art. 224 §1º moves a start or end
  day) but a full suspension of business at TRT2 (skipped).
