# Hearings and expert examinations (Audiências & Perícias)

> Issue #30. Code:
> - Models: `src/models/hearing.rs` and `src/models/expert_examination.rs`.
> - Handlers: `src/http/handlers/law/{court_events,hearings,expert_examinations,expert_examination_deadlines}.rs`.
> - Agenda union: `src/services/agenda/items.rs`.
> - UI: `resources/js/components/hearings/`, `resources/js/pages/Erp/Law/Hearings/Index.tsx`.
>
> Tests: `tests/hearings.rs`.

A case's hearings and court-ordered expert examinations live on the case dossier, on the "Audiências & Perícias" page, and on the shared agenda. Deadlines that come from an examination are created through the deadline engine (#24). This module never computes a date itself (AGENTS.md rule 5).

## 1. Sources

Statutory text was checked on **2026-12-03** against the official CPC on planalto.gov.br: https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm (Lei 13.105/2015). None of the provisions below carries a "Redação dada por" note. The page's character encoding is broken, so the quotes restore the accents and keep the wording.

### Hearings

- **Art. 334, caput:** "Se a petição inicial preencher os requisitos essenciais e não for o caso de improcedência liminar do pedido, o juiz designará audiência de conciliação ou de mediação com antecedência mínima de 30 (trinta) dias, devendo ser citado o réu com pelo menos 20 (vinte) dias de antecedência."
- **Art. 334 §5º:** "O autor deverá indicar, na petição inicial, seu desinteresse na autocomposição, e o réu deverá fazê-lo, por petição, apresentada com 10 (dez) dias de antecedência, contados da data da audiência."
- **Art. 334 §7º:** "A audiência de conciliação ou de mediação pode realizar-se por meio eletrônico, nos termos da lei."
- **Art. 358:** "No dia e na hora designados, o juiz declarará aberta a audiência de instrução e julgamento e mandará apregoar as partes e os respectivos advogados, bem como outras pessoas que dela devam participar."
- **Art. 937, caput** (sustentação oral): "Na sessão de julgamento, depois da exposição da causa pelo relator, o presidente dará a palavra, sucessivamente, ao recorrente, ao recorrido e, nos casos de sua intervenção, ao membro do Ministério Público, pelo prazo improrrogável de 15 (quinze) minutos para cada um, a fim de sustentarem suas razões, nas seguintes hipóteses, [...]"

### Expert examinations

- **Art. 465, caput:** "O juiz nomeará perito especializado no objeto da perícia e fixará de imediato o prazo para a entrega do laudo."
- **Art. 465 §1º:** "Incumbe às partes, dentro de 15 (quinze) dias contados da intimação do despacho de nomeação do perito: I - arguir o impedimento ou a suspeição do perito, se for o caso; II - indicar assistente técnico; III - apresentar quesitos."
- **Art. 465 §2º:** "Ciente da nomeação, o perito apresentará em 5 (cinco) dias: I - proposta de honorários; II - currículo, com comprovação de especialização; III - contatos profissionais [...]"
- **Art. 465 §3º:** "As partes serão intimadas da proposta de honorários para, querendo, manifestar-se no prazo comum de 5 (cinco) dias, após o que o juiz arbitrará o valor [...]"
- **Art. 466 §2º:** "O perito deve assegurar aos assistentes das partes o acesso e o acompanhamento das diligências e dos exames que realizar, com prévia comunicação, comprovada nos autos, com antecedência mínima de 5 (cinco) dias."
- **Art. 474:** "As partes terão ciência da data e do local designados pelo juiz ou indicados pelo perito para ter início a produção da prova."
- **Art. 477, caput:** "O perito protocolará o laudo em juízo, no prazo fixado pelo juiz, pelo menos 20 (vinte) dias antes da audiência de instrução e julgamento."
- **Art. 477 §1º:** "As partes serão intimadas para, querendo, manifestar-se sobre o laudo do perito do juízo no prazo comum de 15 (quinze) dias, podendo o assistente técnico de cada uma das partes, em igual prazo, apresentar seu respectivo parecer."

**Difference from the issue's paraphrase.** The issue describes Art. 465 §1º as "questions to the expert and an assistant expert". The statute lists three acts with the same 15-day term: challenging the expert (impedimento or suspeição), naming a technical assistant, and presenting quesitos. The derived deadline's default title names all three.

## 2. Data

### `hearings` (migration `2026_12_03_000700`)

