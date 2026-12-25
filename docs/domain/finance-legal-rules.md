# Finance legal rules (M3, Gemini round answered 2026-12-04)

These are Gemini's answers to the M3 round in #81. They're implemented as given (AGENTS.md §6). The orchestrator checked the citations on 2026-12-04:
- **Checked against official texts (planalto.gov.br):** EOAB arts. 21 p.ú., 22 §4º, 22 §9º (added by Lei 15.472/2026, which exists), 25 and 25-A; CC arts. 406 §1º, 412 and 677.
- **Checked against the official PDF of the CED:** CED arts. 12, 21, 35, 36, 48, 52, 53 and 54.
- **Checked by hand:** every date example's weekday and holidays.

Corrections are marked **[corrected]**. STJ case numbers Gemini cited (REsp 1.632.766/SP, REsp 1.541.031/RJ, AgInt REsp 1.482.075/SP, EDcl AgInt AREsp 1.325.636/SP) are **not verified**: don't cite them in code, tests or docs; cite the statutes only.

Kinds: **BLOCK** = the server refuses; **WARN** = a visible warning, needs confirmation where stated; **RECORD** = stored and audited.

## A. Case-linked fees (#42)
1. **Ownership of sucumbência.** Autonomous lawyer: 100% to the lawyer. Partner of a firm: 100% to the firm. Employed lawyer of a firm, or associate: requires a recorded split agreement. If none exists, BLOCK automatic distribution and keep the amount in a "Sucumbência pendente de rateio" holding balance; never presume 100% to the firm. Basis: EOAB arts. 21 p.ú. and 23; CPC art. 85 §§14–15; Provimento CFOAB 169/2015 (associates).
   - Example: R$ 20.000,00 with a 70/30 agreement → R$ 14.000,00 to the firm and R$ 6.000,00 owed to the employee.
2. **Direct payment of contractual fees** from the levantamento/precatório/RPV. It's only possible while the firm still represents the client and BEFORE the mandado de levantamento or precatório is issued. Moving the request to "ready to file" is BLOCKED without the signed written fee contract attached and the date it was filed in the case recorded. If the mandate ended, WARN that a separate action is needed. Basis: EOAB art. 22 §4º ("por dedução da quantia a ser recebida pelo constituinte").
3. **Retention of fees from client money.** Deducting fees from money received for the client is BLOCKED unless the contract authorizes it OR the client signed a special authorization **[corrected: CED art. 48 §2º allows either]**, AND an itemized accounting statement is generated at the same time. Basis: CED arts. 12 and 48 §2º; EOAB art. 34 XX–XXI; CC art. 368.
4. **Reciprocal sucumbência.** Netting is BLOCKED. Record two independent items: a receivable from the opposing party, and an informational obligation of the client. Basis: CPC art. 85 §14; EOAB art. 22 §9º (alimentary nature, Lei 15.472/2026).
   - Example: R$ 12.000,00 to us and R$ 8.000,00 owed by the client → never record a net R$ 4.000,00.
5. **Recognition in 3 stages** (RECORD): final judgment or approved settlement → `previsao_condicional`, which isn't receivable and has no tax effect; levantamento/RPV/precatório issued or final liquidation → `a_receber`; money credited → `receita_realizada`, which triggers cash-basis tax and splits. Basis: CC art. 125; EOAB art. 22 §3º.

## B. Client money and accounts (#51, client funds issue)
6. **Client money** is always booked to a segregated liability ("Valores de terceiros a repassar"), never as revenue. Recommend a separate transit bank account during onboarding. WARN 2 business days after the credit clears if it hasn't been passed on; send a CRITICAL warning after 5 business days. Basis: EOAB art. 34 XX–XXI.
   - Example: cleared Mon 10/05/2027 → warning Wed 12/05/2027 → critical Mon 17/05/2027.
7. **Accounting statement** (prestação de contas). It's required when the money is passed on (BLOCK closing without it), and must include: gross amount and origin; credit date; contractual fees retained (with the authorizing clause); reimbursed expenses (with receipts); tax withheld; net amount passed on; date and proof of transfer. Keep it for at least 5 years. Basis: CED art. 12; EOAB arts. 25-A and 34 XXI.
8. **Personal vs firm money.** For a firm, including a sociedade unipessoal: BLOCK personal expenses in the firm's books; money paid to the owner is only `pro_labore`, `distribuicao_lucros`, `adiantamento_distribuicao_lucros` or a reimbursement of a proven firm expense. For an autonomous lawyer (PF): personal expenses are allowed in a management-only view, BLOCKED from the Livro-Caixa/Carnê-Leão report, with a WARN that only expenses indispensable to the practice are deductible. Basis: EOAB art. 15; CC arts. 49-A and 50; RIR/2018 (Decreto 9.580/2018) art. 68.

