# Balancing test (LIA): IP address and browser name of website forms

**This is a template.** The law firm is the controller and ActaZ is its processor. The firm reads it, adapts it to its
own facts, dates and signs it. Issue #510; record of processing: [ropa.md](ropa.md) rows 33 and 34.

## Purpose

Keep the site secure, protect it against bots and fraud, and be able to audit a submission later (who sent it, from
where, with what program). Legal basis: legitimate interest, Lei 13.709/2018 (LGPD), art. 7 IX with art. 10. These are
concrete, lawful purposes of the firm, and they also protect the visitors.

## Need

- An IP address and a browser name are the usual technical traces of a request. Without them a false or abusive
  submission cannot be told apart or investigated.
- Only these two values are kept, encrypted (art. 10 §1).
- Limit of this processing: ActaZ stores them only when the visitor marks an optional authorization (sensitive data or
  newsletter). Other submissions are not covered. Request limits and a hidden trap field act against bots at the time
  of sending.
- Consent does not fit: an attacker would refuse it. Six months is enough to notice and investigate a problem. It is
  the period that Lei 12.965/2014 art. 15 sets for access records, used here as a yardstick only.

## What the visitor expects

A website that keeps the origin of a form for a short time, to defend itself, is common and expected. The privacy page
says what is kept, why, on which basis, for how long and how to object. The values are not used for marketing,
profiling or decisions about the person, and no screen of the ERP shows them.

## Safeguards

- Encrypted at rest; each firm's records are separate.
- Erased six months after the submission by a daily job. The consent evidence stays.
- The database refuses other changes and removals of the consent record. The exceptions: erasing the whole contact,
  merging two contacts (the record moves to the other one) and rotating the encryption key (the two values are
  encrypted again).
- Longer keeping only for a security incident or illegal act under investigation, or as evidence for a contract, on
  another basis. The daily job does not skip such rows: the firm must copy the two values before the six months end.
- Objection (art. 18 §2, when the processing does not comply with the LGPD) through the firm's privacy channels.
  Erasing a lead's data removes its consent records with the two values. There is no tool that erases only the two
  values earlier.

## Result

The interest of the firm prevails: the data is small and not sensitive, the use is narrow and expected, and it ends
after six months. Review this test if the firm uses the values for something else, keeps them longer or starts to store
them for more submissions.

Firm: ______  Responsible person: ______  Date: ______