| Column | Notes |
| --- | --- |
| `firm_id`, `legal_case_id` | Tenant and case. Both are required, and deleting either cascades |
| `hearing_type` | `conciliation` (conciliação/mediação, Art. 334), `instruction` (instrução e julgamento, Arts. 358 ff.), `oral_argument` (sustentação oral, Art. 937), `other` |
| `starts_at`, `ends_at` | UTC timestamps. `ends_at` is optional and must come after `starts_at` ("O término deve ser depois do início.") |
| `mode` | `in_person` (presencial), `virtual`, `hybrid` (híbrida) |
| `location`, `link` | ≤ 500 characters. In person needs a location; virtual needs a link; hybrid needs at least one of the two. `link` must be an http(s) URL |
| `status` | `scheduled` (designada, the default), `held` (realizada), `postponed` (adiada), `cancelled` (cancelada) |
| `responsible_user_id` | Responsible lawyer: an active member of the firm (nullable) |
| `outcome_notes` | Result and notes |
| `created_by_id` | Set by the server |

### `expert_examinations` (migration `2026_12_03_000701`)

| Column | Notes |
| --- | --- |
| `firm_id`, `legal_case_id` | As for hearings |
| `expert_name`, `specialty` | Perito and especialidade. The name is required |
| `appointment_order_date` | Date of the despacho de nomeação (Art. 465 caput). This is **not** the intimation date that starts Art. 465 §1º |
| `examination_at`, `examination_place` | Date, time and place of the examination (Art. 474). UTC timestamp, entered and shown in São Paulo time |
| `report_due_on` | The report deadline **as fixed by the judge** (Arts. 465 caput and 477 caput). It is typed in and never computed |
| `assistant_expert_name` | The party's assistente técnico |
| `fee_cents`, `currency` | Honorários periciais in integer cents plus `BRL` (ADR 0008). Typed as `1.234,56`; `1234.56` is rejected as ambiguous |
| `status` | `appointed` (perito nomeado, the default), `scheduled` (perícia agendada), `report_filed` (laudo entregue), `concluded` (concluída) |
| `responsible_user_id` | Responsible lawyer (nullable). The issue doesn't list it; it was added so the agenda's "Minhas tarefas" filter applies to examinations |
| `notes` | Notes |

Both tables are tenant-owned. Times follow the `Appointment` convention (`docs/domain/agenda.md`): `datetime-local` values are read as `America/Sao_Paulo` wall-clock times and stored in UTC. The server sends back each record's local day, its times and its `datetime-local` values, so the browser never converts time zones itself.

## 3. Routes and permissions

The module reuses `law.cases.view` and `law.cases.manage` and adds no permission.

| Method & path | Handler | Permission |
| --- | --- | --- |
| `GET /erp/juridico/audiencias-pericias` | `law::court_events::index` | `law.cases.view` |
| `POST /erp/juridico/audiencias` | `law::hearings::store` | `law.cases.manage` |
| `PUT /erp/juridico/audiencias/{id}` | `law::hearings::update` | `law.cases.manage` |
| `DELETE /erp/juridico/audiencias/{id}` | `law::hearings::destroy` | `law.cases.manage` |
| `POST /erp/juridico/pericias` | `law::expert_examinations::store` | `law.cases.manage` |
| `PUT /erp/juridico/pericias/{id}` | `law::expert_examinations::update` | `law.cases.manage` |
| `DELETE /erp/juridico/pericias/{id}` | `law::expert_examinations::destroy` | `law.cases.manage` |
| `POST /erp/juridico/pericias/{id}/prazos` | `law::expert_examination_deadlines::store` | `law.cases.manage` |

