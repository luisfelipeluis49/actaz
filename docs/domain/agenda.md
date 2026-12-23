# Agenda & Tasks (shared board)

Issue #26. One Agenda & Tasks module that CRM, Jurídico and ADM share. Code lives in
`src/http/handlers/agenda/`, `src/services/agenda/` (rules shared with the agents),
`src/models/{task,appointment}.rs` and
`resources/js/pages/Erp/Agenda/Index.tsx` (with components in `resources/js/components/agenda/`).

## Routes

| Method & path | Handler | Purpose |
| --- | --- | --- |
| `GET /erp/crm/agenda` | `agenda::crm` | Board with area `crm` preselected |
| `GET /erp/juridico/agenda` | `agenda::law` | Board with area `law` preselected |
| `GET /erp/adm/agenda` | `agenda::adm` | Board with area `adm` preselected |
| `POST /erp/agenda/tasks` | `agenda::tasks::store` | Create a task |
| `PUT /erp/agenda/tasks/{id}` | `agenda::tasks::update` | Edit a task (never changes its column) |
| `DELETE /erp/agenda/tasks/{id}` | `agenda::tasks::destroy` | Delete a task |
| `PATCH /erp/agenda/tasks/{id}/status` | `agenda::task_statuses::update` | Move a card between columns |
| `POST /erp/agenda/appointments` | `agenda::appointments::store` | Create an appointment |
| `PUT /erp/agenda/appointments/{id}` | `agenda::appointments::update` | Edit an appointment |
| `DELETE /erp/agenda/appointments/{id}` | `agenda::appointments::destroy` | Delete an appointment |

The three `GET` routes render the same Inertia page (`Erp/Agenda/Index`). The route only picks
the default area filter; `?area=all` ("Todas as áreas") or another area overrides it.

## Page and filters

Query string (all optional; invalid values are ignored, see `AgendaFilters`):

| Parameter | Values | Effect |
| --- | --- | --- |
| `area` | `all`, `crm`, `law`, `adm` | Area of tasks, appointments and deadlines. Defaults to the route's area |
| `view` | `board` (default), `week`, `list` | Kanban board, week calendar or list |
| `assignee` | `me` or a user ID | "Minhas tarefas": task assignee, appointment responsible, deadline assignee |
| `from`, `to` | `YYYY-MM-DD` | Board: task due date range. List view: the period shown (default today to today + 30 days, at most 366 days) |
| `legal_case_id` | case ID | Only items linked to that case (ignored without `law.cases.view`) |
| `week` | `YYYY-MM-DD` | Week view: shows Monday to Sunday of the week containing this date (default: this week) |

### Kanban board (tasks)

Columns, in order: `todo` (A fazer), `in_progress` (Em andamento), `done` (Concluída). Cards move
with drag and drop **or** through the card actions menu ("Mover para …" items in
`board/TaskCard.tsx`), so the board works with a keyboard and with assistive technology. Moving to
`done` sets `completed_at`; moving out of `done` clears it. Moving to the column the card is
already in does nothing and logs nothing.

Task fields: `title` (required, ≤ 255), `description` (≤ 5000), `area` (`crm`/`law`/`adm`),
`priority` (`low`/`normal`/`high`, default `normal`), `assignee_id` (an **active** member of the
firm), `due_on` (date), `legal_case_id` (a case of the firm), plus `status`, `completed_at` and
`created_by_id`, which the server sets. New tasks start in `todo`. The board lists at most 500
tasks, ordered by due date (no due date last).

### Week and list views (merged agenda)

Both views show one list of **agenda items** for the period, sorted by local day, with a distinct
style per kind:

