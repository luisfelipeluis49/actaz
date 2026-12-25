# First NFS-e test in São Paulo

For the owner of ActaZ and one law firm. The reasons and sources are in [ADR 0086](adr/0086-nfse-issuance.md).

The city's **test method only checks the data**. It answers "valid" or gives error codes. It creates no note and returns no ISS amount. It runs on the city's real address, so the firm **and the owner of ActaZ** must agree in writing before the first request. ActaZ does not check this by itself.

## Who and what

- **When:** from 2027-03-01. ActaZ refuses a service or a note before the start of the new taxes.
- **Firm:** in São Paulo, outside Simples Nacional. Best are two firms: one that pays ISS on its fees and one with fixed ISS (sociedade de profissionais).
- **People:** an administrator of the firm, its accountant, and the owner of ActaZ. The firm works in its own ActaZ account. Never send the certificate or its password to anybody.
- **Certificate:** the firm's e-CNPJ **A1** (`.pfx` or `.p12`), valid, with the CNPJ of the settings.
- **Authorisation:** the firm already issues NFS-e on the city's portal with this registration (CCM). Otherwise the city refuses the test (1207).

## Settings (Financeiro > Contabilidade > Configurações fiscais, administrator)

1. In "Configuração de ISS": the firm's ISS rate (2% to 5%), or "O escritório possui ISS fixo".
2. In "Emissão eletrônica de NFS-e": CNPJ, Inscrição Municipal (CCM), city code `3550308`, "Não optante", the service code of the firm's registration (03379 for most partnerships with fixed ISS), NBS code, "Tributado em São Paulo", and a series that no other system uses.
3. "Regime especial municipal": "Soc. de Profissionais (ISS fixo)" only for such a firm.
4. "IBS e CBS dos honorários": the 30% reduction only if the firm meets the five requirements.
5. "Ambiente de envio": **Homologação (testes)**. Then tick "Habilitar emissão eletrônica" and add the certificate.

## Invoice

Use a real invoice of the current month, already issued in ActaZ, for one client with a CNPJ in São Paulo, without withheld ISS and without an amount typed by hand. A fee of R$ 1.000,00 makes the comparison easy. Later repeat with a person (CPF), with withheld IRRF and CSLL, and, from April 2027, with an invoice of the month before (February is before the start of the new taxes).

## Steps

1. Open "Prévia e emissão de NFS-e". It must say that the test creates no note. The accountant reads every line, also the warning that the city may calculate another ISS.
2. For an invoice of an earlier month, type the real day of the service. After the 10th day the preview shows the last day of the term and the fine.
3. Press "Confirmar validação em teste". Write down the result, the code and the text.
4. **Fixed ISS:** the first test sends the rate 0,00. If the city answers 225, open the preview again, choose 0,05 and test once more. The settings then show which form was accepted, and when. Another CNPJ, registration or service code needs a new test. If the answer is valid with alert **208**, the city used its own rate: ActaZ keeps no form, so stop and record the text.
5. If the answer is "Transmissão incerta", or it names a note, stop. Look for the note on the city's portal before anything else.

## What to compare

| Field | In the test | On the first real note |
| --- | --- | --- |
| Client, address, description, service code, NBS | preview against the invoice | note against the preview |
| Date of the RPS | the day of the service | the same day |
| Total | the agreed fee | the same fee (`ValorFinalCobrado`) |
| Withheld IRRF and CSLL | the amounts of the invoice; is CSLL 0 accepted (644)? | the same amounts |
| CBS and IBS | ActaZ's estimate | the city's amounts |
| Rate for fixed ISS | 0,00 or 0,05 accepted | ISS **zero** |
| ISS | not returned | one of the three amounts below |

**The three possible ISS amounts** for a fee of R$ 1.000,00 with everything included, a rate of 5% and the 30% reduction:

| The city applies 5% to | Calculation | ISS |
| --- | --- | --- |
| the price without CBS and IBS (as ActaZ does) | 934,73 x 5% | **46,74** |
| the whole fee (the city's manual for 2026) | 1.000,00 x 5% | **50,00** |
| the fee plus CBS and IBS (7,35%) | 1.073,50 x 5% | **53,68** |

If the note has another ISS than ActaZ, the invoice shows both. The note is valid. The accountant decides what to pay and whether to contest.

## What only the city can tell us

- **Answered by the test:** the technical format (SOAP version, name of the test operation, layout 2). Probably also the rate for fixed ISS and `ValorCSLL` with zero, but the city does not say that the test applies every rule of the real service.
- **Answered only by real use:** the reply to an RPS that does not exist (ActaZ expects code 1106; with any other reply it stops before sending), the ISS that the city calculates, whether it sets a fixed ISS to zero, whether it accepts a note after the 10th day, and whether the series comes back as sent.
- **Codes still unclear:** 215, 216, 217, 218, 338, 372, 373 and 1110. ActaZ treats them as "uncertain" and never sends again by itself. Keep the text of each one.

Put the results in [#459](https://github.com/luisfelipeluis49/actaz/issues/459): date, code, and what was different. The repository is public, so no names, CNPJ, CPF, XML or screenshots.

## How to switch it off

An administrator clears "Habilitar emissão eletrônica de NFS-e neste escritório" and saves. Nothing more is sent. "Revogar e apagar" deletes the certificate. The invoices stay as they are, and the firm continues on the city's portal.

## Before `NFSE_PRODUCTION_RELEASED` may change

The constant opens real notes for **every** firm, so it changes alone, in its own reviewed pull request, when all of this is true:

1. A firm with a normal ISS rate and a firm with fixed ISS each have an accepted test, with this version of ActaZ.
2. Every refusal and every unclear code of the tests is explained and corrected.
3. The city answered in writing about the ISS base and the reply to an unknown RPS, or the owner and the accountant accept to see both on the first real note.
4. The start date of the new taxes is confirmed, and the rates of the year are in the table.
5. The open points of #459 are done, or the owner accepted each one in writing. This includes the test of the national system, because the constant opens that one too.
6. The owner approves.

Then **one** firm sends **one** real note, for an invoice that needs a note anyway. The accountant compares it with the table above and on the portal. The other firms stay in Homologação until that is done.
