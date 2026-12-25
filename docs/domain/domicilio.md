# Domicílio Judicial Eletrônico for client companies

- **Issue:** #82, from the #81 round-2 legal review (J1–J6). Decisions are Gemini's answers in #81, implemented as
  given (owner rule); where a date differs from Gemini's example, the derivation is in the tests.
- **Architecture:** [ADR 0020](../adr/0020-domicilio-integration.md). Processing activity: [ropa.md](ropa.md) row 13.
  Periods: [retention.md](retention.md).
- **Code:** `src/models/domicilio.rs`, `src/services/domicilio/` (`mod.rs` parser and trait, `client.rs` the real API,
  `fake.rs`, `sync.rs` the listing, `evaluation.rs` J4/J5, `counting.rs` court, term and kind of count, `outcomes.rs` deadlines and alerts, `opening.rs` J3,
  `keys.rs` key rotation), `src/jobs/sync_domicilio.rs`, `src/http/handlers/law/domicilio/`,
  `resources/js/pages/Erp/Law/Domicilio/`, migration `2026_12_04_000400`.
- **Tests:** `tests/domicilio.rs` (HTTP flows, firm isolation, sealed cases, hand-derived dates, the append-only log,
  retention); unit tests in `src/services/domicilio/` and `src/support/br_documents.rs`.
- **Screens:** Jurídico > Domicílio Eletrônico (`/erp/juridico/domicilio`), one page per client company, one page per
  communication.

## 1. What it is

Companies (except micro and small ones) must keep a registration in the CNJ's Domicílio Judicial Eletrônico, where
courts send them citations and intimations (CPC Art. 246 §1º; Res. CNJ 455/2022). A firm that represents a company
can follow its Domicílio through the API, with credentials the company generates and the CPFs of the lawyers the
company registers as its representatives.

Opening a communication's content **registers ciência in the company's name** and starts the term (Res. 455 Art. 20
caput). So ActaZ splits the two:

- a scheduled **listing** reads metadata only and never opens anything (J2);
- **"Abrir teor"** is a deliberate act of one lawyer, behind a blocking confirmation, and logged forever (J3).

## 2. Legal basis

CPC (Lei 13.105/2015), https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm:

- **Art. 105:** "A procuração geral para o foro […] habilita o advogado a praticar todos os atos do processo, exceto
  receber citação, […] que devem constar de cláusula específica." Hence checklist item 2.
- **Art. 231 V:** "o dia útil seguinte à consulta ao teor da citação ou da intimação ou ao término do prazo para que a
  consulta se dê, quando a citação ou a intimação for eletrônica;"
- **Art. 231 IX:** "o quinto dia útil seguinte à confirmação, na forma prevista na mensagem de citação, do
  recebimento da citação realizada por meio eletrônico."
- **Art. 246 §1º-A:** "A ausência de confirmação, em até 3 (três) dias úteis, contados do recebimento da citação
  eletrônica, implicará a realização da citação: I - pelo correio; II - por oficial de justiça; III - […]; IV - por
  edital."
- **Art. 246 §1º-B:** "Na primeira oportunidade de falar nos autos, o réu citado nas formas previstas nos incisos I,
  II, III e IV do § 1º-A deste artigo deverá apresentar justa causa para a ausência de confirmação do recebimento da
  citação enviada eletronicamente."
- **Art. 246 §1º-C:** "Considera-se ato atentatório à dignidade da justiça, passível de multa de até 5% (cinco por
  cento) do valor da causa, deixar de confirmar no prazo legal, sem justa causa, o recebimento da citação recebida
  por meio eletrônico."

Res. CNJ 455/2022 (as amended by Res. 569/2024):

- **Art. 20 caput:** the communication is perfected "no momento em que o destinatário, por meio do Portal de
  Serviços, ou por integração automatizada via consumo de API, obtiver acesso ao conteúdo da comunicação."
- **§1º:** "Quando a consulta ocorrer em dia não útil, a comunicação processual será considerada realizada no
  primeiro dia útil subsequente."
- **§3º:** for citations, "não havendo aperfeiçoamento em até 3 (três) dias úteis, contados da data do envio da
  comunicação processual ao Domicílio Judicial Eletrônico, o sistema gerará automaticamente a informação da ausência
  de citação para os fins previstos no § 1o-A do art. 246 do CPC/2015."
