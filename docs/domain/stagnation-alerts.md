# Stagnation alerts (Processos parados)

> Issues #31 (the firm's own thresholds) and #106 (statutory stall periods, §9). Code:
> - Models: `src/models/stagnation_rule.rs` and `src/models/stagnation_alert.rs`.
> - Movement and the daily sweep: `src/services/stagnation.rs`. Job: `src/jobs/detect_stagnation.rs`. Schedule: `src/console/mod.rs`.
> - Handlers: `src/http/handlers/law/{stagnation_alerts,stagnation_alert_dismissals,stagnation_rules}.rs`. Dashboard prop: `stagnation_alerts::dashboard_summary`.
> - UI: `resources/js/pages/Erp/Law/Stagnation/{Index,Rules}.tsx`, `resources/js/components/stagnation/`, `resources/js/components/dashboard/HomeStalled.tsx`, strings in `resources/js/i18n/stagnation.ts`.
>
> - Statutory periods (#106): date rules in `src/services/stall_periods.rs`; case fields and the dossier section in `src/http/handlers/law/case_stall_periods.rs`; UI `resources/js/components/stagnation/CaseStallPeriods.tsx`.
>
> Tests: `tests/stagnation_job.rs` (movement, thresholds, job), `tests/stagnation_alerts.rs` (pages, dismissal, rules, dashboard, permissions, sealed cases, tenancy), `tests/stall_periods.rs` and the unit tests in `src/services/stall_periods.rs` (#106).

An **active** case (`legal_cases.status = 'active'`) that has had no movement for at least N days raises an alert for its responsible lawyer. The alert is a reminder only: it never changes the case, its deadlines or anything else, and it resolves itself as soon as the case moves again.

## 1. Movement

"Movement" has a single definition, `services::stagnation::last_movements` (and `last_movement_on` for one case). The last movement of a case is the latest **America/Sao_Paulo date** among:

| Source | What counts |
| --- | --- |
| Publications (#27) | `availability_date` of every publication linked to the case (`publications.legal_case_id`), whatever its inbox status |
| Deadlines (#24) | `created_at`; `completed_at` |
| Tasks | `created_at`; `completed_at` (tasks linked to the case) |
| Appointments | `created_at`; `ends_at` once it has passed. Appointments have no completion flag, so an appointment counts as "completed" when it has ended |
| Hearings (#30) | `created_at`; `updated_at`; `starts_at` of a hearing with status `held` |
| Expert examinations (#30) | `created_at`; `updated_at`; `examination_at` once it has passed ("held") |
| Activity log | every row about the case: `subject_type = 'LegalCase'` with the case id, or any row whose `metadata.legal_case_id` is the case id. This covers edits, status changes, members, publication links and dismissals, deadline reviews, and future modules that follow the logging convention |
| The case itself | `legal_cases.created_at`, as a floor, so a case with nothing else still has a date |

Rules:

- **Not movement:** recording the statutory fields of §9 (`legal_case.stall_periods_updated`, #106). Entering a milestone or a pending act is bookkeeping, and counting it would reset the Art. 485 II count.
- **Not movement:** this module's own activity rows (`stagnation_alert.*`). They carry `legal_case_id`, and counting them would make an alert resolve itself the day after it opened, or a dismissal lift itself.
- **Not movement:** the hand-over of the work of a removed member (`*.handed_over`, and `legal_case.responsible_changed` with `member_removed`, #519). Nothing happened in the case, and the open alert goes to the new responsible lawyer.
- **Future moments are ignored:** anything later than "now" (a hearing or an appointment still to come, a publication made available in the future) is not movement yet.
- **Time zone:** timestamps are stored in UTC and turned into São Paulo dates, so 01:30Z on 11/03 counts as 10/03. Publication dates are already calendar dates.
- **Cancelled deadlines (#91):** a deadline's `cancelled_at` counts as movement.

## 2. Thresholds (`stagnation_rules`, migration `2026_12_03_000900`)

| Column | Meaning |
| --- | --- |
| `firm_id` | Tenant |
| `practice_area` | `NULL` for the firm default, or a slug from `src/support/practice_areas.rs` |
| `days` | Calendar days without movement, 7–730 |

- One firm default (unique partial index on `firm_id WHERE practice_area IS NULL`) plus at most one override per practice area (unique `(firm_id, practice_area)`).
- A case uses its practice area's override if there is one, otherwise the firm default. A case without a practice area uses the default.
- **No rule, no alerts.** The seeder creates a 60-day default for the demo firm only.
- **Boundary:** the case is stagnant when `days_without_movement >= threshold`. With a 60-day threshold and the last movement on 01/05/2026, the alert opens on 30/06/2026; on 29/06 (59 days) it does not.
- Days are calendar days between two São Paulo dates. No business-day counting is involved: this is an internal management reminder, not a procedural deadline.

Rules are managed on **Jurídico > Processos parados > Configurar dias de alerta** (`/erp/juridico/processos-parados/regras`) with `law.stagnation.manage` (seeded; granted to Administrator). Validation messages are pt-BR; a duplicate area or an unknown area slug is a validation error. Every create, update and delete is logged (`stagnation_rule.created|updated|deleted`).

## 3. Alerts (`stagnation_alerts`, migration `2026_12_03_000900`)

| Column | Meaning |
| --- | --- |
| `firm_id`, `legal_case_id` | Tenant and case |
| `responsible_user_id` | The case's responsible lawyer, refreshed by every sweep |
| `last_movement_on` | Last movement (São Paulo date) when opened or last refreshed |
| `days_without_movement`, `threshold_days` | Refreshed daily while open |
| `status` | `open`, `dismissed` or `resolved` |
| `dismissed_by_id`, `dismissed_reason`, `dismissed_until`, `dismissed_at` | Dismissal |
| `resolved_at` | When the job resolved it |
| `kind` | `threshold` (this issue) or a statutory kind of §9 (#106). Default `threshold` |
| `stage` | The step of a statutory kind that fired (§9). `NULL` for `threshold` |
| `legal_date` | The statutory date a §9 alert points at |

A partial unique index allows **one `open` alert per case and kind** (`stagnation_alerts_one_open_per_case_kind`, migration `2026_12_04_000300`; before #106 it was one per case).

### The daily job

`DetectStagnation` runs every day at 09:00 UTC (06:00 in São Paulo, after the night's publication import), on one runner, without overlapping. It calls `services::stagnation::sweep(now)`, which for every firm:

1. **Open alerts.** (For the statutory kinds of §9, see §9.4.) If the case moved after the alert's `last_movement_on`, the alert becomes `resolved` (log `stagnation_alert.resolved`, reason `movement`). If the case is no longer stagnant for another reason (it is no longer active, or the threshold was raised or removed), it is resolved with reason `no_longer_stagnant`. Otherwise its day count, threshold and responsible lawyer are refreshed, without logging.
2. **New alerts.** Every active case without an open alert that is stagnant gets one (log `stagnation_alert.opened`, system actor), unless a dismissal suppresses it (below).

Running it twice on the same day changes nothing (tested). Background jobs have no user, so the sweep sees every case of the firm, sealed ones included; its logs hold ids, dates and numbers only.

### Dismissal and snooze

`POST /erp/juridico/processos-parados/{id}/descarte` with a required `reason` (max 1000 characters) and an optional `dismissed_until` date (after today in São Paulo, at most 730 days ahead). Only an `open` alert can be dismissed; anything else is a pt-BR validation error. The dismissal is logged (`stagnation_alert.dismissed`, with the case id and the snooze date, never the reason text).

A dismissed alert keeps a new one from opening while **both**:

- the case has had no movement since the dismissed alert's `last_movement_on`, and
- there is no snooze date, or today is before it.

So a dismissal without a date lasts until the case moves; with a date, the alert comes back on that date if the case is still stagnant. When it comes back (or the case moves and later stagnates again) a **new** `open` row is created and the dismissed row stays as history.

## 4. Where alerts show

- **Jurídico > Processos parados** (`GET /erp/juridico/processos-parados`): filters `scope` (`mine`, the default: alerts whose responsible lawyer is the user; `all`: every alert the user may see), `status` (`open`, the default, or `dismissed`) and `practice_area`. Sorted by days without movement, longest first; 25 per page.
- **Início** (`/erp`, prop `stagnation_alerts`, [home.md](home.md)): the number of the user's open alerts (as responsible lawyer) and the five longest. `null` when the user lacks `law.cases.view`, so the dashboard never fails over it.
- **Notifications (#101):** opening an alert notifies the responsible lawyer in-app and (per user preferences) via the encrypted e-mail outbox, redacting sealed cases to `"Processo sigiloso"`.

## 5. Permissions and visibility

| Action | Needs |
| --- | --- |
| View the page and the list on Início | `law.cases.view` (`StagnationAlertPolicy::view_any`) |
| Dismiss | `law.cases.view` and (`law.cases.manage` or being the alert's responsible lawyer) (`StagnationAlertPolicy::dismiss`) |
| Manage thresholds | `law.stagnation.manage` (`StagnationRulePolicy`) |

- Every query goes through `LegalCase::visible_ids(user, firm)` (#28): alerts on sealed cases the user is not allowed to see are never listed, and dismissing one returns 404, as does any other firm's alert or rule.
- Case titles and numbers come from `LegalCase::text()`, so members of a sealed case see the real title and nobody else sees the alert at all.

## 6. Activity log

| Action | Subject | Metadata |
| --- | --- | --- |
| `stagnation_alert.opened` | `StagnationAlert` | `legal_case_id`, `last_movement_on`, `days_without_movement`, `threshold_days` |
| `stagnation_alert.resolved` | `StagnationAlert` | `legal_case_id`, `reason` (`movement` or `no_longer_stagnant`) |
| `stagnation_alert.dismissed` | `StagnationAlert` | `legal_case_id`, `dismissed_until` |
| `stagnation_rule.created` / `updated` / `deleted` | `StagnationRule` | `practice_area`, `days` |

## 7. Known limits

- The movement query scans the firm's rows of each source once a day. Fine at the current scale; if it becomes slow, add an index on `activity_log (firm_id, created_at)` or keep a `last_movement_at` column on the case.
- A practice area's override applies only to cases with that `practice_area` slug.
- An alert never moves a deadline or changes a case. Whether a stalled case risks *extinção* or *prescrição intercorrente* is for the lawyer to judge.

## 8. Statutory periods instead of firm defaults

The question #31 left open (should thresholds follow periods set by law?) was answered in #81 round 2 (G3): the firm's thresholds stay an internal setting, and the statutory periods are **separate alerts on top of them** (§9).

## 9. Statutory stall periods (#106)

Decision: #81 round 2, G3 (Gemini's answer, implemented as given). The alerts **never** change a case's status, its deadlines or anything else; they only remind the lawyer. Statute texts below were checked on planalto.gov.br on 2026-12-03 (CPC: Lei 13.105/2015, compiled text; Lei 6.830/1980; Lei 14.195/2021; Código Civil, Lei 10.406/2002).

### 9.1 Case fields (migration `2026_12_04_000300`, all nullable)

| Column | Meaning | Edited on |
| --- | --- | --- |
| `phase` (existing, #23) | `knowledge` enables Art. 485 II | Case form |
| `enforcement_kind` | `execution` (título extrajudicial), `sentence_enforcement` (cumprimento de sentença, CPC Art. 523), `tax_enforcement` (execução fiscal, Lei 6.830/1980) | Case page, "Prazos legais de paralisação" |
| `unsuccessful_attempt_known_on` | "Ciência da primeira tentativa infrutífera" (the milestone) | same |
| `prescription_years` | N, the substantive prescription period of the claim, 1–20 years; blank = 5 for tax enforcement | same |
| `plaintiff_pending_since` | An act or diligence pending on the plaintiff client since this date | same |
| `opened_on` (existing) | Decides the Lei 14.195/2021 warning | Case form |

`PUT /erp/juridico/cases/{id}/prazos-legais-paralisacao` (`case_stall_periods::update`) saves them: `law.cases.manage` plus case visibility (`LegalCasePolicy::update`; a sealed case outside the allow-list or another firm's case is 404). Dates cannot be in the future; without an enforcement kind the milestone and N are cleared. Validation messages are pt-BR. Logged as `legal_case.stall_periods_updated` with field names only, and that row is not movement (§1).

### 9.2 The rules

**Counting.** CPC Art. 219 ("Na contagem de prazo em dias, estabelecido por lei ou pelo juiz, computar-se-ão somente os dias úteis") applies, by its parágrafo único, "somente aos prazos processuais". These periods are not deadlines for a procedural act: Art. 485 II/III measure inactivity, and the suspension year and the prescription are substantive (prescrição). So they are counted in **calendar days**, and years under Código Civil Art. 132 §3º: "Os prazos de meses e anos expiram no dia de igual número do de início, ou no imediato, se faltar exata correspondência" (29/02/2028 + 1 year = 01/03/2029). Calendar days also give the earlier alert. No court calendar or deadline engine is involved.

| Kind (`kind`) | Statute | Applies to | Stages (`stage`) | `legal_date` | Ends when |
| --- | --- | --- | --- | --- | --- |
| `cpc_485_ii` | CPC Art. 485 II: "o processo ficar parado durante mais de 1 (um) ano por negligência das partes" | Judicial, `active`, `phase = knowledge` | `300`, `365` days since the last movement (§1) | last movement + 1 year | The case moves |
| `cpc_485_iii` | CPC Art. 485 III: "por não promover os atos e as diligências que lhe incumbir, o autor abandonar a causa por mais de 30 (trinta) dias" | Judicial, `active`, `plaintiff_pending_since` set | `20`, `30` days since that date | date + 30 days | The lawyer clears or changes the date |
| `enforcement_suspension` | CPC Art. 921 §1º: "o juiz suspenderá a execução pelo prazo de 1 (um) ano, durante o qual se suspenderá a prescrição"; Lei 6.830/1980 Art. 40 §2º: "Decorrido o prazo máximo de 1 (um) ano [...] o Juiz ordenará o arquivamento dos autos" | Judicial, `active`, `suspended` or `archived`, with an enforcement kind and the milestone | `330` (milestone + 330 days), `end` (milestone + 1 year) | milestone + 1 year | The milestone is cleared or changed, or the case is closed |
| `intercurrent_prescription` | CPC Art. 921 §4º: "O termo inicial da prescrição no curso do processo será a ciência da primeira tentativa infrutífera de localização do devedor ou de bens penhoráveis, e será suspensa, por uma única vez, pelo prazo máximo previsto no § 1º deste artigo"; Lei 6.830/1980 Art. 40 §4º: "Se da decisão que ordenar o arquivamento tiver decorrido o prazo prescricional [...] reconhecer a prescrição intercorrente" | Same, when N is known | `180`, `90`, `30` days before, and `reached` on the date | milestone + 1 year + N years | Same |

- **Art. 485 II text** (verbatim from the decision): "Paralisação próxima a 1 ano — verificar necessidade de impulsionamento" at 300 days, "Paralisação superior a 1 ano — verificar necessidade de impulsionamento" at 365. Art. 485 §1º requires personal intimation and 5 days to cure before dismissal, so the alert is a reminder to move the case, not a dismissal date.
- **Art. 485 III:** "risco de abandono da causa" at 20 and 30 days. Art. 485 §6º (after the defence, dismissal needs the defendant's request) is for the lawyer to weigh.
- **Enforcement statuses.** The court archives the case after the year (Art. 921 §2º; LEF Art. 40 §2º) and prescription runs while it is archived, so these alerts also cover `suspended` and `archived` cases. Movement in the case does not end them; only the milestone does.
- **Cumprimento de sentença** follows Art. 921: §7º, "Aplica-se o disposto neste artigo ao cumprimento de sentença de que trata o art. 523 deste Código."
- **N for tax enforcement** defaults to 5 years (the tax claim's prescription, CTN Art. 174). For the other kinds N must be given; without it only the suspension alerts run and the case page says so.

**Example (from the issue).** Milestone Mon 08/03/2027 → end of the suspension Wed 08/03/2028 → prescription (N = 5) 08/03/2033, with prescription alerts on 09/09/2032, 08/12/2032 and 06/02/2033. The 330-day alert fires on **01/02/2028**: 2028 is a leap year, so 330 calendar days after 08/03/2027 is 01/02. The issue's example says 07/02/2028, which is 30 days before the end of the suspension (336 days). ActaZ uses the literal 330 days, the earlier date. `TODO(legal)`: confirm whether the first alert is "330 days after the milestone" or "30 days before the end of the suspension".

### 9.3 Cases started before Lei 14.195/2021

Lei 14.195, de 26/08/2021, published in the DOU on 27/08/2021, rewrote CPC Art. 921 III and §§ 4º–7º (its Art. 44). Art. 58: "Esta Lei entra em vigor na data de sua publicação e produzirá efeitos: [...] V - na data de sua publicação, quanto aos demais dispositivos." It has no transitional rule for pending cases.

- An `execution` or `sentence_enforcement` case with `opened_on` before **27/08/2021** gets **no** suspension or prescription alerts; the case page shows a warning that the regime may differ and the dates should be checked by hand.
- `tax_enforcement` is not affected: Lei 14.195 did not amend Lei 6.830/1980 Art. 40, so its alerts run whatever the start date.
- An `execution` or `sentence_enforcement` case without `opened_on` keeps its alerts (the earlier reading) and the page asks for the date. Tax enforcement needs no start date for this.
- `TODO(legal)`: whether pre-2021 tax enforcements need a warning too (STJ Tema 566 governs LEF Art. 40), and the intertemporal rule for Art. 921 cases.

### 9.4 Alerts and the sweep

- The sweep (§3) computes, for every case of the firm with status `active`, `suspended` or `archived`, the firm-threshold alert (active cases only) and every statutory alert at its **latest reached stage** (`stall_periods::statutory_alerts`). Statutory alerts run even when the firm has **no** threshold rule.
- An open alert of the same kind that still matches (same stage, same reference date) is refreshed. When the stage advances (300 → 365, 330 → end, 180 → 90 → 30 → reached), the old one is resolved with reason `next_stage` and a new one opens. So **a dismissal silences only its own stage**, and the next step alerts again.
- A dismissed alert suppresses a new one of the same kind and stage while the reference date has not moved on and its snooze has not ended (`StagnationAlert::suppresses_stage`).
- `last_movement_on` holds the reference date of the kind (last movement, pending since, or the milestone); `days_without_movement` is the days since it; `threshold_days` is the days from it to the stage's firing date.
- Logged as `stagnation_alert.opened` / `resolved` with `kind`, `stage` and dates: ids, kinds, dates and numbers only. The sweep sees sealed cases, but nothing from a sealed case's text reaches logs or alerts.

### 9.5 Where they show

- **Processos parados** list and Início: one row per alert, with the kind's label and the pt-BR message (`resources/js/i18n/stagnation.ts`, `stagnationAlertMessage`). Visibility as in §5: alerts on sealed cases outside the user's allow-list are never listed.
- **Case page** (judicial cases), "Prazos legais de paralisação": the fields, the computed dates (330-day alert, end of suspension, prescription), the regime notes, and the case's open alerts (needs `law.cases.view`). The form needs `law.cases.manage`.

### 9.6 TODO(legal)

- `TODO(legal)`: 330 days after the milestone versus 30 days before the end of the suspension (§9.2 example). The earlier one is used.
- `TODO(legal)`: what starts the Art. 485 III count. ActaZ uses the date the lawyer enters as "pendente desde"; Art. 485 §1º also requires personal intimation before dismissal.
- `TODO(legal)`: the Lei 14.195/2021 cut-off by `opened_on` (filing date) and its reach to tax enforcement (§9.3).
