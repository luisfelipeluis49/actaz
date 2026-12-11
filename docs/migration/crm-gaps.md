# CRM port (issue #258, wave 1): status, skip-list and gaps

Branch `feat/258-crm`. The Go target column of [test-map.md](contract/test-map.md) is the source of truth for which CRM rows are ported; this page explains what is not.

## Ported (Go target filled)

| group | Rust tests | Go |
|---|---|---|
| fee engine (`crm_fee_engine.rs`) | 5 | `support/fees`, `support/crmdates` |
| follow-up date rule 7 (`follow_ups.rs`, pure) | 5 | `support/crmdates`, `support/businessday` |
| conflict matching (`crm_conflicts/matching.rs`) | 3 | `services/crmconflicts` |
| report conversion rounding | 1 | `services/crmreports` |
| database invariants (funnel stages, three follow-ups) | 2 | `tests/feature/crm_database_test.go` |
| Rust data migrations (see skip-list) | 2 | skipped tests |

## Skip-list (test exists, `t.Skip`)

| Rust test | Go test | blocker |
|---|---|---|
| `funnel_backfills_only_leads_without_an_opportunity_in_each_firm` | `TestFunnelBackfillsOnlyLeadsWithoutAnOpportunityInEachFirm` | Rust-only data migration; Go migrations are schema only ([schema-diff.md](schema-diff.md)) |
| `upgrades_legacy_contacts_across_firms` | `TestUpgradesLegacyContactsAcrossFirms` | same |

Both skipped tests are real `t.Skip` tests (they appear in `go test -v` as SKIP with the reason), so the 154-row count stays honest.

## Behaviour fixed in review (PR #273)

- `fees.Assess` blocks an unknown mode with a `fee_mode` finding that names the value; the Rust `match` was exhaustive over an enum, so Go needs the explicit default.
- `crmconflicts.NormalizeName` drops `sa` and `me` after folding, as `normalize_name` in the Rust oracle does (`src/services/crm_conflicts/matching.rs`). `IsSimilar` is false when either set is empty.
- `businessday.OnOrAfter` panics when no business day is found in 14 days (a broken holiday table), and every entry point reads the calendar day in UTC.
- Good Friday, Carnival and Corpus Christi are intentionally not holidays (package doc).

## Slice 2 (contacts and intake, branch feat/258-crm-contacts)

Routes done: `GET /erp/crm/contacts`, `/erp/crm/clientes`, `/erp/crm/contacts.csv`, `/erp/crm/triagem`, `POST /erp/crm/contacts`. The unified capture pipeline (`services/crmcapture`: replay by external ID, hourly caps, email/phone/document matching, attach or create, consent evidence, WhatsApp opt-in/out mirror, inbox entry) and the intake funnel (`services/crmfunnel`, `services/crmfollowups`, `services/crmevents`) run under `tests/feature/crm_capture_test.go` and `crm_contacts_test.go`. These tests are Go-only checks of the pipeline; the Rust `channel_capture` rows stay unported until the capture slice.

Routes of the contacts file still to do: `GET /erp/crm/contacts/{id}` (detail, needs interactions, funnel cards, checklists, portal, retention props), `PATCH /erp/crm/oportunidades/{id}/triagem`, `GET /erp/crm/contatos/{id}/destinos`, `POST /erp/crm/contatos/{id}/mesclar`, `POST /erp/crm/contacts/{id}/interactions`, `DELETE /erp/crm/contacts/{id}/consents/{purpose}`, `POST /erp/crm/contatos/{id}/eliminacao`.

Deviations and gaps so far: the list filters drop an invalid `type` value instead of answering 422 (`r.Query` is lenient); `Authorize` of the triage form runs before validation, so a member without the permission gets 403, not 422; `support/exportguard` and `support/consent` are new shared helpers (the consent JSON is copied from `resources/consent/`, to be removed at cutover).

## Not started (no Go code, no Go target)

Everything that needs the CRM handlers, services or jobs: `crm_funnel` (14), `crm_conflicts` (14 + 1 service test), `crm_dedupe` (11), `crm_intake_checklists` (4), `crm_proposals` (8), `crm_reports` (13), `crm_retention` (22), `crm_supervision` (20), `follow_ups` (14, HTTP, sweep and job tests), `channel_capture` (8), `client_portal` (6), `contact_key_rotation` (2). Total 140 of 154 rows. No CRM route is registered yet.

## Notes for the next worker

- Models `Contact`, `FunnelStage`, `Opportunity`, `FollowUp` are in `models/crm.go`; factories in `tests/factories_crm.go`. Consent, interaction, proposal, conflict and checklist models are still to write.
- The national holiday table in `support/businessday` duplicates the Rust `NationalCalendar` holidays (Lei 662/1949, Lei 6.802/1980, Lei 14.759/2023). If LAW-DEADLINES ports a shared calendar, point `businessday` at it.
- A statement refused by a constraint aborts the test transaction; wrap it in `db.Transaction` (a savepoint) as `refused` in `crm_database_test.go` does.
- Stylus limits are strict (20 lines per function, tests included): write helpers from the start.