- **§3º-A:** "No caso das pessoas jurídicas de direito público, não havendo consulta no prazo de até 10 (dez) dias
  corridos, contados do envio da citação ao Domicílio Judicial Eletrônico, o ente será considerado automaticamente
  citado na data do término desse prazo, não se aplicando o disposto no art. 219 do CPC a esse período."
- **§3º-B:** after a consultation within those periods, "o prazo para resposta começa a correr no quinto dia útil
  seguinte à confirmação, na forma do art. 231, IX, do CPC."
- **§4º:** other cases requiring personal intimation: "não havendo aperfeiçoamento em até 10 (dez) dias corridos a
  partir da data do envio […], esta será considerada automaticamente realizada na data do término desse prazo, nos
  termos do art. 5º, § 3º, da Lei nº 11.419/2006".
- **Art. 22:** communications stay available in the Domicílio for 24 months.

LGPD (Lei 13.709/2018) Art. 7º V (contract with the client company) and VI (regular exercise of rights in court):
quoted in [ropa.md](ropa.md).

## 3. J1: the client company and its checklist

A client company is a CRM contact with a CNPJ (mod-11 check digits verified), a razão social and a **legal nature**:
`private` (pessoa jurídica de direito privado, including empresas públicas and sociedades de economia mista) or
`public` (direito público). J4 and J5 depend on it.

Three items, all required, each recorded with its date, a document reference and who recorded it (the authorization
also with who signed it):

1. the company generated the API credentials and registered the lawyers' CPFs as representatives;
2. an authorization term or power of attorney with express powers to receive citations and take ciência (CPC
   Art. 105);
3. the DPA clause authorizing ActaZ as processor.

