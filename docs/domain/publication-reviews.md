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
`publication_reviews::flag_derived_deadlines(publication, previous_sha256, cancelled)`:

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
    (`GET …/revisoes-publicacao/{id}/calculo?trigger_date=&court_ref=`).
  - **Comarca or unit (#430).** The lawyer may choose a unit of the deadline's court. The form starts on the unit the
    deadline was saved with, and on none when it was saved without one: nothing is filled in from the publication
    here, so a recalculation never moves a date later on its own, and the form agrees with the corrected date of §7.
    `court_ref` missing keeps the stored court, the bare court (`8.26`) removes the unit, and a unit of another court
    is refused. The preview and the stored calculation carry `court_unit_not_chosen` when no unit is used.
  - The form sends the fatal date it showed (`confirmed_fatal_deadline`). The server recomputes and refuses a
    mismatch, so a date the user did not see is never saved.
  - **The deadline of the page (#519).** Recalculate and cancel send the revision the page was opened on
    (`seen_revision`). If the deadline changed since, for example because a judge's date was set, they are refused until
    the page is reloaded. The preview's `current` holds the date in force now, its `hand_basis` and its revision, and
    the page warns as soon as they differ.
  - The deadline gets the new `trigger_date` (and `availability_date` for availability triggers), publication date,
    soft and fatal dates, and the new trail. Logged as `deadline.publication_review_recalculated` with the previous
    and new fatal dates, the court reference and the rule version.
  - Deadlines created before the engine (no stored rule) can only be kept or cancelled.
- **History (#519):** a recalculation and a cancellation enter `deadline_changes`. Cancelling the deadline on
  its own page closes its pending review.
- **Filed deadline (#519):** the review waits for the double check. No decision is accepted, not even "keep", because a
  returned filing makes the new date matter again.
- **Date set by hand (#519):** a recalculation replaces it, and the form says so before the lawyer saves.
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
- **Início** ([home.md](home.md)): "Prazos para revisar" counts the pending reviews of deadlines **assigned to the user** and lists the
  first five.

**Notification.** Opening or updating a review notifies the deadline assignee (or case lead / firm admin fallback)
in-app and, according to their preferences, via the encrypted e-mail outbox (#101), alongside Início
and the Prazos section. Sealed cases are always redacted to `"Processo sigiloso"`. While the deadline is filed, everyone who may do
its double check is notified as well, except the person who filed it (#519).

**Tasks.** Tasks have no link to a publication or a deadline (only to a case), and #27 never creates tasks from
publications. The review page therefore lists the case's **open tasks** for the lawyer to check by hand. No task is
changed automatically.

## 6. Permissions

| Action | Permission |
| --- | --- |
| See reviews (Prazos, review page, Início) | `law.cases.view`, plus case visibility |
| Preview and decide | `law.cases.manage`, plus case visibility |

## 7. Decisions G4 and G5 (#107; #81 round 2)

Both answers confirm the behaviour above ("never changed automatically"); #107 adds the texts and the corrected date.

- **G4, cancelled communication.** The review page and the publication page show: "Comunicação cancelada pelo
  tribunal. Por segurança, o prazo fatal continua o mesmo: o ActaZ nunca o altera sozinho. Uma intimação cancelada
  pode não produzir efeitos até ser republicada (art. 280 do CPC), mas cabe ao advogado responsável, conferindo os
  autos, decidir se o prazo é mantido, recalculado ou cancelado." The decision form starts on **Manter** (before #107
  it pre-selected "Cancelar").
- **G5, corrected communication.** "Comunicação retificada pelo tribunal. Por segurança, continua valendo a data
  original, que é a mais antiga. Se a retificação alterou elemento essencial da intimação (nomes das partes ou dos
  advogados, número da OAB ou da sociedade — art. 272, § 2º, do CPC), o prazo pode ser contado a partir da
  retificação: a data abaixo é apenas uma opção para o advogado escolher." A card shows the original fatal date
  (still active) and the fatal date counted from the correction, with its calculation trail
  (`publication_reviews::correction_view`, the #24 engine with the stored rule). The correction's date is the
  publication's new availability date when DJEN changed it; otherwise, since DJEN sends no correction date, the
  São Paulo date ActaZ first saw the new content. "Recalcular" comes pre-filled with it; nothing changes until the
  lawyer decides. The card is shown only for deadlines counted from the DJEN availability date (`trigger_kind =
  availability`); other triggers keep the previous suggestion (their stored trigger date) and get no card.

`TODO(legal)`: the texts above were written from the triaged decision (#81 round-2 triage: "banner texts as given");
Gemini's literal wording was not available in the repository or the issues, so replace them if it differs.
