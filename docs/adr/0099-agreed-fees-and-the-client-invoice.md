# ADR 0099: Agreed fees on invoices and the client's invoice

- **Status:** Accepted
- **Issue:** [#519](https://github.com/luisfelipeluis49/actaz/issues/519) (2026-12-25)
- **Depends on:** [Finance core (ADR 0035)](0035-finance-core.md), [consolidated invoicing (ADR 0039)](0039-consolidated-invoicing.md), [case fees (ADR 0045)](0045-case-linked-fees-and-sucumbencia.md)
- **Legal rules:** 6, 11, 17 and 22 in [finance legal rules](../domain/finance-legal-rules.md)

## Context

An invoice could only be made from approved hours or a paid expense. A firm that agreed a monthly retainer or a fixed fee had nothing to bill, although the agreement was in the case. And the invoice that the client got named neither the client nor the firm, did not say what was done or where to pay, and carried reminders and names that the firm keeps for itself.

## Decisions

### Billing an agreed fee

- **The case has a plan** (`case_fee_plans`, `case_fee_pauses`, `case_fee_instalments`): the first and the last month, pauses, instalments, and what was already charged before ActaZ. It is one form in the fees of the case, for whoever may manage them. A revision number refuses a form that is older than the last change. An agreed fee without a plan is listed in "Falta algo para faturar", so it is never forgotten in silence.
- **Nothing is written ahead.** What is due is calculated from the agreements and the plan each time (`fee_billing::FeeBook`). There is no job that makes invoices. A person picks the month or the instalment, sees the draft and issues it. Nothing is sent to a client.
- **A month is billed once.** The month belongs to the case and not to the agreement, so a new agreement in the middle of a year cannot bill a month again. The firm's row is locked, and a unique partial index on (firm, case, month) of active items stands behind it. Deleting a draft, taking the item out or cancelling the invoice frees the month.
- **Which fee a month has.** The agreement in force on the first day of the month; for the month in which the first agreement begins, that one. A month is never split by days: a firm that wants a part of a month adds a manual item or a fixed instalment. A month becomes due on its first day.
- **A new version replaces the fee before it or adds to it.** A person says which when a monthly or fixed fee was agreed before; nobody guesses it. A success fee is always an addition. A version from before the question was asked has no answer. When it may have swallowed a fixed fee, the case is listed in "Falta algo para faturar" and its instalments wait until somebody answers, once. The version itself stays append only.
- **What a new version leaves behind.** Months before its start stay due at the old price. Instalments that fall due before another kind of fee takes over stay due; later ones are held back and listed. A monthly fee that begins after the last planned month is listed too. A fixed fee that begins again after another kind of fee counts from zero, and none of its instalments falls due before it begins.
- **Who pays.** A month or an instalment belongs to the client who agreed that fee. When the case has another client now, the queue says so and does not tick it.
- **Instalments.** The open instalments of a fixed fee must add up to what is still to be charged: the agreed amount, less what invoices and fee events took, less what was charged before. One payment is one instalment. An instalment can go on an invoice from 30 days before its due date. When the amount of the agreement changes and the plan no longer adds up, its instalments are held back and the case is listed as incomplete. An instalment on an invoice cannot be changed, also not through SQL. Its number ("parcela 2 de 3") is stored, so a new plan never repeats a number that the client has read. The form names the open instalments that it replaces, and is refused when a draft or an event took one of them meanwhile.
- **One way for each amount.** Fee events (ADR 0045) also make receivables. On a case with a monthly or fixed fee, a contractual event says to which open month or instalment it belongs, or that it is an amount of its own. The date of the event decides nothing: January's fee is often dated in February. The named month or instalment leaves the queue only when its events cover the whole price. Otherwise it stays, not ticked, with a note that has the date and the amount of the event. An event from before the question was asked takes nothing out. It puts the note on every open month until its own date and on every open instalment, until somebody answers. An event for something that an invoice holds is refused.
- **A changed fee stops the draft.** The issue asks the same question as the queue: would this month or instalment be offered now, to this client and with this amount, if the draft were not there? If not, the draft is refused.
- **Hours of a case with an agreed fee** are not hidden. They are marked, and not ticked at first, because the fee normally pays for them. The terms of the day of the work decide this, not those of today. A person decides.
- **Closed cases** bill until the month of `closed_on`, and what was due before stays due. A closed case whose fee nobody planned stays in "Falta algo para faturar". A first month after the closing, or the whole amount as already charged, says that nothing is owed. A closed case without a date keeps its months, not ticked, with a note.
- Success fees and fees awarded by the court stay with fee events: no calendar makes them due.

### What the client reads

- **One document, two shapes.** The page and the PDF read the same lines, parties and payment data. Both name the firm (name, CNPJ, OAB registration, address, phone) and the client (name, CPF or CNPJ). The firm's CNPJ comes from the settings of the service note and the client's document from `services::client_documents` ([ADR 0096](0096-client-registration-and-document.md)).
- **What was done.** A person may write a text for the client on each activity of a draft. It is shown on the page and in the PDF. The member's own note of the hour is offered beside the field, only to people who may read that note, and is never copied by the system. Without a text the line keeps its generic words. The text stays out of the service note, the receivable, charges and e-mails, which keep the generic text of rule 17. On a restricted case it is read and written only by people with access to the case, and an invoice reader without access sees one line without details.
- **What stays inside.** The name of the member, the note of the hour, the free text of the draft and the reminders to the firm (check withholding, attach the Simples statement, register the service note, issue a receipt) are not in the data of the page, in the PDF or in the texts made from an invoice. Tests say so.
- **The case is named by its number only.** The title is the firm's own name for it, so an invoice does not print it. Expenses issued before this decision keep the text that the client has read. A line without a number has its own text ("Honorários mensais — 02/2027").
- **A sealed case is not named at all.** The page and the PDF look at the case as it is now. The issue writes the numbers again, and sealing a case takes its number out of every item, also of issued invoices. A trigger allows only this one change to an issued item.
- **Withheld tax typed by hand** stays marked "(valor informado)", because a typed amount is never shown as calculated (#485). Where ActaZ does not calculate a withholding, the client reads a neutral sentence instead of the reminder to the firm.

### Where the client pays

- **One place.** Bank details are already in `finance_accounts`, so the PIX key and "mostrar nas faturas" are there too. At most one account of a firm is shown. It is an active bank account with a PIX key or complete bank details, and never the kind of account that holds the money of others (rule 6); the database checks this too. An ordinary bank account that received money of a client is refused until the firm has passed it on. If such money arrives later, invoices stop showing the account and the billing page says why.
- **The number as the bank writes it**, with its hyphen and a check digit that can be an X. Only its digits are compared with bank files.
- **Only an administrator** sets it, because whoever changes it changes where the money goes. The change is in the activity log without the values. The key is encrypted and included in key rotation, and is checked as a CPF, CNPJ, e-mail, mobile number or random key.
- **Read live.** An issued invoice shows the account of today, not of its issue, so a client never pays into a closed account. A cancelled invoice shows none. Without a chosen account the billing page says so, and the invoice is issued all the same.

## Consequences

- The number of a case that was unsealed does not come back to issued invoices.
- The billing settings of a case and the statements of client money still read the newest version of the agreement, also when it is a success fee. This was so before.
- Fee milestones that are not dates remain outside the queue (TODO(#42)).
- Bank slips, PIX charges and PIX codes with an amount are not part of this. The key is text to copy.
- A firm without a CNPJ in the settings of the service note has none on its invoice.