Without all three (or after the contract's end) the company is never listed and nothing can be opened. Clearing an
item turns monitoring off. Every change is logged (`domicilio.admin.checklist_updated`).

**Representatives** are firm members with the CPF the company registered for them (CPF check digits verified). The CPF
is stored encrypted and shown only as `***.***.***-NN`; it goes in the API's `On-behalf-Of` header. Removing a member
from the firm deletes their representative rows.

## 4. J6: credentials

The company's `client_id`/`client_secret` are stored encrypted (APP_KEY), one row per company. There is **no reveal**:
after saving, the page shows only that they exist, when they changed and the last connection test. The operations are
set/replace (rotation), test ("Testar conexão": `GET /api/v1/eu`, storing the tenant id) and revoke, which is a hard
delete and turns monitoring off. Setting a contract end date deletes them at once. Every operation is logged without
values (`domicilio.admin.credentials_set`, `credentials_rotated`, `credentials_revoked`, `connection_tested`,
`contract_ended`). `sealed:rotate-keys` re-encrypts them, the CPFs, process numbers and opened content.

## 5. J2: the listing

`SyncDomicilio` (`domicilio.sync`, 10:00 and 16:00 UTC, one runner) does nothing unless `DOMICILIO_SYNC_ENABLED=true`.
It lists only companies with monitoring on (off by default; turning it on needs the checklist, credentials and an
active representative).

- Windows of at most 7 days (the API's limit), from the watermark minus 14 days (so status changes during the 10-day
  periods are seen) and at most 60 days back.
- Its own rate limiter, like DJEN's, honouring `429` and the remaining-requests header.
- Each item is parsed by a **whitelist**: id, process number (encrypted, with the CNJ blind index used to link the
  case), court and unit, type, intimation kind, personal flag, secrecy flag, term, sending date, ciência due date,
  status and ciência date. **Links, parties and the raw JSON are never stored.**
- Dates: the portal sends instants such as `2027-03-08T00:00:00Z`. The court-local date (the court's zone from the
  #103 G1 resolver) and the literal date are compared and the **earlier** one is kept, so a UTC midnight never moves a
  sending date one day later.
- The job never calls the opening endpoint (tested).

## 6. J3: "Abrir teor"

Requires `law.domicilio.open`, a visible linked case (the deadline is created at once), the user being a registered
representative of the company, credentials and the complete checklist. The page shows a blocking modal dialog with
exactly:

> Atenção: ao abrir o conteúdo desta [citação/intimação], será registrada ciência oficial no Domicílio Judicial
> Eletrônico em nome de [Razão Social / CNPJ] usando seu CPF, iniciando o prazo processual. Confirma?

Then, in order:

1. the communication is claimed atomically (a double click or two lawyers never send two requests);
2. `PUT /api/v1/processos/{numeroProcesso}/comunicacoes/{numeroComunicacao}` with the lawyer's CPF;
3. the **opening log** is written: user, CPF (encrypted), client CNPJ, communication id, act type, UTC instant,
   court-local instant and zone (`models::court::time_zone_for`), the court-local date, HTTP status, result and the
   confirmation text shown. `domicilio_openings` is append-only (trigger); failed attempts are logged too. When the
   member is removed, their user id and CPF are cleared and a pseudonym kept ([retention.md](retention.md) §4, #81 I11);
4. the document links are stored encrypted and shown to users who can see the case;
5. the deadline is created through the normal path (section 7).

HTTP 422 means ciência had already been taken (in the portal): logged as `already_opened`; the date comes from the
listing's `dataCiente`, re-listed if needed, else the sending date (the earliest possible).

## 7. J4 and J5: what happens to each communication

| Situation | Result |
| --- | --- |
| Citation or intimation opened (in ActaZ or the portal) | Deadline from the ciência date: `ElectronicCitationConfirmed` for a citation (CPC Art. 231 IX), `Intimation` otherwise (Art. 231 V) |
| Private company's citation not opened after 3 business days from sending | **No deadline.** Critical alert (fine of up to 5%, CPC 246 §1º-C) and a suggested task due 2 business days after the alert: "Documentar justa causa para a não confirmação da citação eletrônica (art. 246, § 1º-B, CPC)" |
| Public entity's citation not opened in 10 calendar days | `TacitElectronic` from the sending date (Res. 455 Art. 20 §3º-A) |
| Intimation not opened in 10 calendar days, or the portal says `CIENCIA_AUTOMATICA` | `TacitElectronic` from the sending date (Art. 20 §4º) |
| Private company's citation confirmed in the portal **after** the J4 alert (or opened in ActaZ, or HTTP 422) | Deadline from the ciência date (`ElectronicCitationConfirmed`); the J4 alert and its task stay |
| Cancelled by the court | Nothing |
| Ciência happened but no case is linked | Critical alert; the deadline is created when a lawyer links the case |
| The case is criminal (#519) | The criminal count (CPP art. 798), with the earlier date until someone answers about art. 798-A. Without a term in days: 2 days, provisional (CPP arts. 382 and 619), in place of the 5 business days |
| Which holidays count (#519) | The ones of the superior court that `tribunalOrigem` names, else of the tribunal of the CNJ number. The comarca of the case only when `varaJudicial` is an organ of the first instance that names no other known comarca: a câmara, a turma recursal, a vara of another comarca (carta precatória) or an unknown organ gets no city holidays |
| A citation confirmed in a criminal case (#519) | The day of the ciência is the day of the notice (`manual`, CPP art. 798 §5º): criminal procedure has no electronic citation with its 5 business days (Lei 11.419/2006 art. 6º). Next to a publication it is the second date, and the earlier fatal date is adopted |
| The engine refuses the calculation | Critical alert: create the deadline by hand |
| ActaZ registered the ciência, but then failed to create the deadline (#519) | The same alert, and the lawyer reads it at once. The communication stays pending, so the next listing tries again; when it succeeds, the alert goes away |

- Everything that follows from one communication is stored together or not at all, under a lock of its row, so the listing,
  an opening and a link never settle it twice. The notices go out after that: one that fails is written to the log of
  the server and undoes nothing. Linking a case is part of the same step (#519).
- The 3-business-day window counts from the day after sending, skipping the court calendar's non-business days; a
  court "data final para ciência" that is earlier ends it earlier. TODO(legal): whether recess days (CPC Art. 220)
  count among the 3 days; counting them gives the earlier alert.
- **Term length:** `prazo` when the court sent it in days; otherwise 5 business days (CPC Art. 218 §3º), with
  "prazo provisório de 5 dias, conferir o teor" in the title. TODO(legal): terms the court sends in hours, months or
  years. No doubling is inferred (Arts. 180, 183, 186, 229 CPC stay the lawyer's choice).
- **Same act in the DJEN (#103 F3):** the DJEN publication of the same case made available on the sending date (only
  if exactly one), or the one a lawyer picks when linking. If it already has an open deadline **on the same case**, the portal date is
  added as its alternate trigger and the earlier fatal date wins; otherwise the new deadline is created with the DJEN
  availability as primary and the portal date as alternate.
- **That deadline has a date set by hand, or is filed (#519):** it stays the only deadline of the act and its date does not move.
  The portal date is stored as a fact, the communication is linked to it, and its responsible person (or whoever can
  take it) gets a notice with the date the portal would give.
- **The count with the portal date is later than the date in force (#519):** the same: the date does not move, the portal date is stored and a person gets the notice. A portal date alone never gives more time.
- Deadline titles never name the client or the case; the assignee is the case's responsible lawyer if they can do the work, else (they left the firm, for example) the deadline exists all the same, waits in triage, and the people who can take it get a notice at once. When nobody can, the managers of the team hear it without the case (#519).
- **The publication moved to another case (#519, [ADR 0101](../adr/0101-deadlines-of-a-moved-publication.md)):** its deadlines stay on the former case and ask for a check. A ciência on the new case never joins them: it gets its own deadline. If the publication moves while the deadline of its act is being made, the link is marked like that of any deadline left behind. A communication that already has a deadline cannot change case itself.
- A linked deadline that was cancelled is shown as "prazo cancelado" in the list and on the page.

Hand-derived dates (TJSP 2027, with Thu 25/03 and Fri 26/03 as Holy Week holidays), in `tests/domicilio.rs`:

| Case (sent Mon 08/03/2027) | Fatal date | Gemini |
| --- | --- | --- |
| Citation opened 08/03, 15 days | Tue 06/04/2027 | 05/04 (missed 25/03) |
| Intimation not opened, 5 days (tacit Thu 18/03) | Mon 29/03/2027 | 25/03 (missed 25–26/03) |
| Public entity citation not opened, 15 days | Mon 12/04/2027 | — |
| Intimation opened 08/03, 15 days, same act in the DJEN (fatal 01/04) | Wed 31/03/2027 (portal wins) | — |
| Private citation not opened | Alert Fri 12/03, task due Tue 16/03/2027 | same |
| Private citation not opened, then confirmed in the portal Mon 15/03, 15 days | Tue 13/04/2027 | — |

## 8. Visibility, sealed cases and permissions

- `law.domicilio.view` (administrators, autonomous and supervised lawyers): the pages. `law.domicilio.manage`
  (administrators, autonomous lawyers): checklist, representatives, credentials, monitoring. `law.domicilio.open`
  (administrators, autonomous lawyers): "Abrir teor". Linking a case and creating the J4 task also need
  `law.cases.manage`.
- A communication linked to a case follows the case's visibility (`LegalCase::visible_ids`): otherwise 404. Opening a
  sealed case's communication records a sealed-case view. An unlinked communication flagged as secret by the court
  shows "Processo em segredo de justiça" instead of its number to users without `manage`.
- Logs and alerts hold ids, dates and codes only: never case text, CPF, credentials or links.

## 9. Retention (J6)

| Data | Period |
| --- | --- |
| Communications and their opening log, linked to a case | 5 years after the case's final archiving |
| Communications with no case | 5 years after the client contract ended |
| API credentials | None: hard delete on revocation and at the contract's end |
| Administrative log (`domicilio.admin.*`) | 5 years after each operation |
| Representatives' CPFs | Until removed, or until the member leaves the firm |

`services::retention::purge` applies them (the opening log's trigger lets only that transaction delete).

## 10. The real API

Only `src/services/domicilio/client.rs` talks to the Domicílio (OAuth2 `client_credentials` at the PDPJ SSO; base and
token URLs in `DOMICILIO_BASE_URL` / `DOMICILIO_TOKEN_URL`). It is written from the published OpenAPI and the PDPJ
manual (https://docs.pdpj.jus.br/servicos-negociais/domicilio-judicial-eletronico/) but has **not been run against
the homologation environment**: TODO(homologation) in that file lists what to confirm (token audience, the `tenantId`
header, the 422 body, the date formats).
