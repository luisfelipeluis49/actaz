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

## Slice 3 (funnel, intake checklists, contact detail, triage, interactions, consent revocation — branch feat/279-crm-contacts-detail)

Routes done and registered under `routes/crm.go` + `routes/web.go`:
- Contact detail, legal triage, interactions & consent revocation (`handlers/crmcontacts/`): `GET /erp/crm/contacts/{id}`, `PATCH /erp/crm/oportunidades/{id}/triagem`, `POST /erp/crm/contacts/{id}/interactions`, `DELETE /erp/crm/contacts/{id}/consents/{purpose}`.
- Funnel (`handlers/crmfunnel/`): `GET /erp/crm/funil`, `PATCH /erp/crm/funil/oportunidades/{id}/etapa` (including conflict-screening check via `services/crmconflicts` and required intake-checklist flash warning), `POST /erp/crm/contacts/{id}/opportunities`, `PATCH /erp/crm/funil/oportunidades/{id}`, `POST /erp/crm/funil/etapas`, `PATCH /erp/crm/funil/etapas/{id}`, `PATCH /erp/crm/funil/etapas/{id}/posicao`, `DELETE /erp/crm/funil/etapas/{id}`.
- Intake checklists (`handlers/crmchecklists/`): `GET /erp/crm/checklist-templates`, `POST /erp/crm/checklist-templates`, `PATCH /erp/crm/checklist-templates/{id}`, `POST /erp/crm/opportunities/{opportunity_id}/checklists/{template_id}`, `PATCH /erp/crm/checklist-items/{id}`.
- Distribution settings (`handlers/members/`): `PATCH /adm/lead-distribution`, `PATCH /adm/users/{member_id}/practice-areas`.

Supporting pieces ported: `models/crm_checklists.go`, `models/portal.go`, `events/crm.go` (`OpportunityStageChanged`, `OpportunityWon`, `OpportunityLost`), `listeners/activitylog/crm.go` follow-up cancellation listeners on reply/win/loss, `services/crmcapture/revoke.go` & `site.go` (`SiteCapturer`), `services/crmretention/due.go`, `services/crmconflicts/` conflict screening engine, `http/pages/crm_detail.go` & `crm_funnel.go`, and `tests/feature/crm_funnel_*.go`, `crm_intake_checklists_test.go`, `crm_contact_detail_test.go`, `crm_interactions_test.go`.

Still to do in CRM / related slices:
- `client_portal` (6), `channel_capture` (8). Total remaining: 14 of 155 CRM rows (plus 8 CRM rows from `tenancy_and_rbac.rs` already ported in `crm_contact_detail_test.go` and `crm_interactions_test.go`).

## Slice 4 (conflicts, dedupe/merge, proposals — branch feat/279-crm-dedupe-conflicts-proposals)

Routes done and registered under `routes/crm.go`:
- Conflict screening & clearances (`handlers/crmconflicts/`): `GET /erp/crm/funil/oportunidades/{id}/partes-contrarias`, `POST /erp/crm/funil/oportunidades/{id}/partes-contrarias`, `DELETE /erp/crm/funil/oportunidades/{id}/partes-contrarias/{party_id}`, `POST /erp/crm/funil/oportunidades/{id}/verificacoes-de-conflito`, `POST /erp/crm/funil/oportunidades/{id}/liberacoes-de-conflito`.
- Contact merge (`handlers/crmcontacts/merge.go`): `GET /erp/crm/contatos/{id}/destinos`, `POST /erp/crm/contatos/{id}/mesclar`.
- Proposals & settings (`handlers/crmproposals/`): `GET|POST /erp/crm/oportunidades/{opportunity}/propostas`, `POST .../propostas/calculo`, `GET|PATCH .../propostas/{version}`, `POST .../enviar`, `.../revisar`, `.../aceitar`, `.../recusar`, `GET .../imprimir`, plus `/erp/crm/propostas/modelos`, `/erp/crm/propostas/tabela-seccional`, and `/erp/crm/propostas/uf-padrao`.

Supporting pieces ported: `support/brdocuments` (CPF/CNPJ check digits), `support/legalcase.SurfaceCrmConflicts` disclosure logging, `services/crmconflicts` clearance/parties/document-index helpers & `disclose_test.go`, `services/crmdedupe` transactional merge, `services/crmretention.IsClient`, `models/proposals.go`, `events.ProposalChanged`, `sod.ProposalApprove`, `services/crmproposals`, `http/pages/crm_proposals.go`, `DontFlash` for `terms` and `pricing`, and 34 tests across `services/crmconflicts/disclose_test.go` (1), `tests/feature/crm_conflicts_test.go` (14), `tests/feature/crm_dedupe_test.go` (11), and `tests/feature/crm_proposals_test.go` (8).

