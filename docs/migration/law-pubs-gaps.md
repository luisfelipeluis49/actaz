# LAW-PUBS (#283): ported so far, and what is still open

## Ported in PR #297, PR #298, PR #301 & Domicílio (PR pending)

| Slice | Where |
| --- | --- |
| Publications inbox (`Erp/Law/Publications/Index`), filters, detail (`Show`), manual link, dismiss/restore, deadline from publication | `handlers/publications`, `policies/publications.go`, `http/pages/publications.go` |
| DJEN import pipeline: daily/catch-up plan, CNJ blind-index + OAB matcher, store/refresh with revisions, court-calendar `publication_date`, audit runs with redacted query keys, sealed-case encryption & `OnSealChange` hook | `support/publications`, `services/publicationimport` |
| DJEN HTTP source, process-wide rate limiter, fake source, `publications:import` command | `support/publications/{djen,djen_parse,ratelimit,fake}.go`, `commands/publications_import.go` |
| Sealed-case publications tests | `tests/feature/publications_sealed_test.go` |
| Publication reviews (`Erp/Law/PublicationReviews/Show`), preview, keep/recalculate/cancel decisions, correction card, dashboard `publication_ops` pending reviews, Prazos & case dossier deadline rows | `handlers/publicationreviews`, `handlers/cases/deadlines.go`, `handlers/dashboard/dashboard.go`, `handlers/deadlines/index.go`, `support/deadlinecalc/pubreview.go`, `support/publications/reviews.go`, `tests/feature/publication_reviews_*_test.go` |
| Tribunal freshness (`DjenTribunal`, `CheckTribunalFreshness`, `StaleTribunals`, `Erp/Law/Publications/Index` & `Erp/Dashboard` warnings) and DJEN caderno reconciliation (`CadernoRun`, `ReconcileCadernos`, streaming ZIP scanner, `Erp/Law/Publications/Cadernos`) | `support/tribunals`, `support/publications/{freshness,caderno,reconciliation}.go`, `jobs/publications.go`, `handlers/cadernoruns`, `tests/feature/{tribunal_freshness,caderno_reconciliation}_test.go` |
| Domicílio Judicial Eletrônico (`Erp/Law/Domicilio/{Index,Show,Communication}`, J1 checklist, encrypted representatives/credentials, metadata listing `SyncDomicilio`, J3 Abrir Teor + immutable `DomicilioOpening`, J4/J5 evaluation + paired DJEN trigger, J6 5-year retention purge, `KeyRotators`) | `support/brdocs`, `support/ratelimit`, `support/domicilioapi`, `models/domicilio.go`, `policies/domicilio.go`, `services/domicilio`, `jobs/domicilio.go`, `handlers/domicilio`, `tests/feature/domicilio_*_test.go` |

## Stand-ins for other modules / later slices (replace when they land)

| What | Where | Owner |
| --- | --- | --- |
| `PurgeIndex` hook is a no-op stub | `support/publications/content.go` | AGENTS (#288, RAG index purge) |
| `publications:import`, `CheckTribunalFreshness`, `ReconcileCadernos`, `SyncDomicilio`, and `domicilio.PurgeRetention` scheduler/retention sweep wiring is open | `commands/publications_import.go`, `jobs/{publications,domicilio}.go`, `services/domicilio/retention.go` | PLATFORM (#289, scheduler & retention) |
| Key rotation (`sealed:rotate-keys`): `ResealForCase` is wired to `legalcase.OnSealChange`, so `legal_cases` rotation re-encrypts `publications.sealed_content` and `publication_revisions.sealed_payload` (standalone `ServiceRotator` waits for `legal_cases` & Client Portal); `domicilio.KeyRotators()` is already wired in `commands/commands.go` for `domicilio_communications` & `domicilio_openings`; `domicilio_openings` member-removal pseudonymization awaits `member_removal` | `support/publications/content.go`, `services/domicilio/keys.go`, `commands/commands.go`, `support/sealed/registry_data.go` | LAW-CASES (#281) / PLATFORM (#289) |

## Not yet ported (next slices of #283)

- Process monitoring (`tests/process_monitoring.rs`, `src/services/process_monitoring/*`)
