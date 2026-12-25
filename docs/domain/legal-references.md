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

## Criminal deadlines (#519)

Read on 2026-12-25. CPP: https://www.planalto.gov.br/ccivil_03/decreto-lei/del3689compilado.htm

- **CPP art. 798**, caput: "Todos os prazos correrão em cartório e serão contínuos e peremptórios, não se interrompendo por
  férias, domingo ou dia feriado." **§1º:** "Não se computará no prazo o dia do começo, incluindo-se, porém, o do
  vencimento." **§3º:** "O prazo que terminar em domingo ou dia feriado considerar-se-á prorrogado até o dia útil imediato."
  **§5º:** the time runs from the notice, from the hearing in which the decision was given with the party present, or from
  the day the party shows full knowledge of it.
- **CPP art. 798-A** (Lei 14.365/2022): "Suspende-se o curso do prazo processual nos dias compreendidos entre 20 de dezembro
  e 20 de janeiro, inclusive, salvo nos seguintes casos: I - que envolvam réus presos, nos processos vinculados a essas
  prisões; II - nos procedimentos regidos pela Lei nº 11.340, de 7 de agosto de 2006 (Lei Maria da Penha); III - nas medidas
  consideradas urgentes, mediante despacho fundamentado do juízo competente."
- **CPP arts. 396, 593, 600, 382 and 619:** answer to the charge in 10 days, appeal in 5, its reasons in 8, embargos in 2.
- **Lei 11.419/2006 art. 4º §3º:** "Considera-se como data da publicação o primeiro dia útil seguinte ao da disponibilização da
  informação no Diário da Justiça eletrônico." **§4º:** "Os prazos processuais terão início no primeiro dia útil que seguir ao
  considerado como data da publicação." **Art. 6º** excepts the citations "dos Direitos Processuais Criminal e Infracional"
  from the electronic citation. **Art. 10 §2º** extends the time when the court's system is unavailable.
- **Lei 1.408/1951 art. 3º** (Lei 4.674/1965): "Os prazos judiciais que se iniciarem ou vencerem aos sábados serão prorrogados
  por um dia útil."
- **LC 80/1994 arts. 44 I, 89 I and 128 I** (LC 132/2009): the public defender is notified in person, "contando-se-lhes em
  dobro todos os prazos".
- **CP art. 10:** "O dia do começo inclui-se no cômputo do prazo. Contam-se os dias, os meses e os anos pelo calendário comum."
- **CPC art. 219** counts in business days the deadlines "em dias, estabelecido por lei ou pelo juiz"; the CPP has its own rule in
  art. 798, so it is not used in criminal procedure.
- **Súmulas STF 310 and 710**, read in publications of the TJMG and the TJSP because the STF site refused the request: a notice
  on a Friday starts the time on the next working day; the time runs from the notice, not from the juntada of the mandate.
- **CPC arts. 335, 350, 351, 1.003 §5º, 1.010 §1º and 1.023** (templates), read at planalto.gov.br and, from art. 1.003 on, at
  https://normas.leg.br (Senado). **Lei 9.099/1995 arts. 82 §1º and 83 §1º:** appeal in 10 days and embargos in 5 in the Juizado
  Especial Criminal.
- **Lei 9.099/1995 art. 42:** "O recurso será interposto no prazo de dez dias, contados da ciência da sentença". §2º: the other
  side answers "no prazo de dez dias". Art. 12-A (Lei 13.728/2018): only business days count.
- **CPP art. 600:** "o prazo de oito dias cada um para oferecer razões, salvo nos processos de contravenção, em que o prazo será
  de três dias". **Arts. 382 and 619:** embargos de declaração in two days, the shortest term of the CPP that ActaZ uses.
- **ECA (Lei 8.069/1990) art. 152 §2º** (Lei 13.509/2017): "Os prazos estabelecidos nesta Lei e aplicáveis aos seus
  procedimentos são contados em dias corridos, excluído o dia do começo e incluído o dia do vencimento, vedado o prazo em dobro
  para a Fazenda Pública e o Ministério Público."