Deferred cross-module boundaries in Slice 4:
- `services/signing` (`signature_signers`) and `services/casefees` (`case_fee_agreements`): not yet ported in Go; `services/crmdedupe` updates `signature_signers.contact_id` directly in SQL during contact merge, and `TestMergeRefusesCaseFeeAgreementsAndNamesTheBlockingKind` inserts the `case_fee_agreements` fixture directly via SQL.
- `services.Services.SiteCapturer` remains `siteintake.Unavailable{}` at boot until cutover (`site_intake_test.go` pins the pre-wiring state); `crm_dedupe_test.go` wires `crmcapture.SiteCapturer{}` per test client, matching `crm_funnel_test.go`.
- `crm_proposals` listeners (e.g., `ProposalChanged` downstream consumers in `law`/`adm` or agent plan approval) remain deferred to their owning waves.

## Slice 5 (follow-ups, CRM reports, contact key rotation, Slice 4 polish — branch feat/279-crm-followups-reports)

Routes done and registered under `routes/crm.go`:
- Follow-ups (`handlers/crmfollowups/`): `GET /erp/crm/follow-ups`, `POST /erp/crm/follow-ups/{id}/completion`, `POST /erp/crm/follow-ups/{id}/cancellation`.
- CRM conversion reports (`handlers/crmreports/`): `GET /erp/crm/relatorios`.

Supporting pieces ported: `services/crmfollowups.Sweep` (with `SweepLockKey` advisory lock and São Paulo timezone), `jobs.SweepFollowUps` registered in `bootstrap/app.go`, `policies.ViewAllFollowUps` / `HandleFollowUp` / `ViewCrmReports`, `handlers/cases/store.go` & `update.go` `CancelCaseOpened` integration, `services/crmreports` (`Filters`, `ParseFilters`, `SummaryFor`), `http/pages/crm_follow_ups.go` & `crm_reports.go`, Slice 4 Vetto polish (`sealedTextFields` `DontFlash` additions, `TemplateInput` `Fee.Mode`/`Scope` 422 checks, `reviseInTx`/`Expire` nesting flatten), and 28 tests across `tests/feature/crm_follow_ups_test.go` (14), `tests/feature/crm_reports_test.go` (12), and `tests/feature/crm_contact_key_rotation_test.go` (2).

Deferred cross-module boundary in Slice 5: `TestRetentionErasureIsCountedOnce` simulates the `crm_retention` erasure/sweep transition (`opportunities` deletion + `crm_funnel_aggregates` insertion) until the `crm_retention` slice is ported.

Deviations and gaps so far: the list filters drop an invalid `type` value instead of answering 422 (`r.Query` is lenient); `Authorize` of the triage form runs before validation, so a member without the permission gets 403, not 422; `support/exportguard` and `support/consent` are new shared helpers (the consent JSON is copied from `resources/consent/`, to be removed at cutover).

## Slice 6 (CRM supervision, CRM retention, `brdocs` → `brdocuments` consolidation — branch feat/279-crm-supervision-retention)

Routes done and registered under `routes/crm.go` + `routes/web.go`:
- Supervision (`handlers/crmfunnel/assistant.go`, `handlers/members/profile.go`): `PUT /erp/crm/oportunidades/{id}/assistente`, `PATCH /adm/users/{member_id}`.
- Retention & conflict records (`handlers/crmcontacts/retention.go`): `POST /erp/crm/contatos/{id}/eliminacao`, `GET /erp/crm/registros-de-conflito`, `GET /erp/crm/registros-de-conflito/{id}`.

Supporting pieces ported: `policies.SetAssistant` / `policies.ViewCrmConflictRecords`, `database/seeders.SeedSupervisionOpportunity`, `services/crmretention` (`RequestErasure`, `Sweep`, `SweepFirm`, `AddYearsCC132`, `KeyRotators`, conflict-record retention, Vault lead purge, and `actaz.crm_erasure` GUC save/restore), `jobs.ApplyCrmRetention` registered in `bootstrap/app.go`, `support/brdocs` consolidated into `support/brdocuments`, and 42 tests across `tests/feature/crm_supervision_test.go` (20) and `tests/feature/crm_retention_test.go` + `crm_retention_part2_test.go` (22).