| Kind | Source | Date shown | Style |
| --- | --- | --- | --- |
| `appointment` | `Appointment` | Each local day from `starts_at` to `ends_at` | `success` tone (green tile/badge), with time or "Dia inteiro" |
| `task` | `Task.due_on` | Due date | `neutral` tone tile/badge; muted with check icon when done |
| `deadline` | `Deadline` (read-only) | `soft_deadline` ("Prazo interno") and `fatal_deadline` ("Prazo fatal") as two items | `warning` tone (amber) for internal, `danger` tone (red) for fatal |
| `hearing` | `Hearing` (#30; not cancelled) | Local day of `starts_at`, with time | `info` tone (blue tile/badge), with time |
| `expert_examination` | `ExpertExamination` (#30; not concluded) | `examination_event`: `examination` (date and time of the perícia) and `report_due` (report date set by the court, until the report is filed) | `info` tone (blue tile/badge) |

Deadlines are read as stored, without recomputation (the deadline engine, #24, owns the dates).
Only open deadlines (`completed_at IS NULL`) are shown. Deadlines belong to cases, so they count
as area `law`: they appear when the area filter is `law` or `all`, never under CRM or ADM.

## Appointments and time zones

`Appointment` fields: `firm_id`, `title`, `starts_at`, `ends_at`, `all_day`, `location` (text or
link, ≤ 500), `area`, `legal_case_id` (nullable), `responsible_user_id`, `notes`, and
`created_by_id`.

- `starts_at` and `ends_at` are stored as UTC timestamps.
- The form sends São Paulo wall-clock times from `<input type="datetime-local">`
  (`YYYY-MM-DDTHH:MM`, no offset). The server reads them in `America/Sao_Paulo` and converts them
  to UTC. Example: 03/12/2026 23:30 in São Paulo is stored as `2026-12-04T02:30:00Z` and is shown on
  03/12/2026 (tested).
- The server sends each appointment's local day, times and `datetime-local` values back
  (`date`, `end_date`, `start_time`, `end_time`, `starts_local`, `ends_local`), so the browser
  never converts time zones itself.
- An all-day appointment covers its local days from 00:00 on the first day to 23:59 on the last day.
- The end must be after the start ("O término deve ser depois do início.").
- Week boundaries and "today" are computed in `America/Sao_Paulo`.

## The agenda item union (extension point)

`src/services/agenda/items.rs` defines

```rust
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgendaItem {
    Appointment(AppointmentItem),
    Task(TaskDueItem),
    Deadline(DeadlineItem),
    Hearing(HearingItem),
    ExpertExamination(ExpertExaminationItem),
}
```

and `resources/js/components/agenda/types.ts` mirrors it as a TypeScript discriminated union on
`kind`. Every variant carries `id`, `title`, `date` (local day), `legal_case_id`, `case_title`,
`responsible_user_id` and `responsible_name`; the rest is kind-specific.

To add a kind (hearings and expert examinations were added this way in #30; see `docs/domain/hearings.md`):

1. Add a variant and its item struct in `items.rs`.
2. Write a `collect_*` function that applies every part of `AgendaScope` (firm, area, assignee,
   case, and case visibility) and call it from `collect`.
3. Give it a place in `AgendaItem::sort_key`.
4. Add the member to the `AgendaItem` type in `types.ts`, and update `kinds.ts` (`TONES`, `kindOf`,
   `timeOn`, `minutesIn`, `placeOf`, `itemsInWords`), `icons.tsx`, `strings.ts`, `week/tiles.tsx`
   (`LOOKS`), `AgendaList.tsx`, and `ItemDialog.tsx` as needed. TypeScript's exhaustive record
   types flag any place that misses it.
5. Add tenant-isolation and case-visibility tests (`tests/agenda.rs`, or the feature's own test file as
   `tests/hearings.rs` does).

Hearings and expert examinations belong to cases. They show only for area `law` or `all`, only to users with
`law.cases.view`, and only for cases the user may see: the queries filter with `scope.visible_case_ids()` (the
sealed-case helper, #28) and `is_visible_case` in `items.rs` keeps only cases in the agenda's case list. An examination can produce two items with the same `id`, so the React key includes
`examination_event`.

## Permissions and policies

| Permission | Area | Grants |
| --- | --- | --- |
| `agenda.view` | `shared` | Open the board and the agenda |
| `agenda.manage` | `shared` | Create, edit, move and delete tasks and appointments |

The names follow the issue rather than the `<area>.<resource>.<action>` pattern: the module is
shared by all three areas, so it has no single area prefix. The permissions table stores
`area = "shared"`.

All four seeded profiles (Administrator, AutonomousLawyer, SupervisedLawyer, Collaborator) get both
permissions, because all of them do daily work on the agenda.

- `TaskPolicy::view_any(user, firm_id)` → `agenda.view`. Without it the page returns **403**.
- `TaskPolicy::{create, update, delete}` and `AppointmentPolicy::{create, update, delete}` →
  `agenda.manage` in the record's firm. `AppointmentPolicy::view` → `agenda.view`.
- `TaskPolicy::view` is unchanged (any active member of the firm), because other pages use it.
- Every query filters by the current firm. Another firm's task or appointment returns **404**,
  and its items, cases and members never appear in the page props.

### Items linked to a case

To keep it simple, the rule is: **a task or appointment linked to a case is visible only to users
with `law.cases.view`**, and only they can link a case.

- Without `law.cases.view`, the board and agenda hide case-linked tasks and appointments and all
  deadlines, the case list and case filter are empty, and acting on a case-linked item returns 404.
- When a task or appointment is saved, `legal_case_id` must be a case of the same firm, and the
  user must hold `law.cases.view`; otherwise the form shows "Selecione um processo do escritório."
- The case select offers only cases whose status is not `closed` or `archived` (#23 statuses). Items already linked to such a case keep showing its title.
- `assignee_id` / `responsible_user_id` must be an active member of the same firm ("Selecione um
  membro ativo do escritório.").

Sealed cases (#28) add a per-case check on top: `can_view_linked_case` in `src/models/task.rs` and
`ensure_linkable_case` call `LegalCase::can_view_id`, the case select and `case_titles` use
`LegalCase::visible_to`, and every `collect_*` function and the board filter linked items with
`AgendaScope::visible_case_ids()` (`AgendaScope` carries `user_id`). Items linked to a sealed case are
invisible (404 on update, delete and status moves) to users outside its allow-list, and linking one gives
the same "Selecione um processo do escritório." message. A new agenda kind must apply the same filter.
See `docs/domain/sealed-cases.md`.

## Activity log

| Action | Subject | Metadata |
| --- | --- | --- |
| `task.created` | `Task` | area, status, priority, assignee, case, due date |
| `task.updated` | `Task` | `fields`: names of the changed fields |
| `task.status_changed` | `Task` | `from`, `to` |
| `task.deleted` | `Task` | title, status |
| `appointment.created` / `appointment.updated` | `Appointment` | area, start, end, responsible, case |
| `appointment.deleted` | `Appointment` | title, start |

## Data model changes

- `2026_12_03_000200_add_agenda_fields_to_tasks_table`: `tasks.priority` (default `normal`),
  `tasks.completed_at` (nullable), `tasks.created_by_id` (nullable, `users`, null on delete), and an
  index on `(firm_id, due_on)`. Existing rows and `TaskFactory` keep working.
- `2026_12_03_000201_create_appointments_table`: the `appointments` table above, with indexes on
  `(firm_id, starts_at)` and `(firm_id, area)`.

## Known limits

- Recurring appointments, reminders and notifications aren't implemented.
- The board isn't paginated (at most 500 cards).
- Deleting is a hard delete; the activity log keeps the record of it.
- Hearings and expert examinations (#30) are read-only on the agenda; they are edited on the case dossier or on
  Jurídico > "Audiências & Perícias".

## Legal notes

This module does no legal date math. Deadline dates are displayed exactly as stored by the
deadline engine (#24, AGENTS.md rule 5), and expert report due dates exactly as typed from the court order. No statute is applied here.
