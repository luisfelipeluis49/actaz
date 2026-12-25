# Brazilian Legal References for ActaZ

> **Important:** Engineers and agents must never invent or guess statutory interpretations. When a rule needs legal confirmation, mark `TODO(legal)` in code and open a `needs-legal-review` issue.

See the [M2 CRM legal decisions](crm-legal-rules.md) for lead intake, purpose-specific consent, and triage.

| Statute / Rule | Relevance to ActaZ |
| --- | --- |
| **CPC Art. 189** (Law 13.105/2015) | Sealed proceedings (*segredo de justiça*): §1º restricts consulting the records to the parties and their counsel; see also Art. 11 p.u. and Art. 107 I. ActaZ hides sealed cases outside a per-case allow-list, encrypts their text and court credentials, and excludes them from logs and LLM prompts. Quoted in `docs/domain/sealed-cases.md` (checked 2026-12-03). |
| **LGPD Art. 46** (Law 13.709/2018) | Security measures against unauthorised access, from product design onward. Basis for encrypting sealed-case data and credentials (ADR 0014). |
| **CPC Art. 219** (Law 13.105/2015) | Procedural deadlines are counted in **business days** (*dias úteis*), excluding weekends, national holidays, and local court holidays/suspensions. Computed deterministically, never by LLMs. |
| **CPC Arts. 139 VI, 191, 218 §1º, 221, 223** (Law 13.105/2015) | Grounds for a deadline whose date a person sets by hand (#519). Art. 139 sole paragraph: "A dilação de prazos prevista no inciso VI somente pode ser determinada antes de encerrado o prazo regular." Read at planalto.gov.br on 2026-12-25. See [ADR 0097](../adr/0097-changing-a-deadline.md). |
| **CPC Arts. 180, 183, 186, 229** (Law 13.105/2015) | Doubled deadlines (Ministério Público, Fazenda Pública, Defensoria, co-parties with distinct counsel in physical records). Selected explicitly by the user; see `docs/domain/deadlines.md`. |
| **CPC Arts. 216, 220, 224, 231** (Law 13.105/2015) | Forensic holidays, 20/12–20/01 suspension, start/end-day rules and DJe publication date, and the start day per type of intimation. Implemented in the deadline engine (#24). |
| **Law 11.419/2006 Arts. 4º and 5º** | DJe publication date (first business day after availability) and electronic intimation, including tacit intimation after 10 calendar days. |
| **Civil Code Art. 132** (Law 10.406/2002) | Counting of substantive (material/prescricional/decadencial) deadlines: start day excluded, holiday extension, months and years. |
| **Law 662/1949 Art. 1º** (wording by Law 10.607/2002), **Law 6.802/1980**, **Law 14.759/2023** | National holidays: 01/01, 21/04, 01/05, 07/09, 12/10, 02/11, 15/11, 20/11 (since 2024), 25/12. |
| **Law 5.010/1966 Art. 62** (item IV wording by Law 6.741/1979) | Justiça Federal holidays: 20/12–06/01, Holy Week (Wed–Easter Sunday), Carnaval Monday and Tuesday, 11/08, 01/11, 02/11, 08/12. |
| **Law 8.906/1994 Art. 22** (EOAB) | Attorney fees: *honorários convencionados* (contracted), *arbitramento judicial* (court-assessed), and *sucumbência* (court-awarded). |
| **Law 8.906/1994 Art. 34** (EOAB) | Professional confidentiality and ethical duties; drives RBAC least-privilege scoping and auditability. |
| **Law 12.682/2012 & Decree 10.278/2020** | Digitization, integrity, metadata, and retention requirements for electronic documents (GED). |
| **Law 13.709/2018 Art. 46** (LGPD) | Security, technical, and administrative measures to protect personal data; drives consent recording, encryption, retention, and instant access revocation. |
| **Civil Code Art. 1.179** (Law 10.406/2002) | Accounting/bookkeeping obligations and strict separation between firm and personal accounts. |
| **Res. CNJ 65/2008 Art. 1º and Anexo VIII** | CNJ unique case number `NNNNNNN-DD.AAAA.J.TR.OOOO`; check digits by Módulo 97 Base 10 (ISO 7064:2003). Validated in `src/support/cnj.rs`. Official compiled text: https://atos.cnj.jus.br/files/compilado23285720221017634de539229ab.pdf (checked 2026-12-02). See `docs/domain/cases.md`. |
