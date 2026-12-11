# LAW-CASES port: gaps and deviations (issue #281, wave 1)

Scope: the case registry (list, create, edit, confidentiality, allow-list, strict secrecy, secrecy lifting and release, outcome, dossier), the court-credentials vault, the calculators, the jurimetrics page and the stagnation module with the statutory stall periods. The Go target of every ported Rust test is in [test-map.md](contract/test-map.md).

## Skip list (tests not ported yet)

Seven Rust tests wait for modules that are not ported. Each is listed with its owner; none is dropped.

| Rust test | Waits for |
| --- | --- |
| `small_groups_are_suppressed_in_the_report_and_its_csv` | the reports module (`/erp/relatorios`, tab `exito`, CSV); the numbers it checks come from `support/jurimetrics`, already tested |
| `jurimetrics_page_needs_jurimetria_ver` (report half) | the reports module: the tab needs `relatorios.ver` and `jurimetria.ver`; the page half is ported in `tests/feature/jurimetrics_test.go` |
| `sealed_cases_the_viewer_cannot_see_change_no_count` (report half) | the reports module; the page half is ported |
| `lgpd_export_includes_the_outcome_of_non_sealed_cases` | the LGPD requests service (PLATFORM) |
| `dossier_shows_client_deadlines_tasks_and_timeline_of_the_case` | LAW-DEADLINES (the dossier's deadline rows) |
| `a_sealed_cases_deadline_keeps_the_court_from_its_encrypted_cnj_number` | LAW-DEADLINES |
| `the_deadline_proof_and_publication_pages_log_their_surface` | LAW-DEADLINES and LAW-PUBS |
| `llm_paths_cannot_reach_case_or_credential_data` | AGENTS (the LLM path guard) |
| `the_key_rotation_command_rewrites_sealed_text_and_indexes` | a `sealed.ServiceRotator` for `legal_cases.sealed_text` (see crypto-parity.md) |

## Stand-ins for other modules (replace when they land)

| What | Where | Owner module |
| --- | --- | --- |
| Dossier sections owned by other modules stay empty: deadlines, court events, stall-period history of hearings, document requirements and kinds, case contacts, vault documents, portal publications, process monitoring, break-glass, `retention_until`, AI validation | `handlers/cases/show.go`, `http/pages/dossier.go` | LAW-DEADLINES, LAW-PUBS, DOCS, PLATFORM |
| Segregation of duties: one rule (`SecrecyLiftDecide`) and the override table check | `support/sod/sod.go` | PLATFORM extends it |
| Follow-up cancellation when a case is sealed or closed, the RAG dispatch of case text and the GED retention hook | `legalcase.OnSealChange` and `OnPortalReset` hook registries in `support/legalcase` | AGENTS, DOCS |
| The daily stagnation sweep has no scheduler yet: it is the console command `stagnation:sweep` | `commands/stagnation_sweep.go` | PLATFORM (scheduler) must run it once a day, after midnight in America/Sao_Paulo |
| Month-range parsing shared by the jurimetrics page and the CRM reports | `support/reportperiod` | CRM reports reuse it |
| Test factories for deadlines, hearings, expert examinations and publications: the movement tests insert rows with SQL (`insertRow` in `tests/feature/stagnation_helpers_test.go`) | `tests/feature` | LAW-DEADLINES, LAW-PUBS replace them with factories |

## Deviations from the Rust app

- **Sealed text is never flashed back.** `bootstrap/app.go` sets `web.Errors{DontFlash: ...}` for `title`, `case_number`, `subject`, `opposing_party` and `description` on every route. Rust did it per handler. Trade-off: a validation error on those fields in another module's form would not re-fill them; no such form exists today.
- **A sealed case created through the store route is not strict by default**, as in Rust; `Seal()` makes it strict.
- **Activity rows hold ids and field names only.** `stagnation_alert.opened/resolved/dismissed` and `legal_case.stall_periods_updated` never carry case text, reasons or dates of a sealed case beyond the alert's own dates.
- **The movement query is one SQL statement** (`services/stagnation/movement.go`), as in Rust, and reads the tables of modules not ported yet; their column names come from the schema contract, so it needs no change when those modules land.
- **Inactive memberships get 403 on case URLs**, not 404, because the tenancy middleware answers before the case lookup.
