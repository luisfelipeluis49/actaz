# ADR 0099: Agreed fees on invoices and the client's invoice

- **Status:** Accepted
- **Issue:** [#519](https://github.com/luisfelipeluis49/actaz/issues/519) (2026-12-25)
- **Depends on:** [Finance core (ADR 0035)](0035-finance-core.md), [consolidated invoicing (ADR 0039)](0039-consolidated-invoicing.md), [case fees (ADR 0045)](0045-case-linked-fees-and-sucumbencia.md)
- **Legal rules:** 8, 11, 17 and 22 in [finance legal rules](../domain/finance-legal-rules.md)

## Context

An invoice could only be made from approved hours or a paid expense. A firm that agreed a monthly retainer or a fixed fee had nothing to bill, although the agreement was in the case. And the invoice that the client got named neither the client nor the firm, did not say what was done or where to pay, and carried reminders and names that the firm keeps for itself.

## Decisions

### Billing an agreed fee

- **The case has a plan** (`case_fee_plans`, `case_fee_pauses`, `case_fee_instalments`): the first and the last month, pauses, instalments, and what was already charged before ActaZ. It is one form in the fees of the case, for whoever may manage them. A revision number refuses a form that is older than the last change. An agreed fee without a plan is listed in "Falta algo para faturar", so it is never forgotten in silence.
- **Nothing is written ahead.** What is due is calculated from the agreements and the plan each time (`fee_billing::FeeBook`). There is no job that makes invoices. A person picks the month or the instalment, sees the draft and issues it. Nothing is sent to a client.
- **A month is billed once.** The month belongs to the case and not to the agreement, so a new agreement in the middle of a year cannot bill a month again. The firm's row is locked, and a unique partial index on (firm, case, month) of active items stands behind it. Deleting a draft, taking the item out or cancelling the invoice frees the month.
- **Which fee a month has.** The agreement in force on the first day of the month; for the month in which the first agreement begins, that one. A month is never split by days: a firm that wants a part of a month adds a manual item or a fixed instalment. A month becomes due on its first day.
- **Instalments.** The open instalments of a fixed fee must add up to what is still to be charged: the agreed amount, less what invoices and fee events took, less what was charged before. One payment is one instalment. An instalment can go on an invoice from 30 days before its due date. When the amount of the agreement changes and the plan no longer adds up, its instalments are held back and the case is listed as incomplete. An instalment on an invoice cannot be changed, also not through SQL.
- **One way for each amount.** Fee events (ADR 0045) also make receivables. A month or an amount that an event has made receivable is not due on an invoice, and an event for something that an invoice holds is refused.
- **A changed fee stops the draft.** The issue reads the agreed amount again and refuses a draft whose month has another amount now. The amount of an instalment on a draft cannot change.
- **Hours of a case with an agreed fee** are not hidden. They are marked, and not ticked at first, because the fee normally pays for them. A person decides.
- **Closed cases** still bill what became due, and are not asked for a plan.
- Success fees and fees awarded by the court stay with fee events: no calendar makes them due.

### What the client reads

- **One document, two shapes.** The page and the PDF read the same lines, parties and payment data. Both name the firm (name, CNPJ, OAB registration, address, phone) and the client (name, CPF or CNPJ). The firm's CNPJ comes from the settings of the service note and the client's document from `services::client_documents` ([ADR 0096](0096-client-registration-and-document.md)).
- **What was done.** A person may write a text for the client on each activity of a draft. It is shown on the page and in the PDF. The member's own note of the hour is offered beside the field, only to people who may read that note, and is never copied by the system. Without a text the line keeps its generic words. The text stays out of the service note, the receivable, charges and e-mails, which keep the generic text of rule 17. On a restricted case it is read and written only by people with access to the case, and an invoice reader without access sees one line without details.
- **What stays inside.** The name of the member, the note of the hour, the free text of the draft and the reminders to the firm (check withholding, attach the Simples statement, register the service note, issue a receipt) are not in the data of the page, in the PDF or in the texts made from an invoice. Tests say so.
- **Withheld tax typed by hand** stays marked "(valor informado)", because a typed amount is never shown as calculated (#485). Where ActaZ does not calculate a withholding, the client reads a neutral sentence instead of the reminder to the firm.

### Where the client pays

- **One place.** Bank details are already in `finance_accounts`, so the PIX key and "mostrar nas faturas" are there too. At most one account of a firm is shown. It is an active bank account with a PIX key or complete bank details, and never an account that holds the money of others (rule 8); the database checks this too.
- **Only an administrator** sets it, because whoever changes it changes where the money goes. The change is in the activity log without the values. The key is encrypted and included in key rotation, and is checked as a CPF, CNPJ, e-mail, mobile number or random key.
- **Read live.** An issued invoice shows the account of today, not of its issue, so a client never pays into a closed account. A cancelled invoice shows none. Without a chosen account the billing page says so, and the invoice is issued all the same.

## Consequences

- Fee milestones that are not dates remain outside the queue (TODO(#42)).
- Bank slips, PIX charges and PIX codes with an amount are not part of this. The key is text to copy.
- A firm without a CNPJ in the settings of the service note has none on its invoice.
