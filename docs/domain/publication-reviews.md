# Publication reviews: cancelled or changed publications and their deadlines

- **Issue:** #91 (spike 0007, draft 6)
- **Architecture:** [ADR 0016](../adr/0016-publication-operations.md), decision 1
- **Related:** [publications](publications.md) (#27), [deadlines](deadlines.md) (#24), [court calendar](court-calendar.md) (#25)

## 1. Why

A DJEN communication can be cancelled after it was published, or its content can be corrected. The DJEN OpenAPI
spec (`djen.yml` v1.0.4, `DELETE /api/v1/comunicacao/{id}`) says that once a cancelled communication is available,
"o conteúdo será substituído pelo motivo de cancelamento" (spike 0007 §1.2). A deadline created from that
publication may then be wrong, or no longer owed. ActaZ never decides this on its own. Whether a cancelled or
corrected intimation still runs a deadline is a legal judgement:

- CPC Art. 280: "As citações e as intimações serão nulas quando feitas sem observância das prescrições legais."
- CPC Art. 272 §2º: "Sob pena de nulidade, é indispensável que da publicação constem os nomes das partes e de seus
  advogados, com o respectivo número de inscrição na Ordem dos Advogados do Brasil, ou, se assim requerido, da
  sociedade de advogados."
- CPC Art. 272 §8º: "A parte arguirá a nulidade da intimação em capítulo preliminar do próprio ato que lhe caiba
  praticar, o qual será tido por tempestivo se o vício for reconhecido."

(planalto.gov.br, Lei 13.105/2015, checked 2026-12-03.) A lawyer therefore decides each case, and **a fatal date is
never changed without that decision**.

## 2. Flagging (import)

`refresh()` in `src/services/publications/import.rs` already detects a content change (new `content_sha256`) and
logs `publication.cancelled` or `publication.revised`. It then calls
`publication_review::flag_derived_deadlines(publication, previous_sha256, cancelled)`:

1. It finds every deadline created from the publication (`publication_deadlines`) that is still **open**
   (`completed_at IS NULL AND cancelled_at IS NULL`).
2. For each one it opens a `publication_reviews` row: `kind` is `cancelled` or `changed`, `status = pending`, with
   the hash before (`previous_sha256`) and after (`current_sha256`) and the fatal date at that moment.
3. **No duplicates.** A partial unique index allows one pending review per deadline. A further change while the
   review is pending updates that row: the new hash, and the kind becomes `cancelled` if either change was a
   cancellation. The original "before" hash is kept.
4. A deadline that is already closed is not flagged. A decided review stays as history; a later change opens a new
   one.
5. Logged as `deadline.publication_review_opened` / `deadline.publication_review_updated` (subject: the deadline;
   metadata: review id, publication id, kind, fatal date).

Nothing on the deadline changes at this point.

## 3. Decision (state machine)

```text
pending ──keep────────► kept          (deadline unchanged)
        ──recalculate─► recalculated  (engine re-run, new dates)
        ──cancel──────► cancelled     (deadline closed as cancelled)
```

- Only `pending` can be decided, once. Deciding again is a pt-BR validation error ("Esta revisão já foi decidida.").
- Requires `law.cases.manage`, and the deadline's case must be visible to the user (sealed cases, #28). Other firms'
  reviews and sealed cases outside the allow-list answer 404.
- **Keep:** nothing changes. Optional note. Logged as `deadline.publication_review_kept`.
- **Recalculate:** the deadline's stored rule (kind, length, unit, doubling, court, soft offset, trigger kind) is
  re-run through the #24 engine with the court calendar (#25), with **a trigger date the lawyer confirms**. The page
  suggests the publication's new availability date when the deadline counts from availability, otherwise the
  stored trigger date.
  - The page shows the engine's new dates and calculation trail before saving
    (`GET …/revisoes-publicacao/{id}/calculo?trigger_date=`).
  - The form sends the fatal date it showed (`confirmed_fatal_deadline`). The server recomputes and refuses a
    mismatch, so a date the user did not see is never saved.
  - The deadline gets the new `trigger_date` (and `availability_date` for availability triggers), publication date,
    soft and fatal dates, and the new trail. Logged as `deadline.publication_review_recalculated` with the previous
    and new fatal dates and the rule version.
  - Deadlines created before the engine (no stored rule) can only be kept or cancelled.
- **Cancel:** a reason is required. Sets `deadlines.cancelled_at`, `cancelled_by_id` and `cancellation_reason`.
  Logged as `deadline.cancelled`. The reason is free text and may describe a sealed case, so it is stored on the
  deadline and the review but **not** copied into the log.
- Recalculate and cancel are refused if the deadline was closed in the meantime; it can still be kept.
- Recalculating or cancelling marks any pending #25 calendar review (`deadline_reviews`) of that deadline as
  `superseded`, because it was computed from the old trigger. The #25 recalculation also skips cancelled deadlines,
  and accepting a #25 review of a cancelled deadline is refused.

## 4. Open and cancelled deadlines

A deadline is **open** when `completed_at IS NULL AND cancelled_at IS NULL` (the contract shared with #29). Cancelled
deadlines are left out of the Prazos list, the agenda and the #25 recalculation. The case page lists them with the
status "Cancelado"; the publication page marks them "(cancelado)".

## 5. Where pending reviews show

- **Prazos:** a red section "Publicações de origem canceladas ou alteradas", next to the #25 calendar reviews, with a
  link to each review. The deadline's row shows "Publicação de origem cancelada — revisão pendente" (or
  "alterada").
- **Case page** and **agenda item:** "Publicação de origem cancelada/alterada — revisão pendente", linking to the
  review.
- **Review page** (`/erp/juridico/prazos/revisoes-publicacao/{id}`): the deadline, the publication's current state,
  the case's open tasks and the decision form.
- **Dashboard:** "Prazos para revisar" counts the pending reviews of deadlines **assigned to the user** and lists the
  first five.

**Notification.** There is no notification system yet, so the dashboard widget and the Prazos section are how the
responsible lawyer learns of a review. `TODO(notifications)`: e-mail the assignee when a review opens.

**Tasks.** Tasks have no link to a publication or a deadline (only to a case), and #27 never creates tasks from
publications. The review page therefore lists the case's **open tasks** for the lawyer to check by hand. No task is
changed automatically.

## 6. Permissions

| Action | Permission |
| --- | --- |
| See reviews (Prazos, review page, dashboard) | `law.cases.view`, plus case visibility |
| Preview and decide | `law.cases.manage`, plus case visibility |

## 7. TODO(legal)

1. Whether a deadline counted from a DJEN communication that the tribunal later **cancelled** still runs, or whether
   the intimation is void (CPC Art. 280) until a new one is published. ActaZ only asks the lawyer.
2. Whether a **corrected** publication (new content) restarts the term from the new availability date, or only when
   the correction affects the elements of CPC Art. 272 §2º. The page suggests the new availability date but the
   lawyer decides.
