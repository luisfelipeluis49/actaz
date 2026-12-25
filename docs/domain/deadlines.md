# Deadlines (Prazos): deterministic engine

> Issue #24 (`needs-legal-review`). Engine: `src/support/deadlines/`. Tests: `tests/deadline_engine/` (rules) and `tests/deadlines/` (HTTP, permissions, tenancy). Design: [ADR 0011](../adr/0011-deterministic-deadline-engine.md).
>
> AGENTS.md rule 5: deadlines are computed by deterministic, unit-tested Rust code and **never** by an LLM. Every rule below cites the statute it implements. Anything a lawyer still has to confirm is marked **TODO(legal)**, both here and in the code.

## 1. Sources

Statutory text was checked on **2026-12-02** against planalto.gov.br:

| Statute | Official URL |
| --- | --- |
| CPC, Lei 13.105/2015 | https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm |
| Lei 11.419/2006 | https://www.planalto.gov.br/ccivil_03/_ato2004-2006/2006/lei/l11419.htm |
| Código Civil, Lei 10.406/2002 (compilada) | https://www.planalto.gov.br/ccivil_03/leis/2002/l10406compilada.htm |
| Lei 662/1949 | https://www.planalto.gov.br/ccivil_03/leis/l0662.htm |
| Lei 6.802/1980 | https://www.planalto.gov.br/ccivil_03/leis/l6802.htm |
| Lei 10.607/2002 | https://www.planalto.gov.br/ccivil_03/leis/2002/l10607.htm |
| Lei 14.759/2023 | https://www.planalto.gov.br/ccivil_03/_ato2023-2026/2023/lei/l14759.htm |
| Lei 5.010/1966 | https://www.planalto.gov.br/ccivil_03/leis/l5010.htm |
| Lei 10.259/2001 (Juizados Especiais Federais) | https://www.planalto.gov.br/ccivil_03/leis/leis_2001/l10259.htm |
| Lei 12.153/2009 (Juizados Especiais da Fazenda Pública) | https://www.planalto.gov.br/ccivil_03/_ato2007-2010/2009/lei/l12153.htm |
| Lei 12.016/2009 (mandado de segurança) | https://www.planalto.gov.br/ccivil_03/_ato2007-2010/2009/lei/l12016.htm |
| CLT, Decreto-lei 5.452/1943 (read 2026-12-25) | https://www.planalto.gov.br/ccivil_03/decreto-lei/del5452.htm |
| Decreto-lei 779/1969 (read 2026-12-25) | https://www.planalto.gov.br/ccivil_03/decreto-lei/del0779.htm |

