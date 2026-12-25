# ADR 0101: A Publication That Changes Case, and the Deadlines That Stay

- **Status:** Accepted
- **Date:** 2026-12-25
- **Issue:** [#519](https://github.com/luisfelipeluis49/actaz/issues/519)
- **Related:** [ADR 0097](0097-changing-a-deadline.md) (changing a deadline), [publications](../domain/publications.md),
  [deadline workflow](../domain/deadline-workflow.md)

## Context

A person links a publication to a case and makes a deadline from it. If the link was wrong and the publication moves to
another case, the deadline stays where it was made, and may be released to the portal of the client of that case. Nobody
was told. The deadline can be on the wrong case (it may even be another person's matter), and the right case has none.

## Decision

1. **A move never changes a deadline.** It does not move, cancel or recount it. Dates are a decision of a person, and a
   deadline never changes case (ADR 0097).
2. **The person sees it first.** The link form lists the open deadlines that would stay: title, fatal date, person
   responsible, and whether the client of that case sees it in the portal. The request carries the ids it listed
   (`seen_deadlines`). If there is an open deadline that was not listed, the move is refused.
3. **The link is marked, not the deadline.** `publication_deadlines.moved_at` is set when the publication's case is not
   the deadline's case, and cleared when the publication comes back. The warning is read from the state: a mark that
   nobody confirmed, on a deadline that is neither cancelled, filed nor met. A returned filing warns again.
4. **A person confirms.** "Conferi: o prazo fica neste processo" needs the right to change the deadline. It stores who
   and when, and writes `deadline.moved_publication_checked` to the audit log. The next move asks again.
5. **Held back from the portal.** While the mark is unconfirmed and the deadline is not cancelled, the client of the old
   case does not see it, in the portal and in the assistant, also when it is filed or met. Nobody can release it either.
   `portal_visible` is not changed, so a confirmation brings back exactly what was released, and nothing else.
6. **One notice for each move** to the person responsible (`deadline_changed`), unless they made the move. It does not
   name the other case.
7. **Secrecy.** The warning never names the new case. The link to the publication, to make the deadline there, is shown
   only to a person who may see the case the publication is on now. The preview lists only deadlines on cases that the
   person may see. A publication lists only deadlines on cases that the reader may see, and the reason of a cancellation
   only to who may see the publication's case.
8. **The publication returns to the inbox** when the new case has no live deadline from it, so the deadline there is not
   forgotten.
9. **A move that meets the making of a deadline.** A deadline is linked to its publication under the publication's
   lock, from the form and from the Domicílio. If the publication is on another case by then, the link is marked, the
   publication keeps the state the move gave it, and the person responsible is told. The person who saved the form is
   sent to the page of the deadline, which says so without naming the new case. In the opposite order, the move finds
   a deadline that its page did not list, and is refused.

## Consequences

- The migration marks the links that were already on two cases. It sends no notices for them; the warning and the hold
  are enough to find them.
- A communication of the Domicílio that already has a deadline still cannot change case. It moves only through its
  publication. A new ciência never joins a deadline that stayed on a former case.
- A person who may change the deadline can confirm it without seeing the new case. They confirm only that the deadline
  belongs where it is.