## Slice 7 (final CRM slice: channel capture & client portal — branch feat/279-crm-final)

**154 / 154 CRM tests complete** in [test-map.md](contract/test-map.md) (152 passing + 2 Rust-only data-migration `t.Skip` rows above).

Routes done and registered under `routes/crm.go`, `routes/portal.go`, and `routes/web.go`:
- Channel capture inbox (`handlers/crmcapture/`): `GET /erp/crm/captura`, `POST /erp/crm/captura/{id}/atribuir`, `POST /erp/crm/captura/{id}/status`.
- Client portal public & authenticated (`handlers/portal/`): `GET|POST /portal/entrar`, `GET|POST /portal/codigo`, `GET /portal/magic`, `GET /portal/privacidade`, `GET /portal`, `GET /portal/processos/{id}`, `POST /portal/solicitacoes/{id}/upload`, `POST /portal/sair`, `POST /portal/sair-de-todos`.
- ERP portal curation (`handlers/portal/erp.go`, `handlers/portal/erp_cases.go`): `POST /erp/crm/contacts/{id}/portal/convite`, `.../suspender`, `.../revogar`, `PUT /erp/juridico/cases/{id}/portal`, `PUT /erp/juridico/cases/{case_id}/publicacoes/{pub_id}/portal`, `PUT /erp/juridico/cases/{case_id}/prazos/{deadline_id}/portal`, `PUT /erp/juridico/processos/{case_id}/documentos-exigidos/{id}/portal`.

Supporting pieces ported: `services/crmcapture` (`ExportForContact`, `ListEntries`, `ListMembers`, `AssignEntry`, `UpdateStatus`), `models/portal.go` (`PortalLoginToken`, `PortalSession`, `PortalAuditLog`, `DocumentRequirement`), `policies/portal.go` (`ManagePortal`), `support/portalmail`, `services/portal` (passwordless login, 5-attempt OTP lockout, 60s cooldown / 5/h rate limit, 30m idle / 8h max session, curated visibility, `SweepExpired`, `RotateEncryptedFields` with `actaz.portal_key_rotation` GUC save/restore), `jobs.SweepPortal` and `legalcase.OnPortalReset` / `legalcase.OnSealChange` hooks registered in `bootstrap/app.go`, `http/pages/crm_capture.go` & `portal.go`, and 14 tests across `tests/feature/crm_channel_capture_test.go` (8) and `tests/feature/crm_client_portal_test.go` (6).

Cross-module stand-ins for AGENTS (#288) and PLATFORM (#289):
- `services/whatsapp` (`wa_retention::send_template_message`, AGENTS #288): not yet ported in Go; `TestWhatsappOptInAndCrossChannelOptOutAreHonored` inserts the `whatsapp_threads` row directly via SQL and verifies `crmcapture.MirrorWhatsappOptIn`, `crmcapture.MirrorWhatsappOptOut`, and `crmcapture.IsWhatsappOptedOut`.
- `services/document_validation` (AGENTS #288): not yet ported in Go; `handlers/portal.UploadDocument` stores the uploaded file in Vault (`vault.StoreBytes`), transitions the `document_requirements` row to `recebido`, records the `ClientPortal` capture entry, and writes `portal_audit_logs`. AI document validation hooks in when AGENTS (#288) lands.
- `services/lgpd_requests` (`PORTAL /portal/meus-dados` routes, PLATFORM #289): deferred to PLATFORM (#289), which owns `DataSubjectRequest`.
- `services.Services.PortalMailer` defaults to `portalmail.DefaultMailer{}` (`go.laravel.com/mail`) and is swapped with `fakePortalMailer` in `crm_client_portal_test.go`.

## Notes for the next worker

- Models `Contact`, `FunnelStage`, `Opportunity`, `FollowUp` are in `models/crm.go`; factories in `tests/factories_crm.go`. Consent, interaction, conflict and checklist models are still to write.
- The national holiday table in `support/businessday` duplicates the Rust `NationalCalendar` holidays (Lei 662/1949, Lei 6.802/1980, Lei 14.759/2023). If LAW-DEADLINES ports a shared calendar, point `businessday` at it.
- A statement refused by a constraint aborts the test transaction; wrap it in `db.Transaction` (a savepoint) as `refused` in `crm_database_test.go` does.
- Stylus limits are strict (20 lines per function, tests included): write helpers from the start.
