# AGENDA port: gaps and deviations (issue #258, wave 1)

Scope: the 10 routes of the shared Agenda & Tasks board (`/erp/{crm,juridico,adm}/agenda`, tasks, task status, appointments) and the 20 Rust tests of `tests/agenda.rs`, all ported (see the Go target column of [test-map.md](contract/test-map.md)). Hearing routes (`/erp/juridico/audiencias*`) and notifications (`/erp/notificacoes/{id}/ler`) belong to LAW modules, not to AGENDA, in routes.md and test-map.md.

## Skip list

None. Every one of the 20 tests is ported.

## Stand-ins for other modules (replace when they land)

| What | Where | Owner module |
| --- | --- | --- |
| Case visibility (`LegalCase::visible_to`: allow-list, break-glass, strict seal, confidential levels, `law.cases.all.view`, `law.cases.sealed.manage`, `confidencial.ver_todos`) as one SQL fragment | `support/agenda/viewer.go` | LAW cases |
| Read-only SQL rows of `legal_cases`, `deadlines`, `hearings`, `expert_examinations`, `publication_reviews` (no `models.*` types, so nothing clashes with those modules) | `support/agenda/cases.go`, `items_*.go` | LAW cases, deadlines, hearings |
| Decrypting the title of a sealed case (`legal_cases.sealed_text`, `crypt.DecryptString` + JSON) | `support/agenda/cases.go` | LAW cases (the `sealed.ServiceRotator` for that column is still pending, see crypto-parity.md) |
| Active member (`active = true AND status = 'ativo' AND removed_at IS NULL` on `firm_user`), one definition (`activeMembership`) shared by the assignee/responsible pickers (`Members`) and the link check (`IsActiveMember`) | `support/agenda/scope.go` | TEAM / members |
| Test factories for cases and deadlines, named `AgendaCase` / `AgendaDeadline` / `AllowOnCase` | `tests/factories_agenda.go` | LAW cases, deadlines |

When the cases module ships its visibility helper, make `Viewer.VisibleCaseIDs` call it and delete the copy.

## Deviations from the Rust oracle

- **Authorization before validation.** Rust validated the form first (a member without `agenda.manage` sending an invalid body got 422). Go authorizes first (403), as the security checklist and the F5 matrix require. Valid requests behave the same.
- **A member without `agenda.manage` who targets a task or appointment linked to a case they cannot see** gets 403 (Rust: 404), because the permission is checked before the lookup. The 403 does not depend on whether the record exists, so nothing leaks.
- **Update, move and delete look the record up before validating the body**, so another firm's record is a 404 even with an invalid body.
- **Invalid `?area=` / `?view=` values** are not rejected. `r.Query` reads optional fields leniently (laravel-go v0.3, docs/requests.md) and does not run `Rules()`, so the handler falls back to the route's area and to the `board` view (`Filters.areaOr`, `Filters.layout`); Rust's `one_of` answered 422. A non-numeric `?assignee=` means no assignee filter, as in Rust (`parse::<i64>().ok()`). Pinned by `TestTheBoardReadsUnknownFiltersLeniently`.
- **`validation.Sometimes`** is not used: no route of this module is a partial PATCH (`PATCH /tasks/{id}/status` requires `status`).
- **Time**: `timestamp without time zone` columns are written and read as UTC (`time.Time`); the São Paulo zone is applied only when building the page.

## Seeders

The F4 checklist in schema-diff.md assigns no seeded rows to AGENDA (only the migration `000500_create_agenda_tables`), so there is no seeder.

## Extras beyond the Rust tests

`tests/feature/agenda_security_test.go`: the security matrix over all 10 routes (guest 401, no permission 403 even for an invalid body, other firm 404 with an identical body, state unchanged), the empty-array contract of the board props, a sealed case that reaches the agenda only through its allow-list, and `agenda_events_test.go`, which pins the hearing, expert-examination and pending-review items the page renders for the LAW modules (ported from the agenda assertions of Rust `hearings.rs` and `publication_reviews.rs`; the LAW ports own the rest of those tests).

## laravel-go v0.3 notes

- Blank JSON fields (`""`) become NULL and string IDs (`"42"`) bind to `*int64` without help; both are pinned by the two dialog tests.
- `WhereRaw(sql, args...)` takes the arguments spread; passing a `[]any` compiles and silently binds one wrong argument.
