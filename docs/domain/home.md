# Início (the ERP's first page)

Issue #392. `GET /erp` shows a person's day: what is due, what arrived, what is next. It is read-only and has no data
of its own (but for hiding the first steps). Code lives in `src/http/handlers/erp/home/`, `resources/js/pages/Erp/Dashboard.tsx` and
`resources/js/components/dashboard/`; the words are in `resources/js/i18n/inicio.ts`.

**The rule of the page:** each block uses the policy and the query of the module that owns the data, so it never shows
more than that module's page shows the same person. A block without permission is `null` and is not on the page. A block
that fails is also `null`: the error is reported and the rest still loads.

"Today" is the date in America/Sao_Paulo, read once per request.

## First steps (#519)

A new firm's page is empty, so its administrators (profile `Administrator`) get a list of where to begin
(`home/first_steps.rs`, `FirstSteps.tsx`). Nothing is ticked by hand: a step is done when the data says so.

| Step | Done when |
| --- | --- |
| Convide a equipe | The firm has a second member, invited or active |
| Cadastre os números da OAB | An active OAB registration exists (publications of a lawyer are found by it) |
| Cadastre o primeiro cliente | A contact exists |
| Cadastre o primeiro processo | A case exists |
| Defina valores por hora | A member has an hourly rate |
| Ative a verificação em duas etapas | This administrator has two-factor on, which is when recovery codes are given |

The list is gone once all are done. "Ocultar" (`POST /erp/primeiros-passos/ocultar`) hides it for that person only
(`firm_user.first_steps_hidden_at`). Publicações also says when no OAB number is registered.

## Indicators

The page shows the first four that the person may see, in this order. Each tile links to the page that explains it, with
the same filter when that page has one. The numbers of the small charts appear when the tile gets the pointer or the
keyboard's focus.

| Tile | Prop (`kpis`) | Counts | Permission |
| --- | --- | --- | --- |
| Prazos fatais · 7 dias | `fatal_deadlines` | Open deadlines with a fatal date from today to today + 6. Overdue ones are counted apart ("Além de 2 já vencidos") | `DeadlinePolicy::view_any` |
| Intimações não lidas | `new_publications` | The inbox's "Novas", whatever their date; the bars show the last seven days | `PublicationPolicy::view_any` |
| Horas na semana | `hours_week` | The person's own entries, Monday to Sunday | `timesheet.log` and `law.cases.view` |
| A receber · 30 dias | `receivables_30d` | Outstanding on titles due from today to today + 29. Overdue money is counted apart | `FinancePolicy::view` |
| Prazos para revisar | `reviews_pending` | Pending reviews of the person's own deadlines ([publication-reviews.md](publication-reviews.md)) | `law.cases.view` |
| Processos parados | `stalled_cases` | The person's open alerts as responsible lawyer ([stagnation-alerts.md](stagnation-alerts.md)) | `law.cases.view` |

## Lists

- **Próximos prazos:** the six nearest open deadlines, overdue first. One without a responsible person who can do the work
  says "Precisa de responsável" (#519). A line above the list counts all of them, also the ones that are not among the
  six, and links to them in Prazos. The urgency is the one of the Prazos page: "Fatal
  em N dias" starts five business days before the fatal date, on the calendar of that court. The page never works out a
  date itself; the engine does ([deadlines.md](deadlines.md)).
- **Intimações:** the first three rows of the inbox as it opens. The date is the *disponibilização*, not the legal
  publication date (CPC Art. 224 §2º).
- **Agenda:** the person's own items from the agenda ([agenda.md](agenda.md)), for today, for seven days
  (`?agenda=semana`) or for thirty (`?agenda=mes`). Any other value means today. At most nine are shown; the links lead
  to the agenda with the same person, areas and days (`agenda_until` is the last one). An appointment under way since an
  earlier day is listed under today with the time it ends.
- **Prazos para revisar** and **Meus processos parados** are only there while they have something to show.
- **Assistente jurídico** (permission `agentes.usar`): a request starts an agent session, as on the Assistente page.

## Sealed cases

Queries go through `LegalCase::visible_to`, `Deadline::open_visible_to` and the publications' `scope`. Someone without
access to a sealed case gets no row, no count and no title from it. One total goes further: "A receber" adds up every
title of the firm, as the finance screens do, so it includes titles of sealed cases without naming them.

The response is `private, no-store`, and Inertia encrypts the page in the browser's history. Rows never load their page
ahead: opening a publication marks it as read and opening a sealed case is recorded, so only a person may do it (#402).

## Recess

From 20/12 to 20/01 the line above the greeting says that procedural deadlines do not run (CPC Art. 220). It is a
reminder only: the engine already leaves those days out of every count.

## Tests

`tests/erp_home/` (counts, windows, order, permissions, sealed cases, tenancy) and `tests/ui-home.test.mjs`.
