# LAW-PUBS (#283): ported so far, and what is still open

## Ported in PR #297 & PR #298 (publication reviews)

| Slice | Where |
| --- | --- |
| Publications inbox (`Erp/Law/Publications/Index`), filters, detail (`Show`), manual link, dismiss/restore, deadline from publication | `handlers/publications`, `policies/publications.go`, `http/pages/publications.go` |
| DJEN import pipeline: daily/catch-up plan, CNJ blind-index + OAB matcher, store/refresh with revisions, court-calendar `publication_date`, audit runs with redacted query keys, sealed-case encryption & `OnSealChange` hook | `support/publications`, `services/publicationimport` |
| DJEN HTTP source, process-wide rate limiter, fake source, `publications:import` command | `support/publications/{djen,djen_parse,ratelimit,fake}.go`, `commands/publications_import.go` |
| Sealed-case publications tests | `tests/feature/publications_sealed_test.go` |
| Publication reviews (`Erp/Law/PublicationReviews/Show`), preview, keep/recalculate/cancel decisions, correction card, dashboard `publication_ops` pending reviews, Prazos & case dossier deadline rows | `handlers/publicationreviews`, `handlers/cases/deadlines.go`, `handlers/dashboard/dashboard.go`, `handlers/deadlines/index.go`, `support/deadlinecalc/pubreview.go`, `support/publications/reviews.go`, `tests/feature/publication_reviews_*_test.go` |
| Tribunal freshness (`DjenTribunal`, `CheckTribunalFreshness`, `StaleTribunals`, `Erp/Law/Publications/Index` & `Erp/Dashboard` warnings) and DJEN caderno reconciliation (`CadernoRun`, `ReconcileCadernos`, streaming ZIP scanner, `Erp/Law/Publications/Cadernos`) | `support/tribunals`, `support/publications/{freshness,caderno,reconciliation}.go`, `jobs/publications.go`, `handlers/cadernoruns`, `tests/feature/{tribunal_freshness,caderno_reconciliation}_test.go` |

## Stand-ins for other modules / later slices (replace when they land)

| What | Where | Owner |
| --- | --- | --- |
| `PurgeIndex` hook is a no-op stub | `support/publications/content.go` | AGENTS (#288, RAG index purge) |
| `publications:import` and `CheckTribunalFreshness` / `ReconcileCadernos` scheduler wiring is open | `commands/publications_import.go`, `jobs/publications.go` | PLATFORM (#289, scheduler) |
| Key rotation (`sealed:rotate-keys`): `ResealForCase` is wired to `legalcase.OnSealChange`, so `legal_cases` rotation re-encrypts `publications.sealed_content` and `publication_revisions.sealed_payload`; `publications` also owns `portal_summary_*` (not ported yet), so the standalone `ServiceRotator` waits for `legal_cases` and Client Portal | `support/publications/content.go`, `support/sealed/registry_data.go` | LAW-CASES (#281) / PLATFORM (#289) |

## Not yet ported (next slices of #283)

- Domicílio Judicial Eletrônico (`tests/domicilio.rs`, `src/services/domicilio/*`)
- Process monitoring (`tests/process_monitoring.rs`, `src/services/process_monitoring/*`)
