# ADR 0039: Consolidated invoicing

- **Status:** Accepted
- **Issue:** #45; withholding rules of 2027: [#473](https://github.com/luisfelipeluis49/actaz/issues/473) (2026-12-23); withheld amount typed by hand: [#485](https://github.com/luisfelipeluis49/actaz/issues/485) (2026-12-24); public bodies: [#479](https://github.com/luisfelipeluis49/actaz/issues/479) (2026-12-25); blocked work, dates and the list: [#519](https://github.com/luisfelipeluis49/actaz/issues/519) (2026-12-25); agreed fees and the client's invoice: [ADR 0099](0099-agreed-fees-and-the-client-invoice.md) (2026-12-25)
- **Depends on:** [Finance core (ADR 0035)](0035-finance-core.md), [timesheets (ADR 0036)](0036-timesheets-with-rate-masking.md), [payables and receivables (ADR 0037)](0037-finance-payables-receivables.md)
- **Legal rules:** 11, 17, 18, 19 and 22 in [finance legal rules](../domain/finance-legal-rules.md)

## Context

Approved time entries need a controlled route into a client invoice and the existing receivable-title subledger. A draft must reserve its entries across concurrent requests, an issued invoice must be immutable, and cancellation must restore the approved time entries without erasing the number or accounting trail.

M1 legal cases link to their client directly through `legal_cases.contact_id`. The existing `contacts.contact_type` only distinguishes `lead` from `client`; it does not distinguish PF from PJ. The invoicing schema therefore adds `contacts.is_company` (false by default) and an administrator classifies corporate clients before applying company withholding rules.

## Decisions