The #98 additions (Lei 10.259, Lei 12.153, Lei 12.016 and CPC Arts. 183, 224 §1º, 231 and 535) were checked against
planalto.gov.br on **2026-12-03**. The planalto CPC page could not be read past Art. 742 by our fetcher, so **CPC
Arts. 910 and 975** were read from the Câmara dos Deputados consolidated text
(https://www2.camara.leg.br/legin/fed/lei/2015/lei-13105-16-marco-2015-780273-normaatualizada-pl.html) on the same
day. atos.cnj.jus.br returned 403 to our fetcher, so the CNJ resolutions are quoted from spikes 0007 and 0008.

The planalto pages have broken character encoding. The quotations below restore the accents but keep the wording.

### Código de Processo Civil (Lei 13.105/2015)

- **Art. 216:** "Além dos declarados em lei, são feriados, para efeito forense, os sábados, os domingos e os dias em que não haja expediente forense."
- **Art. 219:** "Na contagem de prazo em dias, estabelecido por lei ou pelo juiz, computar-se-ão somente os dias úteis." **Parágrafo único:** "O disposto neste artigo aplica-se somente aos prazos processuais."
- **Art. 220:** "Suspende-se o curso do prazo processual nos dias compreendidos entre 20 de dezembro e 20 de janeiro, inclusive." §1º keeps judges, the Ministério Público, the Defensoria and the Advocacia Pública working during the period, "Ressalvadas as férias individuais e os feriados instituídos por lei". §2º: "Durante a suspensão do prazo, não se realizarão audiências nem sessões de julgamento."
- **Art. 224:** "Salvo disposição em contrário, os prazos serão contados excluindo o dia do começo e incluindo o dia do vencimento."
  - §1º: "Os dias do começo e do vencimento do prazo serão protraídos para o primeiro dia útil seguinte, se coincidirem com dia em que o expediente forense for encerrado antes ou iniciado depois da hora normal ou houver indisponibilidade da comunicação eletrônica."
  - §2º: "Considera-se como data de publicação o primeiro dia útil seguinte ao da disponibilização da informação no Diário da Justiça eletrônico."
  - §3º: "A contagem do prazo terá início no primeiro dia útil que seguir ao da publicação."
- **Art. 231**, caput: "Salvo disposição em sentido diverso, considera-se dia do começo do prazo:"
  - V: "o dia útil seguinte à consulta ao teor da citação ou da intimação ou ao término do prazo para que a consulta se dê, quando a citação ou a intimação for eletrônica;"
  - VII: "a data de publicação, quando a intimação se der pelo Diário da Justiça impresso ou eletrônico;"
  - IX, included by Lei 14.195/2021: "o quinto dia útil seguinte à confirmação, na forma prevista na mensagem de citação, do recebimento da citação realizada por meio eletrônico." Implemented in #98 (§2a, item 5).
- **Art. 180:** "O Ministério Público gozará de prazo em dobro para manifestar-se nos autos, que terá início a partir de sua intimação pessoal, nos termos do art. 183, § 1º." §2º excludes doubling "quando a lei estabelecer, de forma expressa, prazo próprio para o Ministério Público".
- **Art. 183:** "A União, os Estados, o Distrito Federal, os Municípios e suas respectivas autarquias e fundações de direito público gozarão de prazo em dobro para todas as suas manifestações processuais, cuja contagem terá início a partir da intimação pessoal." §2º excludes doubling "quando a lei estabelecer, de forma expressa, prazo próprio para o ente público".
- **Art. 186:** "A Defensoria Pública gozará de prazo em dobro para todas as suas manifestações processuais." §4º excludes doubling when there is a "prazo próprio para a Defensoria Pública".
- **Art. 229:** "Os litisconsortes que tiverem diferentes procuradores, de escritórios de advocacia distintos, terão prazos contados em dobro para todas as suas manifestações, em qualquer juízo ou tribunal, independentemente de requerimento."
  - §1º: "Cessa a contagem do prazo em dobro se, havendo apenas 2 (dois) réus, é oferecida defesa por apenas um deles."
  - §2º: "Não se aplica o disposto no caput aos processos em autos eletrônicos."

- **Art. 535**, caput: "A Fazenda Pública será intimada na pessoa de seu representante judicial, por carga, remessa ou meio eletrônico, para, querendo, no prazo de 30 (trinta) dias e nos próprios autos, impugnar a execução, podendo arguir:"
- **Art. 910**, caput: "Na execução fundada em título extrajudicial, a Fazenda Pública será citada para opor embargos em 30 (trinta) dias."
- **Art. 975**, caput: "O direito à rescisão se extingue em 2 (dois) anos contados do trânsito em julgado da última decisão proferida no processo." **§1º:** "Prorroga-se até o primeiro dia útil imediatamente subsequente o prazo a que se refere o caput, quando expirar durante férias forenses, recesso, feriados ou em dia em que não houver expediente forense."

### Juizados Especiais and mandado de segurança

- **Lei 10.259/2001, Art. 9º:** "Não haverá prazo diferenciado para a prática de qualquer ato processual pelas pessoas jurídicas de direito público, inclusive a interposição de recursos, devendo a citação para audiência de conciliação ser efetuada com antecedência mínima de trinta dias."
- **Lei 12.153/2009, Art. 7º:** "Não haverá prazo diferenciado para a prática de qualquer ato processual pelas pessoas jurídicas de direito público, inclusive a de interposição de recursos, devendo a citação para a audiência de conciliação ser efetuada com antecedência mínima de 30 (trinta) dias."
- **Lei 12.016/2009, Art. 7º, I:** the judge orders "que se notifique o coator do conteúdo da petição inicial, enviando-lhe a segunda via apresentada com as cópias dos documentos, a fim de que, no prazo de 10 (dez) dias, preste as informações;". **Art. 23:** "O direito de requerer mandado de segurança extinguir-se-á decorridos 120 (cento e vinte) dias, contados da ciência, pelo interessado, do ato impugnado."

### Lei 11.419/2006 (processo eletrônico)

- **Art. 4º §3º:** "Considera-se como data da publicação o primeiro dia útil seguinte ao da disponibilização da informação no Diário da Justiça eletrônico." **§4º:** "Os prazos processuais terão início no primeiro dia útil que seguir ao considerado como data da publicação."
- **Art. 5º §1º:** "Considerar-se-á realizada a intimação no dia em que o intimando efetivar a consulta eletrônica ao teor da intimação, certificando-se nos autos a sua realização." **§2º:** "Na hipótese do § 1º deste artigo, nos casos em que a consulta se dá em dia não útil, a intimação será considerada como realizada no primeiro dia útil seguinte." **§3º:** "A consulta referida nos §§ 1º e 2º deste artigo deverá ser feita em até 10 (dez) dias corridos contados da data do envio da intimação, sob pena de considerar-se a intimação automaticamente realizada na data do término desse prazo."

### Código Civil (Lei 10.406/2002), Art. 132

- caput: "Salvo disposição legal ou convencional em contrário, computam-se os prazos, excluído o dia do começo, e incluído o do vencimento."
- §1º: "Se o dia do vencimento cair em feriado, considerar-se-á prorrogado o prazo até o seguinte dia útil."
- §3º: "Os prazos de meses e anos expiram no dia de igual número do de início, ou no imediato, se faltar exata correspondência."

### Holidays

- **Lei 662/1949, Art. 1º**, as worded by Lei 10.607/2002: "São feriados nacionais os dias 1º de janeiro, 21 de abril, 1º de maio, 7 de setembro, 2 de novembro, 15 de novembro e 25 de dezembro." Lei 10.607/2002 also revoked Lei 1.266/1950.
- **Lei 6.802/1980, Art. 1º:** "declarado feriado nacional o dia 12 de outubro, para culto público e oficial a Nossa Senhora Aparecida".
- **Lei 14.759/2023, Art. 1º:** "Fica declarado feriado nacional o dia 20 de novembro, para a celebração do Dia Nacional de Zumbi e da Consciência Negra." It took effect on publication (DOU 22/12/2023), so the first holiday was 20/11/2024. *This law was not in the issue's list; it is included because it is a national holiday.*
- **Lei 5.010/1966, Art. 62:** "Além dos fixados em lei, serão feriados na Justiça Federal, inclusive nos Tribunais Superiores:"
  - I: "os dias compreendidos entre 20 de dezembro e 6 de janeiro, inclusive;"
  - II: "os dias da Semana Santa, compreendidos entre a quarta-feira e o Domingo de Páscoa;"
  - III: "os dias de segunda e terça-feira de Carnaval;"
  - IV, as worded by Lei 6.741/1979: "os dias 11 de agosto, 1º e 2 de novembro e 8 de dezembro."

## 2. Engine model

### Non-working days: the `NonWorkingDays` trait

```rust
pub trait NonWorkingDays {
    fn non_working_reason(&self, court: &CourtRef, date: Date) -> Option<NonWorkingReason>;
    fn has_local_calendar(&self, court: &CourtRef) -> bool { false }
    fn entry_refs(&self, court: &CourtRef, from: Date, to: Date) -> Vec<CalendarEntryRef> { Vec::new() }
}
```

`entry_refs` (#25) lists the per-court calendar entry revisions in force in the calculation window; the engine stores
them in `Calculation.calendar_entries`.

`CourtRef` holds the CNJ `J.TR` segments, e.g. `8.26` (TJSP), `4.03` (TRF3) or `5.02` (TRT2), with an optional `/unit_id` for a comarca/foro/vara (`8.26/0100`), the format agreed with spike #8 for #25. The `court_ref` column stores it, and null means an unknown court. A deadline uses the court typed in the form; if none is given, it falls back to the court in the case's CNJ number, and otherwise to an unknown court.

`NonWorkingReason.kind` decides how each day is treated:

| Kind | Business day for publication (Art. 224 §2º)? | Counted in the course of the deadline? | Can be a start or end day? |
| --- | --- | --- | --- |
| `Weekend`, `Holiday`, `NoForensicBusiness` (Art. 216) | no | no | not applicable (skipped) |
| `DeadlineSuspension` (court-ordered suspension) | yes | no | not applicable (skipped) |
| `PartialHours`, `SystemUnavailable` (Art. 224 §1º) | yes | **yes** | **no**: postponed to the next full business day |

Art. 224 §1º is narrower than "non-working days". It covers only reduced hours and unavailable electronic communication, and only on the **start and end** days. Weekends and holidays are already excluded by Art. 219 and §3º. A partial-hours day in the middle of a deadline is therefore counted. **TODO(legal):** confirm that mid-period counting.

When the **start** day is postponed, it may land on a recess or suspension day, because courts work then. When the **end** day is postponed, it must land on a fully countable day.

Spike #8 proposed a separate `boundary_protraction(court, date)` trait method. The `PartialHours` and `SystemUnavailable` kinds are the equivalent hook: they never stop counting and only move a start or end day. The court calendar (#25) maps its `partial_hours` and `system_unavailability` entries onto these kinds.

The **Art. 220 recess is not part of the calendar.** It suspends the *course* of procedural deadlines. It does not make days non-business days, because §1º keeps the courts working. Publication can therefore fall inside the recess, and counting resumes on 21/01. The engine applies the recess only while counting procedural deadlines, and never to substantive ones.

Three calendars are shipped:

- `NationalCalendar`: weekends; the national holidays above, citing their statutes; and, **only when the court is in the Justiça Federal (CNJ J = 4) or is a Tribunal Superior (STJ, J = 3; TST, TSE and STM, J = 5, 6, 7 with TR = 00)**, the Art. 62 holidays, with Easter computed by the Gregorian algorithm. See §2a, item 1.
- `CourtCalendar` (production, #25): `NationalCalendar` plus the court's calendar entries for the firm, loaded from the database before the engine runs. See [court-calendar.md](court-calendar.md).
- `FixtureCalendar` (tests): weekends-only or national as a base, plus explicit entries and an optional "local calendar configured" flag.

Courts without a complete calendar year get national holidays (and any entries already recorded) plus warnings. Carnaval, Holy Week, Good Friday and Corpus Christi are not national holidays under federal law. Whether a state court observes them depends on the local calendar (#25). Every missing local holiday makes the computed date **earlier** than the real one, which is the conservative direction.

### Procedural deadlines (`kind = procedural`, unit `business_days`)

1. **Notification date by trigger:**
   - `availability`: publication is the first business day after availability (Art. 224 §2º; Lei 11.419 Art. 4º §3º).
   - `publication`: the given date. If it is not a business day, the engine warns.
   - `intimation`: the consultation date. A consultation on a non-business day counts on the next business day (Lei 11.419 Art. 5º §2º).
   - `tacit_electronic`: sending date + 10 calendar days (Lei 11.419 Art. 5º §3º), **with no shift**. **TODO(legal)** below.
   - `manual`: the given date is the start day, and the engine emits a warning.
   - `electronic_citation_confirmed` (#98): the 5th business day after the confirmation is the first counted day (§2a, item 5).
2. **Start day (dia do começo):** the notification date, postponed under Art. 224 §1º if it has partial hours or a system outage. The start day itself is excluded (Art. 224 caput).
3. **Doubling:** `length × 2` when the user picks a reason (Arts. 180/183/186/229). The engine never infers doubling and always warns about the statutory exceptions (Arts. 180 §2º, 183 §2º, 186 §4º; 229 §§1º–2º).
4. **Counting:** each following day is counted unless it is in the 20/12–20/01 recess (Art. 220) or the calendar excludes it (Art. 219). The last counted day is the end day.
5. **End day:** postponed under Art. 224 §1º if it has partial hours or a system outage.

The excluded day is excluded only once: availability → publication → first counted day → … → Nth counted day.

**Art. 231 V reading (TODO(legal)).** Art. 231 V makes "o dia útil seguinte à consulta" the dia do começo, and Art. 224 excludes the dia do começo. Read literally together, the first counted day would be the **second** business day after the consultation. The engine uses the other reading: the consultation date is the dia do começo, and the first business day after it is counted. That gives the **earlier** fatal date, which is the safe direction.

### Substantive deadlines (`kind = substantive`, unit `days` / `months` / `years`)

- Start day excluded and end day included (CC Art. 132 caput).
- **Days:** trigger + N calendar days.
- **Months and years:** same day number N months later. If that day does not exist, the end is the **next day** ("no imediato", §3º). So 31/01 + 1 month = 01/03, and 29/02/2024 + 1 year = 01/03/2025. The engine does **not** use the date library's month addition, which would clamp to 28/02.
- **§1º:** an end day that is a weekend or holiday moves to the next business day. The unextended date is always shown in a warning. **TODO(legal):** whether "feriado" includes Saturdays and Sundays, and whether §1º applies to *decadência*. Since #98 the extension depends on the deadline's nature (judicial or extrajudicial, §2a item 2).
- The Art. 220 recess does **not** apply (Art. 219 sole paragraph and Art. 220 cover procedural deadlines only). An end date inside 20/12–20/01 raises one of two warnings (§2a, item 3).
- Doubling is rejected.

### Internal target (`soft_deadline`)

The soft deadline is `soft_offset_days` business days before the fatal date (default 2; 0–30 per deadline). It skips weekends and holidays but not the recess, because the firm works then. It is never after the fatal date. If it would fall before the start day, it is clamped to the start day and a warning is emitted.

### Output

`Calculation { fatal_date, soft_date, start_date, publication_date, effective_length, trail, warnings, rule_version }`.

- **Trail (memória de cálculo):** ordered `{date, kind, description (pt-BR), legal_basis}`. For example, `25/12/2026 — feriado nacional — Natal — não contado (Lei 662/1949, Art. 1º …)`. The recess appears as a single step.
- **Warnings** carry a stable `code` and a pt-BR message:
  - `court_calendar_missing`, while the court has no complete calendar year (`court_calendar_years`, #25). It states that the computed date is conservative (earlier).
  - `movable_court_holidays_not_applied` (courts outside the Justiça Federal without a complete calendar year).
  - `court_calendar_year_missing` (#25): the court has a calendar, but not for every year of the calculation window.
  - `court_calendar_records_specific` (#25): entries limited to electronic or physical records were not applied.
  - `doubled_deadline_conditions`, `tacit_intimation_review`, `manual_trigger`, `publication_on_non_working_day`.
  - `substantive_extension_review`, `substantive_ends_in_recess`, `substantive_ends_in_january_suspension`, `soft_deadline_clamped`, `calendar_before_2003`.
  - #98: `doubling_does_not_stack` and the others listed in §2a.
- **`calendar_entries`** (#25): `[{entry_key, revision}]` of the court calendar entries in force during the calculation window.
- **`rule_version`** (see "Rule versions" below) is stored with every calculation. Any change to the rules must bump it, add tests citing the rule, and leave stored calculations untouched.

### Rule versions

| Version | Change |
| --- | --- |
| `2026-12-03.1` | National calendar only (#24). |
| `2026-12-03.2` | Per-court calendar (#25). |
| `2026-12-03.3` | Lei 5.010/1966 Art. 62 also in the STJ, TST, TSE and STM (#98, item 1). |
| `2026-12-03.4` | Doubling warnings name every exception (#98, item 4). Dates unchanged. |
| `2026-12-03.5` | The recess warning on substantive deadlines tells 20/12–06/01 from 07/01–20/01 (#98, item 3). Dates unchanged. |
| `2026-12-03.6` | Substantive deadlines are judicial or extrajudicial; extrajudicial ones extend only past weekends and civil holidays (#98, item 2). Stored deadlines are read as judicial. |
| `2026-12-03.7` | New trigger `electronic_citation_confirmed` (#98, item 5). |
| `2026-12-03.8` | Outage entries extend a deadline only if they qualify ("or" rule); outage entries recorded before keep their effect (#98, item 6). |
| `2026-12-03.9` | When an outage postpones the start day, the fatal date without that postponement is shown in a warning (#98, item 7). Dates unchanged. |
| `2026-12-03.10` | A court-calendar `holiday` entry marked `civil_holiday` (state or municipal civil holiday) extends extrajudicial substantive deadlines (owner decision 2026-12-03). Seeded SP state and city holidays are marked. |
| `2026-12-04.1` | Doubling warnings tell legal bans (Leis 10.259/2001 Art. 9º, 12.153/2009 Art. 7º, CPC Art. 229 §2º) from bans that rest on case law (#103, I2). Dates unchanged. |
| `2026-12-04.2` | Reduced hours that postpone the end day add the warning `end_postponed_partial_hours` with the original date (#103, I8). Dates unchanged. |
| `2026-12-04.3` | Electronic citation: the 4th business day after the confirmation is never protracted; warning when the 5th falls in the recess or a suspension (#103, I5). Can move a date one business day earlier. |
| `2026-12-04.4` | New trigger `backward_from_event`: counting backwards from a hearing (#103, F4). |
| `2026-12-04.5` | Optional alternate (portal) trigger; both dates computed, the earlier adopted (#103, F3). Deadlines without one are unchanged. |
| `2026-12-04.6` | STF and STJ warnings: "DJ do dia", personal intimation, férias (#104). Dates unchanged; the férias days come from the court calendar. |
| `2026-12-04.7` | Lei 5.010/1966 Art. 62 days (Carnaval, Semana Santa, 11/08, 01/11, 02/11, 08/12, 20/12–06/01) also apply at the STF (`J = 1`), per #81 round 2 H4; supersedes the STF exclusion of `2026-12-03.3` (#103/#104). Moves STF deadlines later on those days. |
| `2026-12-22.1` | Two warnings about city holidays: no court unit was chosen while the court has unit calendars, or the chosen unit has none on file for a year of the window (#430). Dates unchanged. |
| `2026-12-25.1` | Labour courts cite CLT arts. 775 and 775-A first, the CPC as support (#429, §2c). Dates unchanged. |
| `2026-12-25.2` | A date set by hand enters the trail with its ground and article, and the former due date is marked as replaced (#519, [ADR 0097](../adr/0097-changing-a-deadline.md)). Counted dates unchanged. |
| `2026-12-25.3` | New kind `criminal`: calendar days, CPP arts. 798 and 798-A, and the day of the notice (`manual`) as a second date next to the gazette (#519, §2d, [ADR 0098](../adr/0098-criminal-deadlines-and-the-calendar-of-a-case.md)). Civil and substantive dates unchanged. |

A stored calculation keeps the version that produced it. A recalculation (court calendar change, publication review)
runs the current rules and proposes the new date for a user to accept; it never rewrites history silently.

### Worked examples (from `tests/deadline_engine/`)

| Scenario | Input | Fatal date |
| --- | --- | --- |
| Availability on a Friday before a Monday holiday | available Fri 04/09/2026, 15 business days | publication Tue 08/09 → **Tue 29/09/2026** |
| Across the recess | available Mon 14/12/2026, 15 business days | 3 days in Dec + 12 from 21/01 → **Fri 05/02/2027** |
| Carnaval in the Justiça Federal (4.03) | published Thu 12/02/2026, 5 business days | skips 16–17/02 → **Mon 23/02/2026** (state court without a calendar: Thu 19/02) |
| Doubled, Fazenda Pública | published Mon 02/03/2026, 15 → 30 business days | **Mon 13/04/2026** |
| Tacit electronic intimation | sent Mon 02/03/2026, 5 business days | tacit Thu 12/03 → **Thu 19/03/2026** |
| Substantive 31/01 + 1 month | 31/01/2027 | **Mon 01/03/2027** |
| Leap day + 1 year | 29/02/2024 | 01/03/2025 (Sat) → §1º → **Mon 03/03/2025** |

## 2a. Corrections from the #81 legal review (#98)

Source: the triaged legal review on #81 (AI output, spot-checked; it is not legal advice). Tests:
`tests/deadline_engine_corrections/`, one group per item. Precedent numbers from that review are **not** relied on
anywhere: only the statutes quoted here.

**Principle: the earlier date when in doubt.** Each correction below keeps the engine on the earlier (safe) date
whenever the law is unclear, and shows the alternative in a warning. The exception is item 1, where the statute itself
says the Art. 62 days are holidays in the higher courts, which moves those deadlines later.

### Item 1: Lei 5.010/1966 Art. 62 in the higher courts (rule `2026-12-03.3`)

Art. 62: "Além dos fixados em lei, serão feriados na Justiça Federal, **inclusive nos Tribunais Superiores**: […]"
(quoted in full in §1). The engine now applies the Art. 62 days to:

| Court | CNJ `J.TR` |
| --- | --- |
| Justiça Federal (as before) | `4.xx` |
| STJ | `3.00` (any TR with J = 3) |
| TST | `5.00` |
| TSE | `6.00` |
| STM | `7.00` |
| STF (since rule `2026-12-04.7`) | `1.00` (any TR with J = 1) |

The STF (`1.00`) was left out in #98 (outside Res. CNJ 455/2022, own calendar, spike 0092). The #81 round-2 decision
H4 applies "feriados nacionais e art. 62 da Lei 5.010/66" to STF civil deadlines, so since rule `2026-12-04.7` the STF
gets the Art. 62 days too, on top of its férias entries in the court calendar (§2b). Regional courts
(TRT, TRE, military courts) are not "Tribunais Superiores" and get national holidays plus their own court calendar.
This moves deadlines in those four courts **later**, because the statute says so explicitly. Example: published Thu
12/02/2026 at the TST, 5 business days → Mon 23/02/2026 (Carnaval 16–17/02 skipped); at the TRT2 → Thu 19/02/2026.

### Item 4: doubling warnings (rule `2026-12-03.4`)

Doubling is still chosen by the user and never inferred. Dates do not change; the warnings now say when doubling does
**not** apply:

- **Never on substantive deadlines.** Already a hard error (`DoublingRequiresProcedural`), whose message now says that
  decadência and prescrição are never doubled. The form hides the field for substantive deadlines.
- **Doublings never stack** (`doubling_does_not_stack`, on every doubled deadline). The model allows a single
  `doubled_reason`, so the length is multiplied by 2 exactly once.
- **Fazenda Pública (Art. 183 §2º):** no doubling where a statute sets a prazo próprio: Art. 535 (impugnação, 30 days),
  Art. 910 (embargos, 30 days), the information from the authority in a mandado de segurança (Lei 12.016 Art. 7º I,
  10 days); in the Juizados Especiais Federais and da Fazenda Pública (Lei 10.259 Art. 9º; Lei 12.153 Art. 7º, "Não
  haverá prazo diferenciado"); and in concentrated constitutional review (case law, no statute; **TODO(legal)**).
- **Art. 229:** no doubling in electronic records (§2º), and not in the Juizados Especiais (case law, no statute;
  **TODO(legal)**).

All of these stay in `doubled_deadline_conditions` (code unchanged).

### Item 3: substantive deadlines ending in the recess (rule `2026-12-03.5`)

The Art. 220 CPC suspension covers procedural deadlines only (Art. 219 sole paragraph), so it never moves a
substantive deadline. The warning now tells two periods apart:

| Fatal date in | Warning | Meaning |
| --- | --- | --- |
| 20/12–06/01 | `substantive_ends_in_recess` | Most courts have no business (Lei 5.010/1966 Art. 62 I for the Justiça Federal and the higher courts; local recesses such as RITJSP Art. 116 §2º). The date moves only if the court calendar records that day; otherwise the earlier date stands and the user is told to confirm. |
| 07/01–20/01 | `substantive_ends_in_january_suspension` | The courts are open (Art. 220 §1º); the deadline ends on the exact day. Not shown when a judicial deadline was extended into January (since item 2); the extension warnings explain that date. |

Examples: 25/11/2026 + 30 days → 28/12/2026 (first period); 12/12/2026 + 30 days → 11/01/2027 (second period).

### Item 2: judicial vs extrajudicial substantive deadlines (rule `2026-12-03.6`)

A substantive deadline now has a `substantive_nature` (`SubstantiveNature`; column `deadlines.substantive_nature`,
migration `2026_12_03_001400`):

| Nature | Meaning | The end day is extended past | Warning |
| --- | --- | --- | --- |
| `judicial` (default) | Met by filing a case: decadência of the MS (Lei 12.016 Art. 23, 120 days) or of the ação rescisória (Art. 975 CPC, 2 years) | any day the calendar excludes (weekend, holiday, Art. 62 day, court holiday or recess, no court business), as before | `judicial_substantive_extension`: Art. 975 §1º says so for the rescisória; for other filing deadlines it is case law, and the nominal date is shown as the cautious one |
| `extrajudicial` | Met outside court | weekends and **civil** holidays only (CC Art. 132 §1º) | `extrajudicial_court_day_not_extended` when the end day is a court-only day |

To tell civil from court-only days the engine has a new kind, `NonWorkingKind::CourtHoliday` (same effect as `Holiday`
on procedural deadlines). The national holidays in code stay `Holiday` (civil). Lei 5.010 Art. 62 days and the court
calendar's `holiday` and `recess` entries are `CourtHoliday`; `no_court_business` stays `NoForensicBusiness`. A
weekend counts as civil even when an Art. 62 day is reported for it.

**Civil holidays on the court calendar (rule `2026-12-03.10`, owner decision 2026-12-03):** a court-calendar
`holiday` entry can be a state or municipal civil holiday too (Data Magna 09/07 in SP, Lei estadual 9.497/1997; São
Paulo's 25/01, Corpus Christi and Sexta-feira Santa, Lei municipal 14.485/2007 Art. 10). Such an entry carries
`calendar_entries.civil_holiday = true` and becomes kind `Holiday` (civil), so it extends an extrajudicial deadline.
When a court-wide court-only holiday and a unit's civil holiday fall on the same day, the civil one wins. Unmarked
holidays (NULL or `false`, including every row stored before the flag and every TJSP import) stay `CourtHoliday`:
the deadline is **not** extended, and the warning tells the user to mark the entry if the day is a civil holiday.
That is the earlier date. Statewide entries for movable municipal holidays (Corpus Christi, Sexta-feira Santa) are not
marked, because they vary by city (Lei 9.093/1995, Art. 2º); the seeds mark them only on São Paulo city units.

Existing substantive deadlines have a NULL nature, which the engine reads as judicial, so none moves. Procedural
deadlines never store a nature. The form asks for it (radio buttons, default judicial) only for substantive
deadlines, and the preview takes it as `substantive_nature`. Deadlines created from publications or from hearing and
expert-examination rules stay judicial if substantive.

Examples (TRF3, 4.03): 12/07/2026 + 30 days ends on Tue 11/08/2026, an Art. 62 IV day: extrajudicial **11/08/2026**,
judicial **12/08/2026**. 25/11/2026 + 30 days ends on Natal: extrajudicial Mon **28/12/2026** (an Art. 62 I day, not
civil), judicial Thu **07/01/2027**.

### Item 5: electronic citation confirmed (rule `2026-12-03.7`)

New trigger `electronic_citation_confirmed`, the date the party confirmed receipt of an electronic citation.

- **Art. 231 IX CPC:** "o quinto dia útil seguinte à confirmação, na forma prevista na mensagem de citação, do
  recebimento da citação realizada por meio eletrônico" is the dia do começo.
- **Res. CNJ 455/2022 Art. 20 §3º-B** (compiled text, Res. 569/2024; quoted in spike 0007): "o prazo para resposta
  começa a correr no quinto dia útil seguinte à confirmação, na forma do art. 231, IX, do CPC".
- **Res. CNJ 455/2022 Art. 20 §1º; Lei 11.419 Art. 5º §2º:** a confirmation on a non-business day "será considerada
  realizada no primeiro dia útil subsequente".

Read with Art. 224 (the start day is excluded), Art. 231 IX would make the **6th** business day the first counted
day. Res. 455 says the deadline "começa a correr" on the 5th. The engine takes the earlier reading: the 4th business
day after the confirmation is the excluded start day and the 5th is the first counted day. The warning
`electronic_citation_reading` names that day and says the literal reading ends one business day later. The five
business days skip only days the calendar excludes (weekends, holidays, no court business); recess and suspension
days count, which is also earlier (**TODO(legal)**).

Example: confirmed Mon 09/03/2026, 15 business days at the TJSP → first counted day Mon 16/03, fatal **Tue
07/04/2026** (02/04 and 03/04 are TJSP court days). Confirmed Sat 07/03 → the same.

### Item 6: system outages and the "or" rule (rule `2026-12-03.8`)

Sources (CNJ pages return 403 to our fetcher; quotes from spike 0008 §1.5):

- **Lei 11.419/2006, Art. 10 §2º:** "se o Sistema do Poder Judiciário se tornar indisponível por motivo técnico, o
  prazo fica automaticamente prorrogado para o primeiro dia útil seguinte à resolução do problema."
- **Res. CNJ 185/2013, Art. 11:** "Os prazos que vencerem no dia da ocorrência de indisponibilidade […] serão
  prorrogados para o dia útil seguinte, quando: I – a indisponibilidade for superior a 60 (sessenta) minutos,
  ininterruptos ou não, se ocorrida entre 6h00 e 23h00; **ou** II – ocorrer indisponibilidade entre 23h00 e 24h00."
  §1º: outages between 0h and 6h, and on holidays and weekends, have no effect.
- **Res. CNJ 455/2022, Art. 8º** (original text, DJe-CNJ 101/2022): the same two conditions joined by **"e"**.

An outage calendar entry (`system_unavailability`) now records, on `calendar_entries` (migration
`2026_12_03_001401`):

| Column | Meaning |
| --- | --- |
| `outage_daytime_minutes` | Minutes of outage between 06h and 23h, continuous or not (0–1020). |
| `outage_late_night` | Any outage between 23h and 24h. |
| `outage_extension_granted` | A court act (portaria, certidão) grants the extension. |

It **qualifies** (`OutageDetails::qualifies`) if the act grants an extension, **or** the minutes are more than 60
(exactly 60 does not), **or** there was any outage between 23h and 24h. A qualifying outage keeps the Art. 224 §1º
effect (it moves a start or end day to the next business day and never skips a day mid-period). An outage that does
not qualify has **no effect**, on the start day either, and the warning `outage_not_qualifying` names it when it
falls on the start or fatal day. Several outage days in a row move the end day to the first business day without a
qualifying outage (Lei 11.419 Art. 10 §2º); a following day with a non-qualifying outage is such a day.

**The "or" reading and the earlier-date principle.** "Or" lets more outages qualify than the "e" of Res. 455's original
text, so it gives **later** dates. The engine follows "or" because Res. 185 says so explicitly and Lei 11.419 Art. 10
§2º extends for any technical outage; read literally, "e" would require an outage both over 60 minutes by day and
between 23h and 24h, which the issue's review treats as a drafting slip. To keep the earlier date visible, when an end
day was moved by an outage that qualifies under only one of the two conditions and no court act grants it, the
warning `outage_extension_reading` gives the unextended date as the cautious one. **TODO(legal):** confirm the "or"
reading, and whether the compiled Res. 455 (Res. 569/2024) changed Art. 8º.

**Existing entries keep their effect.** Outage entries recorded before #98 have NULL in all three columns, which the
engine reads as "a court act grants the extension" (`LocalCalendarEntry.outage = None`). Seeders and the TJSP importer
keep writing NULL (`insert_revision`); the form always records the three values (unchecked boxes are `false`), and
editing an old entry pre-checks "ato do tribunal concede".

Examples (TJSP, published Thu 05/03/2026, 5 business days, end day Thu 12/03/2026): outage 23h15–23h30 on 12/03 →
**13/03/2026** (with the "e" warning); 45 minutes at 14h → **12/03/2026**; outages on 12/03 (23h) and 13/03 (act) →
**Mon 16/03/2026**.

### Item 7: the earlier date when an outage postpones the start day (rule `2026-12-03.9`)

Art. 224 §1º CPC protracts the dia do começo when there is "indisponibilidade da comunicação eletrônica". The engine
keeps that postponement (the statute says so), and when the start day was moved by a qualifying **outage** it also
counts the deadline from the unmoved start day on a separate walk (the main trail stays clean) and reports that fatal
date in the warning `start_postponed_by_outage` as the cautious one. Partial hours on the start day are not covered by
this item and give no alternative.

Example: TJSP, published Fri 27/11/2026 with eproc down 08h00–10h40 (160 minutes), 5 business days → start Mon 30/11,
fatal **Mon 07/12/2026**; the warning gives **Fri 04/12/2026**.

## 2b. #81 round 2 (#103, #104)

Source: the second round of the #81 legal review (Gemini's answers are the decisions). Tests:
`tests/deadline_engine_round2/` (engine, fixture calendars) and `tests/deadline_round2_http/` (HTTP, real
seeds). Every expected date was counted by hand from a printed calendar; the counting is in the test comments.

### I2: legal and case-law bans on doubling (rule `2026-12-04.1`)

The warnings now say which bans are written in law and which are not:

- **Lei 10.259/2001 Art. 9º** (planalto.gov.br, checked 2026-12-03): "Não haverá prazo diferenciado para a prática de
  qualquer ato processual pelas pessoas jurídicas de direito público, inclusive a interposição de recursos, […]".
- **Lei 12.153/2009 Art. 7º** (same wording, Juizados da Fazenda Pública).
- **CPC Art. 229 §2º**: no doubling in electronic records (legal ban).
- Case law only, no statute: no Fazenda doubling in concentrated constitutional review (STF), and no Art. 229
  doubling in the Juizados of Lei 9.099/1995.

### I8: reduced hours on the end day (rule `2026-12-04.2`)

Art. 224 §1º CPC: "Os dias do começo e do vencimento do prazo serão protraídos para o primeiro dia útil seguinte, se
coincidirem com dia em que o expediente forense for encerrado antes ou iniciado depois da hora normal […]". The
engine keeps the postponement and adds `end_postponed_partial_hours`: "Vencimento adiado por expediente reduzido
(art. 224, § 1º, CPC). Em autos eletrônicos, recomenda-se protocolar até a data original (…) por segurança."

Example: TJSP, published Wed 03/02/2027, 3 business days: 04, 05, (08–09 Carnaval), 10/02 with reduced hours → fatal
**Thu 11/02/2027**; the warning names 10/02/2027.

### I5: electronic citation, the 4th day is never protracted (rule `2026-12-04.3`)

The 4th business day after the confirmation is only the excluded start day: Art. 224 §1º no longer protracts it, so
the 5th business day is always the first counted day (Res. CNJ 455/2022 Art. 20 §3º-B: "começa a correr no quinto dia
útil seguinte à confirmação"). When the 5th business day falls inside the Art. 220 recess or a court suspension, the
warning `electronic_citation_fifth_day_suspended` names the first day actually counted.

| Example | Fatal date | Gemini's example |
| --- | --- | --- |
| Confirmed Mon 08/03/2027, 15 days, TJSP | **Tue 06/04/2027** (25/03 Quinta-feira Santa and 26/03 skipped) | Mon 05/04 (does not skip 25/03) |
| Confirmed Mon 14/12/2026, 15 days, City of São Paulo | 5th business day 07/01 (TJSP recess excluded) → first counted Thu 21/01 → **Mon 15/02/2027** (25/01 and Carnaval 08–09/02 skipped) | Thu 11/02 (does not skip Carnaval) |
| Confirmed Tue 02/02/2027, 5 days, TJSP | 4th day is 10/02 (reduced hours), not protracted → **Wed 17/02/2027** | — (18/02 before this rule) |

The rule was followed as stated; the differences come from TJSP days Gemini's examples left out.

### F4: counting backwards from a hearing (rule `2026-12-04.4`)

Trigger `backward_from_event` (the hearing date). Rule: exclude the event day; step back day by day, skipping
weekends, holidays, days without court business, court suspensions and the Art. 220 recess; the Nth business day
reached is the last day to act. Skipping always moves the date **earlier**; the date is never moved later.

- Only procedural deadlines in business days, without doubling or an alternate trigger
  (`InvalidBackwardDeadline` otherwise).
- If the Nth day has reduced hours or an outage, it moves to the previous full business day with the warning
  `backward_boundary_moved_earlier` (**TODO(legal)**: Art. 224 §1º only protracts forward; the earlier date is kept).
- Every result has the warning `backward_deadline`. Without a court calendar, `court_calendar_missing` says the date
  may be LATER than the real one (a missing holiday moves a backward date later).
- The calendar is loaded from `DeadlineRequest::calendar_from()`, which reaches back before the event.

| Example | Fatal date |
| --- | --- |
| Hearing Thu 18/03/2027, 10 days, TJSP | **Thu 04/03/2027** (same as Gemini) |
| Hearing Thu 28/01/2027, 10 days, City of São Paulo | 25/01 and 20/01–20/12 skipped → **Fri 11/12/2026** (same as Gemini); statewide TJSP → Mon 14/12/2026 |
| Hearing Mon 15/02/2027, 3 days, TJSP | 3rd day 10/02 has reduced hours → **Fri 05/02/2027** |

Hearings create the four presets (docs/domain/hearings.md §1a).

### F3: the same act via DJEN and the portal (rule `2026-12-04.5`)

A procedural deadline whose trigger is `availability` or `publication` may carry an alternate portal trigger
(`intimation` or `tacit_electronic`; columns `alternate_trigger_kind`, `alternate_trigger_date`, both nullable). The
engine computes both and adopts the **earlier** fatal date (the primary on a tie). `calculation.channels` keeps both
dates and the warning `duplicate_channels` reads: "Duplicidade de canais (Tema 1.180 STJ × Res. CNJ 455/2022): data
mais cedo adotada (…). Data pelo outro canal: (…). Conferir certidão nos autos." Stored deadlines without an
alternate trigger are unchanged. The trigger is part of `DeadlineRequest`, so the publication import (#82) can fill it
when it matches a portal intimation to a DJEN publication.

Example (Gemini's, TJSP, 15 days): DJEN available Mon 08/03/2027 → **Thu 01/04/2027**; portal tacit Thu 18/03 →
Mon 12/04/2027; the DJEN date is adopted. Gemini gives 31/03 and 09/04 because it does not skip the TJSP's
Quinta-feira Santa (25/03).

### #104: STF and STJ (rule `2026-12-04.6`)

The férias themselves are court-calendar entries (court-calendar.md §9). The engine adds:

- **STF, trigger `publication`:** `stf_dj_do_dia`: "No STF, 'DJ do dia' é tratado como data de publicação (Res. STF
  700/2020, art. 3º); confirme a data de publicação na certidão do DJe." The form defaults STF deadlines to it.
- **STF, portal trigger:** `stf_personal_intimation` (Res. STF 700/2020 art. 3º §1º: a private lawyer's deadline runs
  from the DJe). The form and the store refuse a portal trigger at the STF unless "prerrogativa de intimação pessoal"
  is ticked (`personal_intimation`).
- **STF/STJ, a period touching 21–31/01 or 02–31/07:** `stf_collective_vacation` (Gemini's text: "Férias coletivas no
  STF (RISTF art. 105): prazos cíveis suspensos, mas prazos penais e urgentes correm normalmente — confira o calendário
  oficial do STF.") or `stj_collective_vacation` (RISTJ arts. 81 and 106).

RISTF art. 105: "Não correm os prazos nos períodos de férias e recesso, salvo as hipóteses previstas em lei ou neste
Regimento. § 1º Nos casos deste artigo, os prazos começam ou continuam a fluir no dia de reabertura do expediente."

| Example | Fatal date |
| --- | --- |
| STF, "DJ do dia" Tue 09/03/2027, 5 days | **Tue 16/03/2027** (same as Gemini) |
| STF, Gemini's H2: DJe divulgado Mon 08/03/2027 → published 09/03, 15 days | Semana Santa 24–26/03 skipped (Art. 62 II, rule `.7`) → **Fri 02/04/2027** (same as Gemini) |
| STF, published Tue 29/06/2027, 5 days | 30/06, 01/07, férias, 02/08, 03/08 → **Wed 04/08/2027** |
| STF, published Fri 18/12/2026, 5 days | recess and January férias → **Fri 05/02/2027** |
| STJ, published Tue 30/06/2026, 5 days | **Thu 06/08/2026** |

## 2c. Labour courts: the CLT comes first (#429, rule `2026-12-25.1`)

Decided on 2026-12-25: in the Justiça do Trabalho (every labour court and TRT, and the TST) the first source of a
procedural deadline is the CLT. The CPC supports it, or fills what the CLT does not say, through CLT art. 769 and CPC
art. 15. **No date changes.** Only the citations of the trail and the texts on screen change.

### Text read on 2026-12-25

From https://www.planalto.gov.br/ccivil_03/decreto-lei/del5452.htm (CLT) and
https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm (CPC):

- **CLT art. 769:** "Nos casos omissos, o direito processual comum será fonte subsidiária do direito processual do
  trabalho, exceto naquilo em que for incompatível com as normas deste Título."
- **CLT art. 774**, caput (Lei 2.244/1954): "Salvo disposição em contrário, os prazos previstos neste Título contam-se,
  conforme o caso, a partir da data em que for feita pessoalmente, ou recebida a notificação, daquela em que for
  publicado o edital no jornal oficial ou no que publicar o expediente da Justiça do Trabalho, ou, ainda, daquela em que
  for afixado o edital na sede da Junta, Juízo ou Tribunal."
- **CLT art. 775**, caput (Lei 13.467/2017): "Os prazos estabelecidos neste Título serão contados em dias úteis, com
  exclusão do dia do começo e inclusão do dia do vencimento." **§1º:** "Os prazos podem ser prorrogados, pelo tempo
  estritamente necessário, nas seguintes hipóteses: I - quando o juízo entender necessário; II - em virtude de força
  maior, devidamente comprovada." **§2º:** "Ao juízo incumbe dilatar os prazos processuais e alterar a ordem de
  produção dos meios de prova […]."
- **CLT art. 775-A**, caput (Lei 13.545/2017): "Suspende-se o curso do prazo processual nos dias compreendidos entre
  20 de dezembro e 20 de janeiro, inclusive." §1º keeps the courts working; §2º bars hearings and judgment sessions.
- **CPC art. 15:** "Na ausência de normas que regulem processos eleitorais, trabalhistas ou administrativos, as
  disposições deste Código lhes serão aplicadas supletiva e subsidiariamente."

### What the trail cites

The court is known only from its code: CNJ segment `J = 5` of the court code or of the case's CNJ number
(`CourtRef::is_labour_justice`; `5.00` is the TST). It is never guessed from text, and an unknown court keeps the CPC.
`src/support/deadlines/labour.rs` rewrites the trail of procedural deadlines, forward and backward:

| Other courts | Labour courts |
| --- | --- |
| Art. 219 CPC | Art. 775 CLT; Art. 219 CPC c/c art. 769 CLT |
| Art. 220 CPC | Art. 775-A CLT; Art. 220 CPC c/c art. 769 CLT |
| Art. 224, caput, CPC (start day, last day) | Art. 775 CLT; Art. 224, caput, CPC c/c art. 769 CLT |
| Arts. 216, 224 §§1º–2º and 231 CPC | the same article "c/c art. 769 CLT" |
| Lei 11.419, Lei 662, Lei 5.010, court calendar acts | unchanged |

Two warnings that name the recess (`court_calendar_missing`, `backward_deadline`) name art. 775-A in a labour court.
The doubling step keeps its own CPC article, without "c/c art. 769 CLT" (see below). The assistant's tool
`list_case_deadlines` now returns the distinct citations of the stored trail (`legal_basis`).

### The CLT against the count of the engine

Arts. 775 and 775-A say the same as CPC arts. 219, 220 and 224 caput: business days, first day out, last day in, no
counting from 20/12 to 20/01. The CLT does not define a business day (CPC art. 216 applies) and has no rule like CPC
art. 224 §1º (reduced hours, unavailable system), which the engine keeps applying through art. 769 (case 4 below).

These cases can give a different day in a labour court. The engine was **not** changed; each one is **TODO(legal)**.

The engine's date can be **later** than the right one (the risky direction):

1. **Art. 774 and the electronic citation.** Art. 774 counts from receipt of the notification. For a confirmed
   electronic citation the engine applies CPC art. 231 IX (the count starts on the 5th business day after the
   confirmation). Open: whether art. 231 IX and Res. CNJ 455/2022 art. 20 apply in labour courts.
2. **Art. 774 and juntada.** CPC art. 231 I–II start the count at the juntada of the AR or mandate. Under art. 774 it
   is the receipt. A juntada date typed as a `manual` start gives a later date.
3. **Doubling.** The TST's OJ 310 of the SBDI-1 refuses CPC art. 229 (co-parties) in labour procedure. The engine still
   doubles when the user picks it. For public bodies, Decreto-lei 779/1969 art. 1º III gives "o prazo em dôbro para
   recurso"; open: whether CPC art. 183 doubles their other acts in a labour court.
4. **Art. 775 §1º against CPC art. 224 §1º.** The engine postpones a start or end day with reduced hours or an
   unavailable system on its own. Art. 775 §1º extends a deadline when the court finds it necessary or on proven force
   majeure. If that list leaves no room for art. 224 §1º through art. 769, the postponed date is too late.

The engine's date can be **earlier** than the right one:

5. **Art. 775 §§1º–2º.** A judge may extend or enlarge a deadline. The engine does not count it: someone sets the date of the
   decision by hand, and the trail cites art. 775 ([ADR 0097](../adr/0097-changing-a-deadline.md), #519).
6. **Decreto-lei 779/1969 art. 1º II** gives public bodies four times the period of CLT art. 841 before the hearing.
   There is no such doubling reason in the engine.
7. **Súmula 262, I, of the TST (notification on a Saturday).** The count starts on the next business day and runs from
   the one after. A consultation on a Saturday (`intimation`) already gives this; a `manual` or `publication` date on a
   Saturday counts one business day earlier.
8. **Súmula 262, II (TST collective vacations).** Appeal deadlines stop during the Justices' vacations. Only the days on
   the TST calendar are skipped.

OJ 310 and Súmula 262 were read from secondary sources only (the TST's pages did not load). Check the official text
before building anything on them.

### Stored calculations and the review flow

Stored calculations keep their version and citations. The version bump fills nobody's list: a recalculation is proposed
only after a court calendar change, only when the **fatal date** differs (`propose` in
`src/models/deadline_review.rs`); publication reviews start from a changed publication (`content_sha256`). Nothing
compares rule versions, so no change to the flow was needed
(`tests/court_calendar/labour.rs`).

## 3. Persistence, service and UI

- **Migration** `2026_12_03_000300` adds these columns to `deadlines`, all nullable or defaulted: `trigger_kind`, `trigger_date`, `length`, `unit`, `doubled_reason`, `court_ref`, `calculation` (jsonb: trail, warnings, rule_version), and `soft_offset_days` (default 2). Existing columns stay. `availability_date` and `publication_date` are filled from the calculation.
- **Service:** `models::deadline::create_deadline_for_case(&case, &actor, NewDeadline)` loads the per-court calendar (`court_calendar(firm_id, &court, trigger_date)`, #25), runs the engine, stores the deadline and its trail, and logs `deadline.created` to `activity_log`. It sets `workflow_status` to `triage` (no assignee) or `assigned` (#29). Completion goes through the work workflow; see `deadline-workflow.md`.
- **Routes** (authenticated; every query is scoped by `firm_id`):

| Route | Purpose | Permission |
| --- | --- | --- |
| `GET /erp/juridico/prazos` | Open deadlines sorted by fatal date. Highlights overdue, due today, and due within the next 5 business days (`America/Sao_Paulo`). Filters by assignee, case and workflow step (#29). | `law.cases.view` |
| `GET /erp/juridico/prazos/novo` | Creation form. Lists the firm's cases except closed or archived ones. | `law.cases.manage` |
| `POST /erp/juridico/prazos` | Store the deadline. The case must belong to the firm (otherwise 404). The assignee must be an active member of the firm (otherwise a validation error). | `law.cases.manage` |
| `GET /erp/juridico/prazos/calculo` | JSON live preview of the trail. Read-only. Another firm's case returns 404. | `law.cases.manage` |
| `POST /erp/juridico/prazos/{id}/conclusao` | Since #29: the double-check that approves a filed deadline and marks it cumprido; the filer can't do it. Another firm's deadline returns 404. See `deadline-workflow.md`. | `law.deadlines.double_check` |

- `ErpLayout` has a "Prazos" link under Jurídico. The case dossier page is untouched (#23).

### Deadlines from publications (#27)

The publications inbox creates deadlines through `create_deadline_for_case` with `trigger_kind = availability` and the publication's availability date as `trigger_date`; each one is linked in `publication_deadlines`. See `docs/domain/publications.md`.

If the source later cancels or changes that publication, each open deadline created from it gets a publication review: a lawyer keeps it, recalculates it with a confirmed trigger date, or cancels it (`cancelled_at`). A deadline is open while `completed_at` and `cancelled_at` are both null. See `docs/domain/publication-reviews.md` (#91).

## 4. Known limits

- Court-specific days come from the court calendar (#25): TJSP 2026–2027 is complete; TRT2 is partial and TRF3 has suggestions only, so their results keep the `court_calendar_missing` warning. When a calendar entry changes, affected open deadlines get a pending review on the Prazos page; the fatal date never changes without a user accepting it ([court-calendar.md §5](court-calendar.md)).
- Physical-record triggers (juntada do mandado / AR, Art. 231 I–IV and VIII) are not modelled separately. Use `manual` with the start day.
- Hour-based deadlines (CC Art. 132 §4º) and procedural deadlines in months or years are not supported.
- Dates before 2003 trigger a warning, because the national holiday list follows Lei 10.607/2002.

## 5. TODO(legal)

1. **Art. 224 §1º mid-period:** confirm that a day with reduced hours or a system outage *inside* the period counts as a business day, so that only start and end days are postponed.
2. **Art. 231 V × Art. 224 caput:** the engine counts from the first business day after the consultation or tacit date (earlier reading). The literal combined reading would start one business day later. Confirm.
3. **Tacit electronic intimation (Lei 11.419 Art. 5º §3º):** does a 10th day that falls on a non-business day, or inside the recess, shift? The engine does not shift it (earlier date). Domicílio Judicial Eletrônico specifics are pending spike #7.
4. **Carnaval, Holy Week and other Art. 62 days for courts outside the Justiça Federal and the higher courts:** state courts (e.g. TJSP) and regional labour courts (TRT). Since #98 the engine applies Art. 62 to J = 4 and to the STJ, TST, TSE and STM; the others depend on their court calendar (#25). Whether Art. 62 binds the regional labour courts stays open (court-calendar.md L2).
5. **CC Art. 132 §1º:** does "feriado" include Saturdays and Sundays, and does the extension apply to *decadência*? The engine extends and shows the nominal date in a warning. Since #98, only judicial substantive deadlines walk through **court-specific** days (Art. 975 §1º CPC, expressly for the rescisória; case law for the others, e.g. the MS); extrajudicial ones extend only past weekends and civil holidays. Open: whether Art. 975 §1º extends every filing deadline, and whether every seeded civil-holiday mark matches the law of each place it covers (since rule `2026-12-03.10` a marked entry extends an extrajudicial deadline).
6. **Substantive deadlines ending in the recess:** for example, case-law extensions for filing deadlines (MS 120 days). Currently a warning only.
7. **Court suspensions (`DeadlineSuspension`, spike L4):** confirm that they suspend counting without affecting the Art. 224 §2º publication date, as the engine models the Art. 220 recess.
8. **Doubling exceptions:** the engine never infers them and always warns. A lawyer should confirm the warnings' wording for Arts. 180 §2º, 183 §2º, 186 §4º and 229 §§1º–2º, and the two exclusions that rest on case law only (#98): no Fazenda doubling in concentrated constitutional review, and no Art. 229 doubling in the Juizados Especiais.
9. **Art. 231 IX** (electronic citation, Lei 14.195/2021): implemented in #98 with the earlier reading (the 5th business day is the first counted day) and a warning. Confirm the reading, and whether Art. 220 recess or court-suspension days count among the 5 business days (the engine counts them, which is earlier).
10. **Backward counting landing on reduced hours or an outage (#103, F4):** the engine moves the date to the previous full business day (never later). Confirm.
11. **I5, the 4th business day (#103):** never protracted, even with reduced hours or an outage. Confirm.
12. **STF and Lei 5.010/1966 Art. 62 (#104):** resolved by #81 round 2 H4 and applied since rule `2026-12-04.7`; the STF 2027 holiday suggestions were removed because code covers them. Open: STF closures outside Art. 62 in 2027 (e.g. Corpus Christi, Dia do Servidor) wait for the STF's 2027 act; without them a date can be one day earlier than the real one (safe direction).
13. **RISTJ wording (#104):** arts. 81 and 106 were read from secondary sources; the STJ's official text could not be fetched.
14. **Ação rescisória ending in the férias (#104):** Art. 975 §1º CPC: "Prorroga-se até o primeiro dia útil imediatamente subsequente o prazo a que se refere o caput, quando expirar durante férias forenses, recesso, feriados ou em dia em que não houver expediente forense." The STF/STJ férias are seeded as `deadline_suspension`, which does not extend a substantive deadline, so a rescisória ending in the férias keeps the earlier date. Whether superior-court férias are "férias forenses" for Art. 975 §1º stays open.
15. **Labour courts (#429, §2c):** whether CPC art. 231 IX and Res. CNJ 455/2022 art. 20 apply to a confirmed electronic
    citation against CLT art. 774; juntada triggers against art. 774; CPC art. 224 §1º against CLT art. 775 §1º; CPC arts. 183 and 229 doubling (OJ 310 SBDI-1,
    Decreto-lei 779/1969 art. 1º II–III); Súmula 262 of the TST for Saturdays and the TST's collective vacations.

## 2d. Criminal procedure (#519, rule `2026-12-25.3`)

Decided in [ADR 0098](../adr/0098-criminal-deadlines-and-the-calendar-of-a-case.md). `kind = criminal`, unit `days`. The
texts are quoted in [legal-references.md](legal-references.md#criminal-deadlines-519).

| Step | Rule | Article cited |
| --- | --- | --- |
| Day of the notice | Gazette: the first working day after availability. Portal: the consultation, or the 10th day after sending. Otherwise the day of the notice, hearing or knowledge, typed by hand | Lei 11.419 arts. 4 §3 and 5; CPP art. 798 §5 |
| Start | The day of the notice is left out. The first counted day is the first working day after it | CPP art. 798 §1; Lei 11.419 art. 4 §4; Súmula 310 STF |
| Count | Every calendar day, weekends and holidays included | CPP art. 798 caput |
| 20/12 to 20/01 | Not counted only when the person answered that no exception applies | CPP art. 798-A |
| End | A last day without court work moves to the next working day | CPP art. 798 §3; Lei 1.408/1951 art. 3 |
| Unavailable system on the last day | Moves to the next working day | Lei 11.419 art. 10 §2 |
| Doubling | Public defender only | LC 80/1994 arts. 44 I, 89 I, 128 I |

**Refused:** business days; the doublings of CPC arts. 180, 183 and 229; the confirmed electronic citation (Lei 11.419 art. 6
excepts criminal procedure); counting back from a hearing.

**The second date next to the gazette** may be an intimation in a portal or the day of the notice (`manual`). A citation confirmed
in the Domicílio is that day (`AlternateTrigger::for_kind`). Civil deadlines have no `manual` second date.

**`recess_rule`:** `suspended`, `custody` (art. 798-A, I), `maria_da_penha` (II), `urgent` (III, which needs a reasoned
order: warning). NULL means nobody answered, and then the earlier date is used.

The forms (new deadline, correction, publication) do not save while the answer is missing and the days matter. The review of a
changed publication and a proposal of the calendar have no question: they keep the answer the deadline has. If it has none and the
new days meet 20/12 to 20/01, they use the earlier date, and the deadline shows `criminal_recess_unanswered` until somebody answers
in "Corrigir" (`tests/deadline_changes/criminal_reviews.rs`).

**Open questions, `TODO(legal)`.** Each one keeps the earlier date and shows a warning:

1. `criminal_end_meets_suspension`: the last day is a day without court work just before 20/12 (such as Saturday 19/12), and
   the time is suspended. Does it end on the next working day inside the suspension, or after 20/01? Until this is clear it ends on
   the next weekday that is no holiday, Mon 21/12, also when the calendar of the court has a recess from 20/12 to 06/01.
2. `criminal_end_not_moved`: the last day falls in the recess of the court while the time runs (an exception applies), or on a
   day with reduced hours. Does CPC art. 224 §1 apply through CPP art. 3?
3. `criminal_court_suspension`: does an act of the court that suspends deadlines reach the criminal ones?
4. `criminal_defender_doubling`: does an appointed lawyer (*defensor dativo*) or a law school office have doubled time in
   criminal procedure?
5. The procedures of the ECA count calendar days too, with no doubling for the Fazenda Pública and the Ministério Público (Lei
   8.069/1990 art. 152 §2). ActaZ has no area and no count for them. In an ECA case the civil count is too late.
   Until this is answered, `kind_against_area` warns when an organ or a court of the case or of the act names "infância".
6. Substantive criminal periods, such as the six months of the *queixa*, include the start day (CP art. 10). ActaZ does not
   count them: the substantive kind leaves the start day out and warns in a criminal case.

### Worked examples (`tests/deadline_engine/criminal.rs`, `tests/criminal_deadlines/`)

| Facts | Count | Fatal |
| --- | --- | --- |
| Published Mon 01/02/2027, 10 days | 02 to 11/02, Carnival inside | Thu **11/02/2027** (civil count: 17/02) |
| Published Mon 14/12/2026, 10 days, accused in custody | 15 to 24/12 | Thu **24/12/2026** |
| The same, no exception | 15 to 19/12 (5), 21 to 25/01 (10) | Mon **25/01/2027** |
| Available Thu 10/12/2026, 5 days | published Fri 11/12; 14 to 18/12 | Fri **18/12/2026** |
| Published Mon 14/12/2026, 5 days, no exception, TJSP | 15 to Sat 19/12; the next working day is in the suspension (question 1) | Mon **21/12/2026** |
| Sent to the portal Wed 03/03/2027, 5 days | tacit on Sat 13/03; Mon 15 to 19/03 | Fri **19/03/2027** |
| Published Mon 05/07/2027, 4 days, TJSP | 06 to 09/07, a holiday of the state | Mon **12/07/2027** |
| Published Wed 07/07/2027, 2 days, at the STJ with a number of the TJSP | 08 and 09/07 | Fri **09/07/2027** |
| Published Thu 21/01/2027, 5 days, on appeal in a case from Santos | 22 to 26/01; the holiday of Santos does not count | Tue **26/01/2027** |
| Citation confirmed in the Domicílio Mon 01/03/2027, 10 days | 02 to 11/03 | Thu **11/03/2027** |
| Available Fri 05/03/2027, 5 days, and a citation confirmed Sat 06/03 | from the citation, 08 to 12/03; from the gazette 15/03 | Fri **12/03/2027** |

`tests/criminal_deadlines/examples.rs` has the 17 examples of the review of #519, each counted by hand.

**Kind against the area** (`models::deadline_kind_check`). The warning `kind_against_area` depends on the case: a criminal case
with a civil or a substantive count, a case without an area with a civil count, and a criminal count in a case of another
area. A civil count also has it when an organ or a court of the case or of the act names "infância" (question 5). The warning is worked
out again whenever a deadline is counted again. It says that the right date may be earlier only where that is true: not for a count back from a hearing.

## 2e. Templates (#519)

"Modelo" in "Novo prazo" fills in kind, length and title; it never picks a date. Each article was read on 2026-12-25.

| Template | Length | Article |
| --- | --- | --- |
| Contestação | 15 business days | CPC art. 335 |
| Réplica | 15 business days | CPC arts. 350 and 351 |
| Apelação; agravo de instrumento | 15 business days | CPC art. 1.003 §5 |
| Contrarrazões de apelação | 15 business days | CPC art. 1.010 §1 |
| Embargos de declaração | 5 business days | CPC art. 1.023 |
| Resposta à acusação | 10 days | CPP art. 396 |
| Apelação (criminal) | 5 days; reasons in 8, or 3 for a contravenção (art. 600) | CPP art. 593 |
| Embargos de declaração (criminal) | 2 days | CPP arts. 382 and 619 |

The civil ones are not offered in a labour court, whose appeals are in the CLT. In the Juizado Especial Criminal an appeal has
10 days and embargos 5 (Lei 9.099/1995 arts. 82 §1 and 83 §1). In the Juizado Especial Cível the recurso inominado and its answer
have 10 business days (arts. 12-A, 42 and 42 §2). The hints of the templates say so. "Resposta à acusação" starts from the
citation (`manual`), never from the gazette.