## C. Expenses (#44)
9. **Advanced costs.** Reimbursement is allowed even when the contract is silent (CED art. 48 §3º: costs are presumed the client's). BLOCK any expense line on a reimbursement invoice that has no receipt attached. If the contract is silent: IPCA correction from the payment date, and interest (taxa legal) only from the reimbursement invoice's due date. Basis: CC arts. 676, 677, 389 p.ú. and 406 (Lei 14.905/2024).
10. **Costs reimbursed by the opposing party.** Every expense has a funding state: `paga_pelo_cliente` | `adiantada_escritorio_ja_reembolsada` | `adiantada_escritorio_pendente`.
    - If it's one of the first two states, the reimbursement is client money (liability).
    - If it's pending, it settles the firm's receivable and automatically closes the client's charge for the same expense, so the client is never charged twice.

    Basis: CPC arts. 82 §2º and 84; EOAB art. 34 XX.

## D. Timesheets (#43)
11. The client report always shows the activities, total hours and total amount. Hourly rates per person may be hidden for fixed, monthly or blended contracts. When the contract has different rates by seniority, WARN and recommend subtotals per rate band. Basis: CED art. 48 §1º; CC art. 422.
12. The CDC does NOT apply to fee contracts (EOAB, CED and CC govern them), but the moderate defaults below apply.

## E. Collection (#48, #46)
13. **Late fee (multa).**
    - Contract silent: 0%.
    - Contract sets one: suggest 2%; up to 10% is allowed freely; WARN from 10,01% to 20% (CC art. 413 reduction risk).
    - BLOCK above 100% (CC art. 412). Also WARN above 20%, the same as the 10–20% band.
14. **Contract silent on charges:** IPCA correction from the due date, plus taxa legal interest (the monthly Bacen series, Selic − IPCA, 0 when negative), as simple interest on the corrected amount. Basis: CC arts. 389 p.ú. and 406 §§1º–3º (Lei 14.905/2024); Res. CMN 5.171/2024.
    - Example: R$ 10.000,00, IPCA 1,20%, taxa legal sum 1,80% → R$ 10.120,00 + R$ 182,16 = R$ 10.302,16.
15. **Allowed collection acts.**
    - BLOCK duplicatas and any mercantile title; BLOCK protesting an invoice or contract; BLOCK negative-credit bureaus (SPC/Serasa).
    - Boleto, PIX and credit card are allowed, with the boleto's no-protest / no-negativação instruction fixed.
    - A cheque or promissory note may be protested only after a recorded failed amicable attempt.
    - Before judicial collection, WARN that the mandate must be renounced first.

    Basis: CED arts. 52, 53 and 54.
16. **Automatic reminders.**
    - At most 5, e.g. D-2, D+3, D+7, D+15, D+30.
    - BLOCK sending outside Mon–Fri 08:00–18:00 in the client's time zone, and on national holidays. A send that falls outside the window moves to the next allowed slot (orchestrator decision).
    - Sent only to the client's authorized contact, by e-mail and/or WhatsApp.
    - BLOCK case facts, opposing parties and case numbers in the content.
    - After D+30, stop and create an internal task for the responsible lawyer.

    Basis: CED arts. 2º p.ú. II, 35–37 and 52; CC art. 187.
17. **Text that third parties see** (boleto instructions, PIX description, e-mail subject, NFS-e description) uses generic text only: "Honorários advocatícios — Contrato nº X / Fatura nº Y — Ref. MM/AAAA".
    - BLOCK sealed case numbers, opposing parties and the case subject.
    - WARN on free text.

    Basis: EOAB art. 7º II; CED arts. 35–37; CPC art. 189; LGPD art. 6º III.

## F. Tax documents (#45, #46)
18. **NFS-e.** Never BLOCK a charge for a missing NFS-e. WARN about the municipal obligation (sociedades uniprofissionais with ISS fixo included), and RECORD the NFS-e number/XML linked to the invoice. An autonomous lawyer issues a receipt/RPA. Basis: LC 116/2003 item 17.14; DL 406/1968 art. 9º §§1º and 3º; LC 214/2025.
19. **Withholding when the client is a company.** **[corrected 2026-12-23, #473]**
    - Firm on Lucro Presumido or Real:
      - IRRF 1,5% (waived when ≤ R$ 10,00);
      - CSLL 1% (waived when ≤ R$ 10,00, each payment alone). PIS and COFINS leave the withholding with the rules of 2027. Until 2027-02-28 (STF, ADIs 8.053 and 8.071) the client still withholds 4,65% (CSLL 1%, COFINS 3%, PIS 0,65%; Lei 10.833/2003, arts. 30 and 31), beside the IRRF. For invoices from before those rules start, ActaZ calculates none of the three and says so. **[2026-12-24, #485]** A person can type the withheld amount on the draft; ActaZ never suggests one. BLOCK an amount that leaves nothing of the fee, or that was typed when the client was of another kind, until a person confirms or erases it;
      - Client company in Simples Nacional: exempt from withholding both IRRF and CSLL (IN RFB 2.356/2026, art. 27; expanding Lei 10.833/2003, art. 30 §2º); ISS is untouched. From the start date onward, emission is BLOCKED when the client's Simples Nacional status is unanswered and would change withholding;
      - ISS not retained by default (configurable, never for ISS fixo), at the city's rate on the service value of the note.
    - Firm on Simples Nacional: no IRRF or CSLL, plus a notice to attach the Simples declaration.
    - Autonomous lawyer: IRPF table plus INSS 11% (capped at the ceiling), and an RPA. ActaZ calculates neither; a person can type what a company client withholds.
    - Public body or company of the Union as payer (IN RFB 2.356/2026, arts. 13 to 18 and 135): **[2026-12-25, #479]**
      - federal body, autarchy or foundation: IRRF 4,8% + CSLL 1% on any amount, because it pays through Siafi (art. 135). A professional council is one, does not use Siafi and may waive up to R$ 10,00: WARN to confirm with it. The OAB is not part of the administration and withholds like a company (STF, Tema 1.054);
      - public company or mixed-capital company of the Union, or another company that it controls and that must use Siafi: the same rates, waived when the sum is ≤ R$ 10,00;
      - state, Federal District or city: IRRF 4,8% without a waiver; CSLL 1% only with an agreement with the Union, waived when ≤ R$ 10,00;
      - company of a state or city: an ordinary company;
      - firm on Simples Nacional: nothing;
      - BLOCK the issue while the answer that decides the amount is missing. Reimbursed expenses are outside the service note, so nothing is withheld on them: WARN to send the receipts, in the name of the body, with the invoice; a body that asks for one note with everything withholds on the whole amount. Before the start date: WARN to check, as before;
      - a typed amount (IRRF, CSLL, PIS and COFINS together) replaces the calculated IRRF and CSLL.
    - Examples without retained ISS: R$ 10.000,00 → net R$ 9.750,00; R$ 1.000,00 → R$ 985,00; R$ 500,00 → R$ 500,00. Paid by a federal body: R$ 10.000,00 → R$ 9.420,00; by a city without the agreement: R$ 9.520,00.
    - Sources, start date and open questions: ADR [0039](../adr/0039-consolidated-invoicing.md) and [0086](../adr/0086-nfse-issuance.md).

## G. Books and record keeping (#50, #51)
20. **Firms** (including sociedades unipessoais): export data for regular bookkeeping. That means the livro-caixa, receipts and expenses on both a cash and an accrual basis, the client/third-party subledger, a withholding report, and an export for the accountant. **Autonomous lawyer:** a monthly Livro-Caixa for the Carnê-Leão. CC art. 1.179 doesn't literally apply to sociedades simples, but bookkeeping is required in tax practice.
21. **Default revenue recognition for tax:** **[corrected 2026-12-23, #473]**
    - Simples: accrual basis (`competência`) from 2027 onward (Resoluções CGSN 190/2026 and 196/2026 ended the cash-basis option for the Simples Nacional; the taxes module warns when `caixa` is still set, see [ADR 0072](../adr/0072-taxes.md)).
    - Lucro Presumido: cash basis for IRPJ/CSLL (configurable), with accrual for CBS/IBS (LC 214/2025, art. 10) and the management P&L.
    - Autonomous lawyer: cash basis, locked (BLOCK changing it).
22. **Keeping documents.** BLOCK deleting financial and tax documents until 5 years counted from 1 January of the following year (CTN arts. 173 I, 174 and 195 p.ú.; CC art. 1.194), or longer while a tax proceeding is open.
    - Example: issued 15/04/2027 → kept through 31/12/2032.
23. **LGPD.**
    - Invoices, receipts, accounting statements and payment proofs: keep through the later of (1 January after the last invoice, payment, settlement or statement, plus 5 years) and (5 years after the contract or mandate ends). Basis: LGPD arts. 7º II and VI and 16 I.
    - Bank details and PIX keys kept only for future transfers: delete them when the final settlement is made.

## H. CRM carry-over (#113 follow-up)
24. After a former client is anonymized, keep a minimal conflict record **indefinitely, while the firm exists**: hashes of the client's name or document, hashes of the opposing party, a generic area, and the years of the engagement. Use it only for conflict screening. Basis: CED arts. 19–21 and 35–36 (permanent secrecy); LGPD arts. 7º II and 16 I.