- `invoices` and `invoice_items` are firm-scoped. Entries can be reserved once by a partial unique index over active time-item reservations. Drafts created from the queue default to every selected client's eligible entry; staff may add or remove time items, administrators may add manual items, and draft deletion clears entry links and deletes the draft. An issued invoice is retained.
- Emission takes the exclusive firm-row lock first, then follows the finance lock order through fiscal settings, revenue category and reserved time-entry rows. The same firm-first order protects invoice numbers, which are serialized by year; cancelled numbers remain counted and are never reused. It snapshots case number, work date, minutes, rate, band, billing mode and `mask_rates` on each time item. Each issued invoice has a same-firm, unique foreign-key link to the receivable title created through the #47 finance service, which also writes the title audit event. The sequence is derived and updated in the same transaction, so a rolled-back emission does not consume a number.
- Invoice amounts and tax calculations use integer cents and half-up rounding. Withheld taxes follow the section on #473 below.
- PF clients and Simples Nacional firms have no withholding. Simples has a notice to attach its declaration. Autonomous lawyers receive the RPA warning and no IRPF/INSS calculation. The invoice draft can flag a public-body payer, whose withholding has [rules of its own](#public-bodies-and-companies-of-the-union-479).
- The generic service text is generated at emission from the invoice number and competence month. Time item descriptions are generic; manual descriptions, member-name snapshots and any internal free text are encrypted and included in key rotation. The invoice number, dates, tax amounts, generated description, item amounts and masking snapshots cannot change after emission; time-item client documents render from those immutable snapshots, never from live time entries. Only NFS-e fields or a narrowly checked cancellation may change.
- NFS-e number/date/XML are optional records and never block emission. XML is checked for well-formedness, limited to 1 MB and encrypted in the database; moving it to the Vault remains TODO(#59). Once any NFS-e value has been recorded, changing it is blocked; only an identical resubmission is a no-op with HTTP 200. Autonomous lawyers use the receipt/RPA label instead; IRPF/INSS remains TODO(#50) because the tomador calculates those values.
- Cancellation is allowed only without active settlements. It cancels the linked receivable title by foreign key through the #47 service and logs the invoice id and kind in the same transaction. The cancellation reason is encrypted at rest and rewrapped by `sealed:rotate-keys`; linked title and invoice cancellation use the same ciphertext so the database can verify the relationship without plaintext. Standalone #47 cancellation is blocked for invoice-linked titles. An `AFTER` database trigger releases reservations and reverts billed entries in the cancellation transaction. A transaction-local database exception permits only `status` and `invoice_id` to change on the linked billed entries when the invoice cancellation transaction id matches; it cannot change time, rate snapshots or descriptions, and the exception cannot be reused in a later transaction.
- Staff see case data only after the existing case visibility check. Inaccessible queue entries are aggregated as “Processo restrito”, with a count and amount but no case id. The client-facing print view uses the generic service description, snapshots the four time-item masking cases from ADR 0036 (including band subtotals for masked hourly cases with multiple rates), omits member-name props for masked lines, and never prints member names or internal work notes. A canceled invoice has a visible and printed cancellation watermark and no amount due. Invoice pages and the print view use encrypted Inertia history and `private, no-store`.

### #145 Reimbursable case expenses

- Invoice items may reference a case expense as `despesa`. Draft assembly reserves that expense through `case_expenses.invoice_id`; database guards require an eligible office advance, a same-client case, a receipt and no active reimbursement title. The row lock and firm lock serialize invoice drafting against #44 reimbursement requests. The database rejects duplicate expense items on one invoice and an expense can have only one current invoice reservation. Draft deletion, item removal and invoice cancellation release the reservation; emitted invoices keep the matching #44 expense-title link until that title is settled or canceled.
- Invoice `gross_cents` and all withholding calculations are the fee subtotal only. `expense_cents` is separate and is never included in IRRF, CSLL or ISS calculations. Emission creates the fee receivable under the selected fee category and a second receivable under `reembolso_despesas`, linked to the same client; the invoice's total due is the fee net plus the expense subtotal. The #44 lifecycle hook allocates settlements against the reimbursement title's expense shares. Cancellation cancels both receivables in the same transaction and returns expenses to the unbilled queue.
- An expense invoice line has the generic text “Reembolso de despesas”. The issued service description remains the generic invoice number and competence text required by rule 17. Queue and client-document views replace sealed or inaccessible case data with “Processo restrito”; they do not expose a case id, expense description or supplier. Missing receipts block draft reservation and are rechecked at emission.
- Expense item audit records use only `kind` and item id. The invoice-issued event stores title ids and kinds only. All reservation, item, title and audit changes occur in their caller's transaction.

### #473 Withholding under the rules of 2027

ActaZ does not ship before 2027, so only the new rules are calculated. Amounts stored on issued invoices never change.

| Tax | Rule | Source |
| --- | --- | --- |
| IRRF | 1.5% of the fee | RIR/2018, art. 714; IN RFB 2.356/2026, art. 3 II |
| CSLL | 1% of the fee. PIS and COFINS leave the withholding, so 4.65% becomes 1% | Lei 10.833/2003, arts. 30 and 31, as in LC 214/2025, art. 509; IN RFB 2.356/2026, art. 6 |
| Waiver | IRRF or CSLL of up to R$ 10.00 is not withheld. Each invoice counts alone, without a monthly sum (IN art. 135 §1 I looks at the total paid at once; ActaZ judges per invoice) | IN RFB 2.356/2026, art. 135 §1 |
| Client in Simples Nacional | Company clients opting into Simples Nacional are exempt from withholding both IRRF and CSLL (ISS is untouched). Stored as nullable `contacts.is_simples_nacional` with no silent default | IN RFB 2.356/2026, art. 27 (expanding Lei 10.833/2003, art. 30 §2º, which exempted social contributions only); LC 123/2006, art. 12 |
| ISS | City rate on the service value of the note, only when the firm says that clients withhold it | national layout (`E1289`); LC 116/2003, arts. 7 and 8 II |

- **Sources.** IN RFB 2.356 of 2026-12-15 (DOU 2026-12-16) replaces IN SRF 459/2004 and IN RFB 1.234/2012. It was read in [a copy at LegisWeb](https://www.legisweb.com.br/legislacao/?id=506286) on 2026-12-23. Art. 27 verbatim: *"Não estão obrigadas a efetuar as retenções na fonte do imposto sobre a renda e da CSLL de que tratam os arts. 2º e 5º as pessoas jurídicas optantes pelo Simples Nacional, de que trata o art. 12 da Lei Complementar nº 123, de 14 de dezembro de 2006."*
- **Which date decides each tax.** The **issue date (`issued_on`)** decides CSLL and the Simples Nacional client exemption (the statute looks at the **payment date**, while ActaZ uses the issue date as a safe stand-in; future-dating an invoice or settling it across the `tax_start` boundary can therefore differ). The **competence month (`competence_month`)** decides the ISS base (splitting CBS/IBS out of the fee from `tax_start` onward). National NFS-e issuance checks **both** competence and issue date against `tax_start`.
- **One split & 1–2 cent rounding.** `nfse/fee_rules.rs` splits the fee for the invoice and the note, so both withhold the same ISS. For roughly 6.5%–9.5% of fees (e.g. R$ 123,456.78 at 5% ISS without the 30% reduction: invoice net R$ 114,757.41 vs printed note payable R$ 114,757.40), no integer-cent `vServ` sums with CBS and IBS to the exact fee; `split_fee` picks the largest `vServ` not exceeding the fee (1–2 cents shortfall). The printed DANFSe preserves the exact XML amounts and appends a `"Diferença de arredondamento"` footnote naming the invoice's net amount as the payment amount, and the NFS-e preview shows the same notice.
- **Example.** Lucro presumido, ISS 5% withheld, 30% reduction of CBS and IBS:

| Fee | Client regime | IRRF | CSLL | ISS | The client pays (invoice, note and printed note) |
| --- | --- | --- | --- | --- | --- |
| R$ 1,000.00 | Lucro Presumido / Real | 15.00 | 0.00 (10.00 is waived) | 46.74 | 938.26 |
| R$ 10,000.00 | Lucro Presumido / Real | 150.00 | 100.00 | 467.37 | 9,282.63 |
| R$ 10,000.00 | Simples Nacional (art. 27) | 0.00 | 0.00 | 467.37 | 9,532.63 |

- **Before the start date** (ADR 0086: 2027-03-01) the client still withholds 4.65% (CSLL 1%, COFINS 3%, PIS 0.65%; Lei 10.833/2003, arts. 30 and 31), which ActaZ does not calculate, beside the IRRF of 1.5%, which it does. The STF agreement in ADIs 8.053 and 8.071 (2026-12-21) keeps the regime of 2026 until 2027-02-28, so this covers January and February 2027. The invoice has no amount for these contributions, `contributions_calculated` is false, and the draft, the invoice list, the client page, the PDF, the receivable title, charges, email reminders, the books and the export mark it as "not calculated". ISS is then taken on the whole fee. A person can type the amount, see the next section.
- **ISS settings.** An administrator answers whether clients withhold ISS (`firms.iss_withheld`) and types the rate once (`firms.iss_rate_bps`, up to 5%). Turning `iss_withheld` off has the same effect as a 0% rate, so non-administrators receive HTTP 403 when attempting to toggle it. Before #473 the invoicing and the NFS-e settings each had a rate. The migration keeps a rate that both agree on, or the only one there is. If they differ, or are too high, it stores no rate, lists the old ones in `firms.iss_rate_options`, and the page asks for the right one. Until then no invoice with ISS withheld and no note can be issued.
- **Missing answers.** From `tax_start` onward, an invoice for a private company client whose withheld IRRF or CSLL would change requires `contacts.is_simples_nacional` to be answered; an invoice with ISS withheld also needs the rate, the answer about the 30% reduction, and the CBS and IBS rates of its year. Without any required answer it is not issued, and the draft says which one is missing.
- **Old amounts.** `csrf_cents` stays readable on an invoice, a report or an export that has it. Nothing calculates it any more. `csrf_cumulative_cents` was read by the client page and PDF on `main` to explain the old monthly cumulative threshold and was removed once the per-payment rule replaced the monthly sum. Pre-change historical invoices omit the 2027 `"CSLL retida (1%)"` row and keep `"IN RFB nº 1.234/2012"` in the public-body notice when they were issued until 2026-12-31. IN RFB 2.356/2026 (arts. 146 and 147) ends that rule on that day, so later ones cite the new one.
- **Public bodies** and companies of the Union have rates of their own: [next section](#public-bodies-and-companies-of-the-union-479).

### Public bodies and companies of the Union (#479)

Read on 2026-12-24 in the official gazette of 2026-12-16 ([IN RFB 2.356/2026](https://www.in.gov.br/en/web/dou/-/instrucao-normativa-rfb-n-2.356-de-15-de-dezembro-de-2026-751070394), annex X as the published image). Legal services have no row of their own, so they are in the last one, "Demais serviços": IRRF 4.8%, CSLL 1.0%, sum 5.8%, revenue code **6190**. The 4.8% is 15% of the presumed profit of 32% for services (Lei 9.430/1996, art. 64 §5; Lei 9.249/1995, art. 15 §1 III "a").

| Who pays | IRRF | CSLL | Waiver up to R$ 10.00 | `withholding_rule` | Source |
| --- | --- | --- | --- | --- | --- |
| Union: body, autarchy, foundation | 4.8% | 1% | None: it pays through Siafi | `uniao` | arts. 13 I–III, 14, 135 |
| Public company or mixed-capital company of the Union, or another company that it controls, receives money of the Treasury and must use Siafi | 4.8% | 1% | The two taxes together, for each payment | `estatal_federal` | arts. 13 IV–VI, 14, 135 §1 III |
| State, Federal District, city: body, autarchy, foundation, public consortium | 4.8% | none | None for IRRF | `estado_municipio` | arts. 15, 16, 135 §2 |
| The same, with an agreement with the Union | 4.8% | 1% (code 4397) | CSLL alone; none for IRRF | `estado_municipio_convenio` | arts. 15 to 18, 135 §1 II |
| Company of a state or city | 1.5% | 1% | Each tax alone | none: an ordinary company | arts. 15 §5, 17 §1 II |
| Any of the first four, firm in Simples Nacional | 0 | 0 | – | `escritorio_simples` | arts. 22 XI, 23 |

What the texts say:

- Art. 14: *"a retenção na fonte corresponderá à aplicação, sobre o valor a ser pago, do percentual constante da coluna 4 do Anexo X"*.
- Art. 15: *"Os órgãos da administração pública direta dos estados, do Distrito Federal e dos municípios, inclusive suas autarquias e fundações que instituírem e mantiverem ficam obrigados a efetuar as retenções na fonte do imposto sobre a renda"*; §2: *"independentemente de celebração do convênio"*; §4: the tax belongs to the state or city, as the Supreme Court decided (RE 1.293.453, Tema 1.130).
- Art. 17: only those *"que celebrarem convênios com a União"* withhold CSLL as well; art. 18: *"1% (um por cento) sobre o valor bruto do documento fiscal"*.
- Art. 135: *"é dispensada a retenção na fonte de valor igual ou inferior a R$ 10,00 (dez reais), exceto na hipótese de Darf eletrônico efetuado por meio do Siafi"*.
- Art. 135 §1 III: the waiver for the payers of art. 13 *"deve ser verificada em relação ao valor a ser retido sobre cada pagamento, apurado mediante a aplicação do percentual correspondente à soma das alíquotas"*; §2: it *"não se aplica à retenção na fonte do imposto sobre a renda efetuada por órgãos, autarquias e fundações do Distrito Federal, dos estados e dos municípios"*.

How ActaZ applies them (`services/invoicing/public_body.rs`):

- **Small amounts.** Bodies, autarchies and foundations of the Union pay through Siafi, so ActaZ withholds the 5.8% of any amount (R$ 150.00 gives R$ 7.20 + R$ 1.50). A professional council is a federal autarchy that does not use Siafi and may waive: when the two taxes add up to no more than R$ 10.00, the draft and the note preview ask to confirm with it. A company of the Union keeps the waiver.
- **Professional councils and the OAB.** A council is a federal autarchy (level `1`). The OAB is not part of the administration (STF, Tema 1.054) and withholds like a company. The form says so.
- **Base.** The whole fee, with the CBS and IBS that the note states apart (arts. 14, 16 and 18).
- **Reimbursed expenses** are not in the service note, so nothing is withheld on them. The draft and the note preview say to send the receipts, in the name of the body, with the invoice. A body that asks for one note with everything withholds on the whole amount.
- **From `tax_start` on.** IN RFB 2.356/2026 is in force since 2027-01-01, but ActaZ calculates only invoices issued from the start date. Before it, the invoice keeps the ordinary amounts and the warning, and a person types the real amount.
- **Answers.** `finance_contact_documents` has `federal_state_company` (only with level `0`, because such a company is no public-law body for the note) and `csll_agreement` (only with levels `2` to `4`), beside `public_body_level`. They count only for a CNPJ. They belong to the number and to the level: another number or another level starts without them, and a merge never mixes the answers of two governments. The draft asks for them under "Quem paga"; the note asks the same questions.
- **Missing answers.** The draft box "Órgão público pagador" without a government, or a box that contradicts the client's answer, stops the issue. So does a state or city without the answer about the agreement, when CSLL would pass R$ 10.00. A company that nobody classified is billed as an ordinary one; the draft shows the open question. That includes a "not a public body" from before #479, which did not ask about companies of the Union.
- **Older pages.** The draft sends back the revision of the client's data that it showed. If somebody has saved another number or another answer since then, the answer is refused.
- **Stored rule.** `invoices.withholding_rule` keeps the rule of the issue and is immutable. The client page, the PDF and the note preview print its rates and articles in the place of the warning. When a company of the Union withholds nothing because of the waiver, the client's document says that instead. An invoice of a federal body that was issued with the waiver says that too. For a firm in Simples it has no lines for IRRF and CSLL. `NULL` is an ordinary company, a typed amount or an earlier invoice, and there the warning stays for a public payer.
- **The note** carries the amounts of the invoice. When today's answers would give other amounts, or the client has a CPF by now, the note is refused and says so. A fee of a federal body of up to R$ 10.00 of tax that was issued with the waiver is not refused, because a professional council may waive.
- **ISS** is separate. A firm with fixed ISS has none withheld, and the federal base is still the whole fee.

Fee R$ 10,000.00, ISS not withheld:

| Payer | IRRF | CSLL | Client pays |
| --- | --- | --- | --- |
| Federal body, or a company of the Union | 480.00 | 100.00 | 9,420.00 |
| State or city without the agreement | 480.00 | 0.00 | 9,520.00 |
| State or city with the agreement | 480.00 | 100.00 | 9,420.00 |

At the limit: a company of the Union withholds nothing from R$ 172.49 (8.28 + 1.72 = 10.00) and R$ 10.01 from R$ 172.50. A federal body withholds R$ 10.00 from R$ 172.49. A city withholds R$ 4.80 from R$ 100.00.

### A withheld amount typed by hand (#485)

ActaZ does not calculate every federal withholding. Without a place to type the missing amount, an invoice asks the client for too much and its receivable never closes. A draft therefore has one optional amount, `invoices.typed_withheld_cents`, stored with what it stands for (`typed_withheld_kind`).

| Who pays, who receives | What the amount stands for (`typed_withheld_kind`) | What is still calculated |
|---|---|---|
| Company, invoice issued before the start date | PIS, COFINS and CSLL (`contribuicoes`) | IRRF, ISS |
| Public body or company of the Union, any date | IRRF, CSLL, PIS and COFINS (`orgao_publico`) | ISS. The typed amount **replaces** the IRRF and the CSLL |
| Company or public body, autonomous lawyer | IRPF and INSS (`recibo`) | nothing |
| Individual client, or a firm in Simples Nacional | nothing to type | |

- **Never a calculated tax.** The amount has its own column. An issued invoice that has it stores `contributions_calculated = false`, and `irrf_calculated = false` when it replaces the IRRF. Checks in the database enforce both, so no report can show the replaced taxes as calculated or as zero.
- **The kind never changes in silence.** If the client or the firm changed after the amount was typed, the same cents would stand for other taxes. The draft and the issue then refuse it, and the person checks the amount and saves it again, or erases it. The client page and the PDF of an issued invoice take their words from the stored kind, so an old receipt keeps its meaning after an autonomous lawyer opens a firm.
- **Empty and zero.** `NULL` means that nobody typed an amount, and everything says "not calculated" as before. Zero is an answer: the client withholds nothing.
- **No calculation.** The field has no example or default, and ActaZ never calculates or fills in the amount. The hint of the company's field says which rates the client still withholds, the 4.65% of January and February 2027 beside the IRRF.
- **Limits.** The amount is in reais and is not negative. Together with the other withheld taxes it is lower than the fee, because withholding never takes the whole fee; reimbursements do not count. This is checked when it is typed and again when the invoice is issued, because the items may have changed. The database checks it on issued invoices.
- **Start date.** The amount of an ordinary company is refused on an invoice dated from the start date on, because ActaZ calculates from then. It is never dropped in silence: a person erases it, or issues the invoice for earlier services with an earlier date.
- **Not saved.** While the text of the field differs from the saved amount, the page does not issue the invoice and says so at the field.
- **After issuing** it is immutable, like the other amounts. A wrong amount is corrected by cancelling the invoice and issuing another. `activity_log` has who typed it, with the previous and the new amount and kind (`finance.invoice.withholding_typed`).
- **Where it counts.** Net amount, receivable, client page, PDF, invoice list, books and exports use it and say that it was typed. The CSV of the list leaves it empty for a draft, whose net amount does not have it yet. Charges and reminders ask for the receivable, which is already less it, and lose the "not calculated" note.
- **Taxes module.** It is part of the revenue but not a credit (ADR [0072](0072-taxes.md)).
- **NFS-e.** An invoice with a typed amount, zero included, cannot become a note in ActaZ (ADR [0086](0086-nfse-issuance.md)). The field says so before anybody types. The note is issued at the portal and recorded by hand.

Example: fee R$ 10,000.00, company outside Simples, issued on 2027-01-20, ISS not withheld. IRRF R$ 150.00 is calculated and R$ 465.00 is typed. The client pays R$ 9,385.00.

Base of IRRF and CSLL: the whole fee, with the CBS and IBS that the note states apart. IN RFB 2.356/2026 takes the IRRF on the amounts paid or credited (art. 3) and the CSLL on the gross value of the note (art. 6), and nothing takes the two taxes out. Fee R$ 10,000.00 from March 2027: a company withholds 150.00 + 100.00, a federal body 480.00 + 100.00.

Open legal question (`TODO(legal)` in `fee_rules.rs`):

1. **Base of ISS.** The Constitution (arts. 156-A §1 IX and 195 §17) takes CBS and IBS out of the base of other taxes but does not name ISS, and a city may want them inside it. ActaZ follows the national layout.

### Nothing billable disappears (#519)

The queue has only what can go on an invoice now: approved time and expenses of a contact of type `client`. Until #519 the hours of a contact who was still a lead were left out without a word. Now everything that is approved and waits for something else is in a list of its own, "Falta algo para faturar" (`services/invoicing/blocked.rs`), with the way to solve it:

| What is missing (`missing`) | How it is solved |
| --- | --- |
| `contato_lead`: the contact of the case is a lead | "Tornar cliente", for who may edit contacts and move a deal to "Ganho"; the others read whom to ask |
| `sem_contato`: the case has no client | the registration of the case |
| `sem_comprovante`: the expense has no receipt | the expenses of the case |
| `sem_cobranca`, `cobranca_diferente`: an agreed fee has no plan, or its instalments do not add up ([ADR 0099](0099-agreed-fees-and-the-client-invoice.md)) | the fees of the case |

- **A lead is not billed.** An invoice, a receivable and a note need the data of a client, so the contact becomes one first. A person confirms it, it is logged as `contact.converted`, and nothing is sent.
- **The conflict check of "Ganho" applies** (ADR [0025](0025-crm-conflict-check.md)). Under the lock of the firm, every open opportunity of the lead is screened, and one match that nobody cleared, or a check that did not finish, refuses the conversion with the message of the funnel. A lead with no open opportunity is refused too and sent to create one, because the opposing parties and the clearance live there.
- **One total.** The page of the billing of cases sums the queues and this list, with the same rule for hours and expenses.
- **Restricted cases** are only counted and summed, as in the queue.

### Dates, state and pages of the list (#519)

- **Due date.** An invoice cannot be due before its issue date, and both must be real days. The check is in the service. Older invoices that break it stay as they are.
- **State.** An issued invoice shows the state of its receivables: `aberta`, `parcial`, `vencida` or `paga`, and what is still to be received. It is read from the titles each time and never stored, so an undone payment shows at once. An invoice with a reimbursement has two receivables and is paid when both are. A late one wins over a partly paid one.
- **Pages and filters.** 25 invoices a page, drafts first. The search takes the name of the client, without accents, or the number of the invoice. The CSV has every invoice of the filters, whatever the page.

## Consequences

- Monthly fees and the instalments of fixed fees are in the queue since #519 ([ADR 0099](0099-agreed-fees-and-the-client-invoice.md)). Milestones that are not dates remain outside it (TODO(#42)). Reimbursable expense reservations and title creation are implemented by #145 and use the invoice draft lifecycle described above.
- NFS-e is recorded after emission and missing data warns without blocking. Autonomous lawyers see the receipt/RPA label and no automatic IRPF/INSS calculation.
- The finance receivable is the invoice's net amount and links to the client contact. The existing title service remains the source of truth for settlement and cancellation status.
- Full invoice editing, external tax authority integration and automatic RPA tax calculations remain out of scope.
