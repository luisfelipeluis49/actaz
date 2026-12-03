# Stagnation alerts (Processos parados)

> Issue #31. Code:
> - Models: `src/models/stagnation_rule.rs` and `src/models/stagnation_alert.rs`.
> - Movement and the daily sweep: `src/services/stagnation.rs`. Job: `src/jobs/detect_stagnation.rs`. Schedule: `src/console/mod.rs`.
> - Handlers: `src/http/handlers/law/{stagnation_alerts,stagnation_alert_dismissals,stagnation_rules}.rs`. Dashboard prop: `stagnation_alerts::dashboard_summary`.
> - UI: `resources/js/pages/Erp/Law/Stagnation/{Index,Rules}.tsx`, `resources/js/components/stagnation/`, `resources/js/components/dashboard/StagnationAlertsWidget.tsx`, strings in `resources/js/i18n/stagnation.ts`.
>
> Tests: `tests/stagnation_job.rs` (movement, thresholds, job) and `tests/stagnation_alerts.rs` (pages, dismissal, rules, dashboard, permissions, sealed cases, tenancy).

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

- **Not movement:** this module's own activity rows (`stagnation_alert.*`). They carry `legal_case_id`, and counting them would make an alert resolve itself the day after it opened, or a dismissal lift itself.
- **Future moments are ignored:** anything later than "now" (a hearing or an appointment still to come, a publication made available in the future) is not movement yet.
- **Time zone:** timestamps are stored in UTC and turned into São Paulo dates, so 01:30Z on 11/03 counts as 10/03. Publication dates are already calendar dates.
- **Cancelled deadlines (#91):** a deadline with `cancelled_at` (added by #91) is closed too. The query marks the spot with `TODO(#91)`: replacing that SQL comment with `UNION ALL SELECT legal_case_id, cancelled_at FROM deadlines WHERE firm_id = {firm_id}` (the exact line is in the Rust comment above the query) makes a cancellation count as movement.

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

A partial unique index allows **one `open` alert per case**.

### The daily job

`DetectStagnation` runs every day at 09:00 UTC (06:00 in São Paulo, after the night's publication import), on one runner, without overlapping. It calls `services::stagnation::sweep(now)`, which for every firm:

1. **Open alerts.** If the case moved after the alert's `last_movement_on`, the alert becomes `resolved` (log `stagnation_alert.resolved`, reason `movement`). If the case is no longer stagnant for another reason (it is no longer active, or the threshold was raised or removed), it is resolved with reason `no_longer_stagnant`. Otherwise its day count, threshold and responsible lawyer are refreshed, without logging.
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
- **Dashboard widget** (`/erp`, prop `stagnation_alerts`): the number of the user's open alerts (as responsible lawyer) and the five longest. `null` when the user lacks `law.cases.view`, so the dashboard never fails over it.
- There is no notification system yet: `TODO(notifications)` email or push to the responsible lawyer.

## 5. Permissions and visibility

| Action | Needs |
| --- | --- |
| View the page and the widget | `law.cases.view` (`StagnationAlertPolicy::view_any`) |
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
- An alert never moves a deadline or changes a case. Whether a stalled case risks *extinção* or *prescrição intercorrente* is for the lawyer to judge (see the TODO below).

## 8. TODO(legal)

- `TODO(legal)`: should the firm default or per-area suggestions reflect statutory stall periods, such as dismissal for abandonment or a case left stopped (Art. 485 II and III CPC) or *prescrição intercorrente* in enforcement (Art. 921 CPC; Art. 40 of Lei 6.830/1980)? These were not verified against the official text for this issue, and the thresholds are an internal management setting only.
