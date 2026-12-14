# LAW-PUBS (#283): ported so far, and what is still open

## Ported in PR #297 & PR #298 (publication reviews)

| Slice | Where |
| --- | --- |
| Publications inbox (`Erp/Law/Publications/Index`), filters, detail (`Show`), manual link, dismiss/restore, deadline from publication | `handlers/publications`, `policies/publications.go`, `http/pages/publications.go` |
| DJEN import pipeline: daily/catch-up plan, CNJ blind-index + OAB matcher, store/refresh with revisions, court-calendar `publication_date`, audit runs with redacted query keys, sealed-case encryption & `OnSealChange` hook | `support/publications`, `services/publicationimport` |
| DJEN HTTP source, process-wide rate limiter, fake source, `publications:import` command | `support/publications/{djen,djen_parse,ratelimit,fake}.go`, `commands/publications_import.go` |
| Sealed-case publications tests | `tests/feature/publications_sealed_test.go` |
| Publication reviews (`Erp/Law/PublicationReviews/Show`), preview, keep/recalculate/cancel decisions, correction card, dashboard `publication_ops` pending reviews, Prazos & case dossier deadline rows | `handlers/publicationreviews`, `handlers/cases/deadlines.go`, `handlers/dashboard/dashboard.go`, `handlers/deadlines/index.go`, `support/deadlinecalc/pubreview.go`, `support/publications/reviews.go`, `tests/feature/publication_reviews_*_test.go` |

## Stand-ins for other modules / later slices (replace when they land)

| What | Where | Owner |
| --- | --- | --- |
| `StaleTribunals` stays empty on `Erp/Law/Publications/Index` | `handlers/publications/index.go` | LAW-PUBS next slice (tribunal freshness, #90) |
| `CanAudit` stays `false` on `Erp/Law/Publications/Index` | `http/pages/publications.go` | LAW-PUBS next slice / Domicílio / monitoring |
| `PurgeIndex` hook is a no-op stub | `support/publications/content.go` | AGENTS (#288, RAG index purge) |
| `publications:import` runs on demand; daily 03:00 São Paulo scheduler wiring is open | `commands/publications_import.go`, `services/publicationimport/run.go` | PLATFORM (#289, scheduler) |
| Key rotation (`sealed:rotate-keys`): `ResealForCase` is wired to `legalcase.OnSealChange`, so `legal_cases` rotation re-encrypts `publications.sealed_content` and `publication_revisions.sealed_payload`; `publications` also owns `portal_summary_*` (not ported yet), so the standalone `ServiceRotator` waits for `legal_cases` and Client Portal | `support/publications/content.go`, `support/sealed/registry_data.go` | LAW-CASES (#281) / PLATFORM (#289) |

## Not yet ported (next slices of #283)

- Tribunal freshness check (`tests/tribunal_freshness.rs`, `src/services/publications/freshness.rs`)
- DJEN caderno reconciliation (`tests/caderno_reconciliation.rs`, `src/services/publications/caderno.rs`)
- Domicílio Judicial Eletrônico (`tests/domicilio.rs`, `src/services/domicilio/*`)
- Process monitoring (`tests/process_monitoring.rs`, `src/services/process_monitoring/*`)
