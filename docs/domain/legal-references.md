# Brazilian Legal References for ActaZ

> **Important:** Engineers and agents must never invent or guess statutory interpretations. When a rule needs legal confirmation, mark `TODO(legal)` in code and open a `needs-legal-review` issue.

| Statute / Rule | Relevance to ActaZ |
| --- | --- |
| **CPC Art. 189** (Law 13.105/2015) | Sealed proceedings (*segredo de justiça*): restricts access to parties and counsel; ActaZ encrypts sealed-case data/credentials and excludes them from logs and LLM prompts. |
| **CPC Art. 219** (Law 13.105/2015) | Procedural deadlines are counted in **business days** (*dias úteis*), excluding weekends, national holidays, and local court holidays/suspensions. Computed deterministically, never by LLMs. |
| **Law 8.906/1994 Art. 22** (EOAB) | Attorney fees: *honorários convencionados* (contracted), *arbitramento judicial* (court-assessed), and *sucumbência* (court-awarded). |
| **Law 8.906/1994 Art. 34** (EOAB) | Professional confidentiality and ethical duties; drives RBAC least-privilege scoping and auditability. |
| **Law 12.682/2012 & Decree 10.278/2020** | Digitization, integrity, metadata, and retention requirements for electronic documents (GED). |
| **Law 13.709/2018 Art. 46** (LGPD) | Security, technical, and administrative measures to protect personal data; drives consent recording, encryption, retention, and instant access revocation. |
| **Civil Code Art. 1.179** (Law 10.406/2002) | Accounting/bookkeeping obligations and strict separation between firm and personal accounts. |
| **Res. CNJ 65/2008 Art. 1º and Anexo VIII** | CNJ unique case number `NNNNNNN-DD.AAAA.J.TR.OOOO`; check digits by Módulo 97 Base 10 (ISO 7064:2003). Validated in `src/support/cnj.rs`. Official compiled text: https://atos.cnj.jus.br/files/compilado23285720221017634de539229ab.pdf (checked 2026-12-02). See `docs/domain/cases.md`. |
