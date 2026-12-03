# STF publications through a private aggregator: contract requirements (#104, H6)

Status: requirements recorded; **no aggregator is integrated**. STF publications are still entered by hand (spike
0092: the STF is outside the DJEN and its `/processos` portal must not be scraped).

## Decision (#81 round 2, H6)

Using a licensed private aggregator for STF publications is lawful under LGPD Art. 7º, VI ("para o exercício regular
de direitos em processo judicial, administrativo ou arbitral"), provided the aggregator is bound by a sub-processor
contract. LGPD text: planalto.gov.br, compiled Lei 13.709/2018, checked 2026-12-03:

- Art. 39: "O operador deverá realizar o tratamento segundo as instruções fornecidas pelo controlador […]".
- Art. 46: "Os agentes de tratamento devem adotar medidas de segurança, técnicas e administrativas aptas a proteger os
  dados pessoais […]".

## Required before any integration

The contract with the aggregator must contain all five clauses. An integration PR must link the signed contract's
record (not the contract itself) and tick each line.

| # | Clause | Why |
| --- | --- | --- |
| 1 | The aggregator is a **sub-processor**, with a data processing agreement under LGPD Art. 39 (acts only on ActaZ's documented instructions). | ActaZ is the firms' processor; the aggregator processes on its behalf. |
| 2 | An express declaration that the data has a **lawful origin**: no breach of the STF's terms of use, no unauthorised access. | ActaZ must not receive data obtained by scraping it may not do itself. |
| 3 | A **ban on reusing** the case numbers ActaZ queries: no profiling, no resale or sharing with third parties. | The list of case numbers reveals the firms' client portfolio. |
| 4 | **Incident notification within 24–48 hours**, and deletion or return of all data when the contract ends. | LGPD Arts. 46 and 48; ActaZ must be able to warn the firms in time. |
| 5 | ActaZ's own contract with each firm **authorises the subcontracting** (names the aggregator category and its purpose). | The firm, as controller, must know and allow the sub-processor. |

## Data sent to the aggregator

At most the case number (CNJ) and the names of the constituted lawyers (RISTF art. 82 §2º: any one lawyer's name in
the publication is enough for the deadline to run). Never case titles, parties, notes or other case text.

## Open

- The draft contract with the chosen aggregator is checked against the five clauses before signing.
- H7 (manual STF texts under LGPD Art. 7º, VI / Art. 11, II, "d") belongs in the firm's record of processing (ROPA),
  maintained outside this document.
