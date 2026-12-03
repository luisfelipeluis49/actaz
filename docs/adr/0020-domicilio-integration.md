# ADR 0020: Domicílio Judicial Eletrônico for client companies

- **Status:** Accepted
- **Date:** 2026-12-03
- **Issue:** #82 (from #81 round 2: J1–J6)

## Context

Client companies receive citations and intimations in the CNJ's Domicílio Judicial Eletrônico. Through its API, with
credentials the company generates and the CPF of a lawyer it registered as representative, the firm can follow them.
But reading a communication's content **is** taking ciência in the company's name (Res. CNJ 455/2022 Art. 20): an
integration that "just downloads everything" would start terms, and for citations it would decide whether the company
was validly cited. The #81 legal review (J1–J6) set the rules. Behaviour: [domicilio.md](../domain/domicilio.md).

## Decision

1. **Listing and opening are different code paths.** The scheduled job calls only the listing endpoint and parses
   each item through a whitelist (no links, parties or raw JSON). The only call to the opening endpoint is in
   `services::domicilio::opening`, reached from one handler after the lawyer confirms Gemini's text in a blocking
   dialog. The trait `DomicilioApi` has a fake that records every call, so tests prove the job never opens.

2. **Off by default, per client.** `DOMICILIO_SYNC_ENABLED` gates the job; each company also needs monitoring turned
   on, which requires the J1 checklist (three dated, referenced items), credentials and an active representative.

3. **The opening log is append-only and written before anything else.** `domicilio_openings` holds plain ids (no
   foreign keys to users or communications, like the sealed-case view log after ADR 0019) and a trigger refuses
   `UPDATE`/`DELETE` unless the transaction set `actaz.erasure = 'on'`; even then an `UPDATE` may only change the
   encrypted CPF (key rotation). The row is written right after the API answers, before the deadline, so a failure in
   the deadline step can never lose the record that ciência happened. The communication is claimed with a conditional
   `UPDATE` before the call, so two requests never both open it.

4. **Deadlines go through the normal path, without engine changes.** `evaluation::decide` maps the facts (type, legal
   nature, portal status, dates, the court calendar) to a trigger already in the engine (`ElectronicCitationConfirmed`,
   `Intimation`, `TacitElectronic`) or to the J4 alert. The DJEN pairing reuses #103 F3's alternate trigger; an
   existing DJEN deadline gets the portal date (`models::deadline::add_alternate_trigger`) instead of a duplicate.
   `create_deadline_for_case_by` lets the job create deadlines with no acting user.

5. **Secrets are write-only.** Credentials and CPFs use `Encrypted<T>` with APP_KEY, one credential row per client;
   pages never receive them, the session never flashes them back (`dont_flash`), and the only operations are set,
   test, revoke (hard delete). `sealed:rotate-keys` covers every new encrypted column.

6. **Dates resolve to the earlier reading.** Portal instants become court-local dates through the #103 G1 zone
   resolver, keeping the earlier of the local and literal dates; an unknown communication type is treated as an
   intimation (it then gets the tacit rule rather than "no deadline"); a missing term defaults to 5 business days
   (CPC Art. 218 §3º), marked provisional.

## Consequences

- The real client (`client.rs`) is isolated and untested against homologation (TODO(homologation)); everything else
  runs against the fake.
- A communication without a linked case cannot be opened, and its deadline waits for the link (with a critical
  alert), because a deadline needs a case.
- Retention extends ADR 0019's purge: 5 years after the case's final archiving, or after the contract's end for
  communications with no case; the administrative log 5 years after each operation.
- Representatives' CPFs stay in the opening log (encrypted) after the member leaves, for the log's period: the log is
  the evidence of who took ciência.