- `HearingPolicy` and `ExpertExaminationPolicy` map `view_any`/`view` to `law.cases.view` and `create`/`update`/`delete` to `law.cases.manage`, always in the record's firm.
- The forms' `ValidatesRequest::authorize` checks `law.cases.manage`, so a Collaborator gets **403** before any validation feedback.
- Every query filters by the current firm. Another firm's hearing or examination returns **404** on update, delete and the derived-deadline endpoint, and never appears on the page, the dossier or the agenda. Another firm's case in the form fails with "Selecione um processo do escritório."
- The responsible lawyer must be an active member of the firm who may see the case (#519). Editing may keep the current responsible member, even without access, while the case stays the same.

### Case visibility (sealed cases, #28)

Every case-linked check goes through `court_events.rs`: `can_see_case` is `LegalCasePolicy::view` (the firm, `law.cases.view` and the sealed-case allow-list, #28), and `visible_cases` / `find_visible_case` query with `LegalCase::visible_to`. `linkable_case` (form validation) calls `find_visible_case`. Case titles and numbers are read through `LegalCase::text()`. On the agenda, the hearing and examination queries filter with `scope.visible_case_ids()`.

## 4. UI

- **Case dossier:** "Audiências" and "Perícias" sections (`HearingsSection.tsx`, `ExpertExaminationsSection.tsx`), wrapped by `CaseCourtEvents.tsx`, which reads the `court_events` page prop. `law::cases::show` adds that single prop, built by `court_events::dossier_section`. Create and edit happen in dialogs (native `<dialog>`, labelled fields, errors linked with `aria-describedby`). A "Criar prazo" button on each examination opens the derived-deadline dialog.
- **Jurídico > "Audiências & Perícias":** the firm's hearings and examinations across visible cases for a period, from today to today + 90 days by default (at most 366 days).
  - Filters: kind, status, responsible member, case, and from/to.
  - The page lists hearings that start in the period. It lists examinations whose examination date or report due date falls in the period, plus open examinations with no date yet ("Sem data definida").
  - New hearings and examinations can be created from the page, with a case select. Closed and archived cases are not offered.
- **Agenda:** see section 6.

## 5. Derived deadlines (Art. 465 §1º and Art. 477 §1º CPC)

A derived deadline is always an explicit user action ("Criar prazo" on an examination). In a criminal case it is refused, also from a hearing: these are rules of the CPC, so the page leads to "Novo prazo", where the person chooses the kind of count (#519, [ADR 0098](../adr/0098-criminal-deadlines-and-the-calendar-of-a-case.md)). The `DerivedDeadlineRule` in `src/models/expert_examination.rs` fixes:

| Rule code | Citation | Length | Kind | Default title |
| --- | --- | --- | --- | --- |
| `art_465_1` | Art. 465 §1º CPC | 15 business days | procedural (Art. 219) | Quesitos, assistente técnico e impedimento/suspeição do perito |
| `art_477_1` | Art. 477 §1º CPC | 15 business days | procedural (Art. 219) | Manifestação sobre o laudo pericial e parecer do assistente técnico |

The user confirms the rest:
- the **trigger kind and date**: the intimation of the appointment order (465 §1º), or the intimation about the report (477 §1º);
- the doubling reason (Arts. 180/183/186/229, never inferred);
- the court (`J.TR`; blank uses the calendar of the case, ADR 0098);
- the assignee, by the one rule for deadlines ([ADR 0097](../adr/0097-changing-a-deadline.md)), and the internal-target offset.

The trigger date is **never prefilled** from `appointment_order_date` or from the report filing date. Neither date is the legal trigger, and using either would make the deadline wrong. The dialog shows the engine's live calculation trail, using the existing `GET /erp/juridico/prazos/calculo` preview.

On submit, the server builds the `DeadlineRequest` and calls `create_deadline_for_case`. That runs the engine and stores the trail, the warnings and `rule_version`, and it logs `deadline.created`. The deadline title always carries the citation: " (Art. 465 §1º CPC)" is appended when the user's title doesn't already contain it. The endpoint also logs `expert_examination.deadline_created` with `deadline_id`, `rule` and `legal_basis`, which links the deadline to the examination without a new column on `deadlines`.

Worked examples (tested):

| Scenario | Input | Result |
| --- | --- | --- |
| Art. 465 §1º, court 8.26 | availability Fri 04/09/2026; Mon 07/09 is a national holiday | publication Tue 08/09 → fatal **Tue 29/09/2026**, internal target Fri 25/09 |
| Art. 477 §1º, Fazenda Pública doubling (Art. 183) | published Mon 02/03/2026, 15 → 30 business days | fatal **Mon 13/04/2026** |

## 5a. Deadlines counted back from a hearing (#103, F4)

"Prazos da audiência" on a hearing in the case dossier creates one of four presets (`HearingDeadlineRule` in
`src/models/hearing.rs`). Route `POST /erp/juridico/audiencias/{id}/prazos` (`law.cases.manage` via `HearingPolicy::update`,
plus `DeadlinePolicy::create`; another firm's hearing or a sealed case the user can't see returns 404). Statutes from
the CPC (planalto.gov.br, local copy read 2026-12-03):

| Rule code | Hearing type | Citation | Days before | Who acts |
| --- | --- | --- | --- | --- |
| `art_334_5` | conciliation | Art. 334 §5º: "o réu deverá fazê-lo, por petição, apresentada com 10 (dez) dias de antecedência, contados da data da audiência." | 10 | defendant |
| `art_477_caput` | instruction | Art. 477: "O perito protocolará o laudo em juízo, no prazo fixado pelo juiz, pelo menos 20 (vinte) dias antes da audiência de instrução e julgamento." | 20 | expert |
| `art_477_4` | instruction | Art. 477 §4º: "O perito ou o assistente técnico será intimado por meio eletrônico, com pelo menos 10 (dez) dias de antecedência da audiência." | 10 | expert or technical assistant (intimation) |
| `art_455_1` | instruction | Art. 455 §1º: "[…] cumprindo ao advogado juntar aos autos, com antecedência de pelo menos 3 (três) dias da data da audiência, cópia da correspondência de intimação e do comprovante de recebimento." | 3 | the party's lawyer |

- The event date is the hearing's local day in the court's time zone (`time_zone_for`, G1), not a typed date.
- The engine counts back with `TriggerKind::BackwardFromEvent` (deadlines.md §2b F4): business days, hearing day
  excluded, never moved later. No doubling.
- A cancelled hearing, or a rule for another hearing type, is a validation error on `rule`.
- The title always carries the citation; the log row `hearing.deadline_created` has `legal_case_id`, `deadline_id`,
  `rule` and `legal_basis` (never case text).

Tested (`tests/deadline_round2_http/`): instruction hearing Thu 18/03/2027 at the TJSP, Art. 477 caput → **Thu
18/02/2027** (internal target Tue 16/02); conciliation hearing Thu 28/01/2027, Art. 334 §5º → **Mon 14/12/2026**
across the recess.

## 6. Agenda integration

`AgendaItem` gains two kinds, mirrored in `resources/js/components/agenda/types.ts`:

| Kind | Source | Date | Style |
| --- | --- | --- | --- |
| `hearing` | `Hearing` (not cancelled) | Local day of `starts_at`, with start and end time | Sky-blue bar |
| `expert_examination` | `ExpertExamination` (not concluded) | `examination_event = examination`: the local day and time of `examination_at`. `report_due`: `report_due_on`, as typed, hidden once the status is `report_filed` | Dotted violet bar |

Both kinds belong to cases, so they appear only when the area filter is `law` or `all`, and only to users with `law.cases.view`. The assignee filter uses `responsible_user_id`, and the case filter uses `legal_case_id`. An examination can yield two items with the same `id`, so React keys include `examination_event`.

## 7. Activity log

| Action | Subject | Metadata |
| --- | --- | --- |
| `hearing.created` | `Hearing` | `legal_case_id`, type, mode, status, start |
| `hearing.updated` | `Hearing` | `legal_case_id`, `fields` (names of changed fields only) |
| `hearing.status_changed` | `Hearing` | `legal_case_id`, `from`, `to` |
| `hearing.deleted` | `Hearing` | `legal_case_id`, start |
| `expert_examination.created` | `ExpertExamination` | `legal_case_id`, status, examination date, report due date |
| `expert_examination.updated` | `ExpertExamination` | `legal_case_id`, `fields` |
| `expert_examination.status_changed` | `ExpertExamination` | `legal_case_id`, `from`, `to` |
| `expert_examination.deleted` | `ExpertExamination` | `legal_case_id` |
| `expert_examination.deadline_created` | `ExpertExamination` | `legal_case_id`, `deadline_id`, `rule`, `legal_basis` |
| `hearing.deadline_created` | `Hearing` | `legal_case_id`, `deadline_id`, `rule`, `legal_basis` (#103) |

Metadata never holds names, notes, locations or links, so sealed-case content (#28) can't reach `activity_log` through this module.

## 8. Known limits

- Since #103, the four backward presets are created from a hearing (§5a). A deadline created from a hearing is not recalculated when the hearing is moved; create a new one and cancel the old.
- Other examination deadlines aren't offered: the expert's 5-day fee proposal (Art. 465 §2º), the parties' 5 days on the fee proposal (Art. 465 §3º) and the expert's 15 days to clarify (Art. 477 §2º).
- No reminders, notifications or recurring hearings. Delete is a hard delete; the activity log keeps the record.
- The link between a derived deadline and its examination lives in the activity log, not as a foreign key.
- `visible_cases` checks visibility case by case (one permission lookup per case). #28's central helper should replace it with a single scoped query.
- Editing a record on the "Audiências & Perícias" page whose case is now closed or archived keeps the case. The select only offers open cases.

## 9. TODO(legal)

1. **Art. 465 §1º trigger:** the 15 days run "da intimação do despacho de nomeação". Confirm that the usual triggers (DJe/DJEN availability, electronic consultation, tacit intimation) apply to this intimation as they do to any other.
2. **Art. 465 §1º preclusion:** is the 15-day term preclusive for naming an assistant and presenting quesitos, or may they still be presented before the examination starts? The statute doesn't say. The product shows it as an ordinary procedural deadline (the earlier, safe reading).
3. **Art. 477 §1º trigger:** confirm that the 15 days count from the intimation about the report's filing, and that the "prazo comum" (common to both parties) has no special counting rule.
4. **Doubling for derived deadlines:** Arts. 180/183/186/229 are offered as for any deadline. Confirm that none of them is excluded for these two terms.
5. **Art. 334 §5º, 455 §1º and 477 caput/§4º:** decided in #81 round 2 (F4) and implemented in #103 (§5a; deadlines.md §2b). Open: the last day back landing on reduced hours or an outage moves to the previous full business day (deadlines.md TODO(legal) 10).
