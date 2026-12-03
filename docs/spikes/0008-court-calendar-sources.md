# Spike 0008: Court holiday and suspension data sources

- **Issue:** #8 (label `needs-legal-review`)
- **Status:** Research complete. Legal review pending.
- **Date of research:** 2026-12-02. Every source below was checked on this date unless it says otherwise.
- **Feeds into:** #24 (deterministic deadline engine, being built in parallel) and #25 (per-court calendar, which implements the data model in §7).

> This document is research input, not legal advice. Each rule that ActaZ will compute is quoted from the official text where we could reach it. Where we could not, it is marked **Not confirmed**. Open legal questions are collected in §10 as `TODO(legal)`.

## 0. Summary

1. **Code can only safely compute a small national layer.** That layer is weekends plus the fixed-date national holidays: Law 662/1949 as amended by Law 10.607/2002, Law 6.802/1980, and **Law 14.759/2023 (20 November)**. The 20 November holiday is missing from the #24 prompt's list of statutes (see §9). Everything else varies by court: Carnaval, Holy Week, Corpus Christi, 11/08, 01/11, 08/12, recess, "bridge" days, and state and municipal holidays.
2. **The Law 5.010/1966 Art. 62 holidays belong only to the federal justice (segment J=4).** They are not national. Applying them to TJSP would wrongly skip, for example, Holy Wednesday (01/04/2026) and 11/08, which TJSP does **not** observe in its 2026 calendar. Skipping a day the court actually works makes the computed deadline **later** than the real one. That is the unsafe direction.
3. **Every in-scope court publishes its calendar, but none of them offers a documented, supported API.**
   - **TJSP** has undocumented, unauthenticated JSON endpoints behind its "Suspensão de Prazos e Expediente" page. Each row names its source act. This is the best source found.
   - **TRT2** publishes a TYPO3 calendar, where scope and the source portaria sit in each event's text.
   - **TRF3** publishes PDFs and portarias. Its servers were unreachable from our network during this spike.
4. **Third-party datasets are not trustworthy for deadline math.** BrasilAPI labels Carnaval and Corpus Christi as `national`, and its SP "state" holiday is 25/01, which is the São Paulo city anniversary, not the state's 9 July. Nager.Date marks Corpus Christi as a nationwide public holiday.
5. **Not every calendar entry means "skip this day".** The model in §7 separates these effects:
   - **Not counted:** holidays, days without court business, deadline suspensions.
   - **Protraction on the start or end day only:** partial hours and qualifying system outages (CPC Art. 224 §1).
   - **No effect on deadlines (informational):** for example, a suspension of in-person service only.

   An outage must never be modelled as a day that is skipped in the middle of a count.
6. **Unscheduled events can be retroactive.** One example is CNJ Portaria Presidência 551 of 13/11/2026, which suspended deadlines nationwide on 12 and 13/11/2026 because of a Microsoft 365 outage. Most late information only makes ActaZ's date *earlier* than the real one, which is safe. The dangerous case is when a court **removes or moves** a non-working day, for example TJSP moving Dia do Servidor from 28/10 to 30/10/2026. Those changes must reach ActaZ quickly (§6).

## 1. Legal framework (verified text)

All quotes come from the compiled text on planalto.gov.br unless noted. Accents were restored where the page encoding was broken.

### 1.1 Código de Processo Civil (Law 13.105/2015)

Source: <https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm> (official, checked 2026-12-02). No amendment notes appear on these articles.

- **Art. 216:** "Além dos declarados em lei, são feriados, para efeito forense, os sábados, os domingos e os dias em que não haja expediente forense."
  This is what turns every court-declared "suspensão do expediente" (bridge days, closures) into a forensic holiday.
- **Art. 219:** "Na contagem de prazo em dias, estabelecido por lei ou pelo juiz, computar-se-ão somente os dias úteis." Sole paragraph: "O disposto neste artigo aplica-se somente aos prazos processuais."
- **Art. 220, caput:** "Suspende-se o curso do prazo processual nos dias compreendidos entre 20 de dezembro e 20 de janeiro, inclusive."
  §1 keeps judges and staff working during that period, "ressalvadas as férias individuais e os feriados" (paraphrased by the fetch tool; check before quoting). §2 bars hearings and trial sessions during the period.
- **Art. 221:** suspends a deadline when an obstacle is created against a party, and the deadline resumes for the time that remained. The sole paragraph adds suspension during court self-composition programmes (paraphrase).
- **Art. 224:**
  - Caput: "Salvo disposição em contrário, os prazos serão contados excluindo o dia do começo e incluindo o dia do vencimento."
  - §1: "Os dias do começo e do vencimento do prazo serão protraídos para o primeiro dia útil seguinte, se coincidirem com dia em que o expediente forense for encerrado antes ou iniciado depois da hora normal ou houver indisponibilidade da comunicação eletrônica."
  - §2: "Considera-se como data de publicação o primeiro dia útil seguinte ao da disponibilização da informação no Diário da Justiça eletrônico."
  - §3: "A contagem do prazo terá início no primeiro dia útil que seguir ao da publicação."
- **Art. 1.003 §6**, as worded by Law 14.939/2024 (<https://www.planalto.gov.br/ccivil_03/_ato2023-2026/2024/lei/l14939.htm>, official): "O recorrente comprovará a ocorrência de feriado local no ato de interposição do recurso, e, se não o fizer, o tribunal determinará a correção do vício formal, ou poderá desconsiderá-lo caso a informação já conste do processo eletrônico."
  **Design consequence:** each local calendar entry should carry its source act and document, so a lawyer can attach it to an appeal.

### 1.2 National holidays

| Date | Statute | Verified text | Source (checked 2026-12-02) |
| --- | --- | --- | --- |
| 01/01, 21/04, 01/05, 07/09, 02/11, 15/11, 25/12 | Law 662/1949 Art. 1, worded by Law 10.607/2002 | "São feriados nacionais os dias 1º de janeiro, 21 de abril, 1º de maio, 7 de setembro, 2 de novembro, 15 de novembro e 25 de dezembro." | <https://www.planalto.gov.br/ccivil_03/leis/l0662.htm>; <https://www.planalto.gov.br/ccivil_03/leis/2002/l10607.htm> |
| 12/10 | Law 6.802/1980 Art. 1 | "É declarado feriado nacional o dia 12 de outubro, para culto público e oficial a Nossa Senhora Aparecida, Padroeira do Brasil." | <https://www.planalto.gov.br/ccivil_03/leis/l6802.htm> |
| **20/11** | **Law 14.759/2023 Art. 1** (21/12/2023, DOU 22/12/2023) | "Fica declarado feriado nacional o dia 20 de novembro, para a celebração do Dia Nacional de Zumbi e da Consciência Negra." | <https://www.planalto.gov.br/ccivil_03/_ato2023-2026/2023/lei/l14759.htm> |

**No federal statute makes Carnaval, Good Friday or Corpus Christi a national holiday.** Law 9.093/1995 sets the other categories (<https://www.planalto.gov.br/ccivil_03/leis/l9093.htm>, official):

- **Art. 1 (civil holidays):**
  - I: "os declarados em lei federal"
  - II: "a data magna do Estado fixada em lei estadual"
  - III: the municipal centenary days (added by Law 9.335/1996)
- **Art. 2 (religious holidays):** "São feriados religiosos os dias de guarda, declarados em lei municipal, de acordo com a tradição local e em número não superior a quatro, neste incluída a Sexta-Feira da Paixão."

So, outside the courts' own rules, Good Friday is legally a **municipal** religious holiday.

The São Paulo state Data Magna (9 July) comes from SP Law 9.497/1997. **Not confirmed:** we only reached the ALESP record through a search index (<https://www.al.sp.gov.br/repositorio/legislacao/lei/1997/compilacao-lei-9497-05.03.1997.html>). In any case, TJSP lists 9 July in its own calendar (§2.1).

### 1.3 Court-specific holidays defined by federal statute

- **Law 5.010/1966 Art. 62** (federal justice), from <https://www.planalto.gov.br/ccivil_03/leis/l5010.htm> (official):
  - Caput: "Além dos fixados em lei, serão feriados na Justiça Federal, inclusive nos Tribunais Superiores:"
  - I: "os dias compreendidos entre 20 de dezembro e 6 de janeiro, inclusive;"
  - II: "os dias da Semana Santa, compreendidos entre a quarta-feira e o Domingo de Páscoa;"
  - III: "os dias de segunda e terça-feira de Carnaval;"
  - IV, worded by Law 6.741/1979: "os dias 11 de agosto, 1º e 2 de novembro e 8 de dezembro."

  **The scope is the federal justice and the superior courts (J=4, plus STF, STJ, TST, etc.), not every court.**
- **Law 1.408/1951 Art. 5**, from <https://www.planalto.gov.br/ccivil_03/leis/1950-1969/l1408.htm> (official): "Não haverá expediente no Fôro e nos ofícios de justiça, no 'Dia da Justiça', nos feriados nacionais, na têrça-feira de Carnaval, na Sexta-feira Santa, e nos dias que a Lei estadual designar."
  The page shows no amendment or revocation note on Art. 5. **Not confirmed:** whether it is still in force, and whether it applies to every segment. See `TODO(legal)` L3.
- **Whether Art. 62 applies to the labour justice (J=5)** is not established by any text we read. TRT2's own calendar does show 01/11 ("Feriado do Dia de Todos os Santos em todos os órgãos que integram o TRT da 2ª Região") and a 20/12 to 06/01 recess (§2.3). See `TODO(legal)` L2.

### 1.4 Recess and the Art. 220 suspension: CNJ Res. 244/2016

atos.cnj.jus.br returned HTTP 403 to our fetcher. The text below comes from the TJES Corregedoria mirror at <https://www.tjes.jus.br/corregedoria/2016/09/16/resolucao-cnj-no-244-de-12092016/> (mirror, checked 2026-12-02).

- **Art. 1:** "Os Tribunais de Justiça dos Estados poderão suspender o expediente forense, configurando o recesso judiciário no período de 20 de dezembro a 6 de janeiro, garantindo atendimento aos casos urgentes, novos ou em curso, por meio de sistema de plantões."
- **Art. 2:**
  - Caput: the recess suspends "não apenas do expediente forense, mas, igualmente, dos prazos processuais e da publicação de acórdãos, sentenças e decisões, bem como da intimação de partes ou de advogados…"
  - §1: "O período equivalente ao recesso para os órgãos do Poder Judiciário da União corresponde ao feriado previsto no inciso I do art. 62 da Lei 5.010/66…"
- **Art. 3:**
  - Caput: "Será suspensa a contagem dos prazos processuais em todos os órgãos do Poder Judiciário, inclusive da União, entre 20 de dezembro a 20 de janeiro, período no qual não serão realizadas audiências e sessões de julgamento, como previsto no art. 220 do Código de Processo Civil, independentemente da fixação ou não do recesso judiciário…"
  - Sole paragraph: "O expediente forense será executado normalmente no período de 7 a 20 de janeiro, inclusive, mesmo com a suspensão de prazos, audiências e sessões…"

**Consequence:** in the 7 to 20 January window the court is open, so those days are business days, but counting is suspended. #24 handles that window as the Art. 220 rule. **Calendar data must not duplicate it as "non-working".** TJSP's feed does list "07/01/2026 a 20/01/2026 – suspensão dos prazos processuais" (§2.1), so the importer has to drop or recognise those rows.

### 1.5 System unavailability

- **Law 11.419/2006**, from <https://www.planalto.gov.br/ccivil_03/_ato2004-2006/2006/lei/l11419.htm> (official):
  - Art. 4 §3: "Considera-se como data da publicação o primeiro dia útil seguinte ao da disponibilização da informação no Diário da Justiça eletrônico."
  - Art. 4 §4: "Os prazos processuais terão início no primeiro dia útil que seguir ao considerado como data da publicação."
  - Art. 5 §3: tacit intimation after "10 (dez) dias corridos contados da data do envio da intimação".
  - Art. 10 §1: filings are timely "até as 24 (vinte e quatro) horas do último dia".
  - Art. 10 §2: "se o Sistema do Poder Judiciário se tornar indisponível por motivo técnico, o prazo fica automaticamente prorrogado para o primeiro dia útil seguinte à resolução do problema."
- **CNJ Res. 185/2013 (PJe)**, from the TJES mirror at <https://www.tjes.jus.br/corregedoria/2016/09/14/resolucao-cnj-no-185-de-18122013/> (mirror; the page shows no consolidation date):
  - Art. 9 defines unavailability as the lack of "consulta aos autos digitais", "transmissão eletrônica de atos processuais" or "acesso a citações, intimações ou notificações eletrônicas".
  - Art. 10 §2: every unavailability "será registrada em relatório de interrupções de funcionamento acessível ao público no sítio do Tribunal". The report must include the start and end date, hour and minute, and the services affected.
  - Art. 10 §3: the report is "assinado digitalmente e com efeito de certidão" and must be available "preferencialmente em tempo real ou, no máximo, até às 12h do dia seguinte".
  - Art. 11, caput: "Os prazos que vencerem no dia da ocorrência de indisponibilidade de quaisquer dos serviços referidos no art. 8º serão prorrogados para o dia útil seguinte, quando: I – a indisponibilidade for superior a 60 (sessenta) minutos, ininterruptos ou não, se ocorrida entre 6h00 e 23h00; ou II – ocorrer indisponibilidade entre 23h00 e 24h00."
  - Art. 11 §1: outages between 0h and 6h, and outages on holidays and weekends, have no effect.
  - Art. 11 §2: special rules apply to deadlines fixed in hours.
  - Art. 11 §3: the extension "será feita automaticamente pelo sistema PJe".

  The resolution was later amended by Res. 242/2016, 245/2016, 281/2019, 320/2020, 335/2020, 469/2022, 529/2023 and 656/2025, according to a search-index snippet of the CNJ compiled PDF at <https://atos.cnj.jus.br/files/compilado1333052025112469245e9143629.pdf> (403 to our fetcher). **Not confirmed:** whether Arts. 9 to 11 still read as above.
- **CNJ Res. 455/2022** (Portal de Serviços, DJEN, Domicílio): original text in DJe-CNJ nº 101/2022 of 02/05/2022, read from the STJ clipping PDF <https://stj.jus.br/internet_docs/biblioteca/clippinglegislacao/Res_455_2022_CNJ.pdf> (official copy, checked 2026-12-02).
  - Art. 6 repeats the three-service definition, including access "diretamente ou por meio de API/webservice".
  - Art. 7 §2 and §3 require an interruption report on the Portal "no máximo, até 12 (doze) horas após sua constatação".
  - Art. 8, caput: "Os prazos que vencerem no dia da ocorrência de indisponibilidade de quaisquer dos serviços referidos no art. 6º serão prorrogados para o dia útil subsequente, quando: I – a indisponibilidade for superior a 60 (sessenta) minutos, ainda que não de forma ininterrupta, desde que tenha ocorrido entre as 6 (seis) horas e 23 (vinte e três) horas; e II – ocorrer qualquer indisponibilidade entre as 23 (vinte e três) e 24 (vinte e quatro) horas."
    The original text joins I and II with **"e"**, where Res. 185 used "ou". See `TODO(legal)` L6.
  - Art. 8 §1: night, holiday and weekend outages "não produzirão qualquer efeito".
  - Art. 9: planned unavailability must be announced at least 5 days ahead.
  - Art. 28 revokes Res. 234/2016. It does not mention Res. 185/2013.

  Later amendments to Res. 455 were not reviewed (**Not confirmed**).

**Consequences for the model:**

- An outage has **intraday timestamps** and a **service**.
- Its legal effect depends on the time window and on whether it falls on the **last day** (Res. 185/455) or on the start or end day (CPC Art. 224 §1).
- Each event comes with a **court certificate** (certidão).

### 1.6 CNJ guidance on publishing local calendars

Recomendação CNJ 44/2020 asks each court to publish an official act consolidating all local holidays under a "feriados locais" link on its home page. It also asks for the next year's calendar to be published "até o dia 19/12" each year, with later updates allowed.

Source: a Migalhas article at <https://www.migalhas.com.br/quentes/338168/cnj--tribunais-devem-disponibilizar-calendario-de-feriados-locais-em-sites> (secondary, checked 2026-12-02). **Not confirmed** against atos.cnj.jus.br (403). The article gives two different dates for the recommendation.

No format is prescribed, so PDFs and HTML pages satisfy it. That explains why none of the courts we looked at offers a documented API.

## 2. How each in-scope court publishes its calendar

### 2.1 TJSP (CNJ J=8, TR=26)

The TR code is consistent with Res. CNJ 65/2008 Art. 1 §5, which numbers state courts 01–27 in alphabetical order of the states (TJES mirror <https://www.tjes.jus.br/corregedoria/2016/09/14/resolucao-cnj-no-65-de-16122008/>). It is also corroborated by TJSP's own SEI numbers in the feed below, for example "SEI nº 2026/8.26.000003216.4".

**Annual act.** A Provimento of the Conselho Superior da Magistratura (CSM) lists the statewide days without court business:

- **Prov. CSM 2.813/2025** covers 2026 and was published in DJE on 25/11/2025. It was later changed by **Prov. CSM 2.845/2026**, which moved Dia do Servidor from 28/10 to **30/10/2026**.
- **Prov. CSM 2.850/2026** covers 2027 and was published in DEJESP on 17/11/2026.

Sources:
- Official: TJSP's JSON feed below.
- Secondary: the republications at <https://cnbsp.org.br/2025/11/25/dje-csm-divulga-provimento-n-2813-2025-que-dispoe-sobre-a-suspensao-do-expediente-forense-no-exercicio-de-2026/> (still shows the stale 28/10) and <https://portaldori.com.br/2026/11/18/feriados-forenses-em-2027-tjsp-provimento-csm-no-2850-2026-dispoe-sobre-a-suspensao-do-expediente-forense-no-exercicio-de-2027-e-da-outras-providencias/>.

**Recess.** Both provimentos set the forensic recess at 1–6 January and 20–31 December under RITJSP Art. 116 §2. They also schedule a late opening on Ash Wednesday, with public service starting at 13h. That late opening is a **partial-hours** example.

**Web page.** <https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ExpedienteForense> (official) offers a municipality picker plus a year, and shows two tables: "Feriados" (Data, Descrição) and "Suspensões" (Data, Descrição, DJE). The page's JavaScript loads them from:

- `POST /AutoComplete/ListarMunicipios` with `texto=…`. It returns, for example, `[{"Codigo":7066,"Descricao":"São Paulo"}]` or `[{"Codigo":6612,"Descricao":"Campinas"}]`.
- `GET /CanaisComunicacao/Feriados/PesquisarFeriados?nomeMunicipio=…&codigoMunicipio=…&ano=YYYY`, which returns `{"data":[{"Descricao","DataFeriado":"/Date(epoch)/","Data":"dd/MM/yyyy"}]}`.
- `GET /CanaisComunicacao/Feriados/PesquisarSuspensoes?…`, which returns `{"data":[{"Descricao","Data":"dd/MM/yyyy[ a dd/MM/yyyy]","DataInicial","DataFinal","DJE"}]}`.

We called these endpoints with `curl` on 2026-12-02. They need no authentication, and robots.txt does not disallow `/CanaisComunicacao`. Observations:

- **Statewide and municipal entries come back together.** For São Paulo 2026 there are 19 holiday rows: all the Prov. CSM 2.813/2025 dates, each with the act named in its `Descricao`, plus "FUNDAÇÃO DA CIDADE DE SÃO PAULO" on 25/01/2026. Campinas 2026 adds "NSA SRA DA CONCEIÇÃO – PADROEIRA" on 08/12/2026.
- **Amendments show up in the text**, for example "DIA DO SERVIDOR PÚBLICO (PROVIMENTO CSM Nº 2.813/2025) ALTERADO PELO PROVIMENTO CSM Nº 2845/2026." on 30/10/2026.
- **Suspensions are the most valuable part, and they are scoped below the comarca in free text.** São Paulo 2026 has 20 suspension rows. Examples:
  - Comunicado Conjunto 227/2026: "1ª, 2ª e 3ª Varas de Crimes Praticados Contra Crianças e Adolescentes da Comarca de São Paulo", 08–10/04/2026, because a UPJ was being set up.
  - CC 466/2026: "1ª a 9ª Varas Cíveis do Foro Regional I – Santana", 22–26/06/2026, for the SAJ → eproc migration.
  - CC 762/2026 and 801/2026: Núcleo da Justiça 4.0 units, October 2026.
  - CC 949/2026: the UPEFAZ unit, on 03/12 and 09–11/12 and 14–15/12/2026.
  - CNJ **Portaria Presidência 551 of 13/11/2026**, reproduced verbatim: "Fica suspensa, nos dias 12 e 13 de novembro de 2026, a contagem dos prazos processuais, em todo o território nacional, em razão da instabilidade dos serviços do Microsoft 365…". This one is **retroactive and national**.
- **Data quality issues:**
  - The `DJE` field is often a placeholder (`…/Download/pdf/Mensagem.pdf`), so the citation is usually just the act number and date given in the text.
  - The recess rows appear twice.
  - The 07–20/01 Art. 220 window is listed as a "suspensão dos prazos processuais" row.
  - `DataFeriado` is a .NET `/Date(ms)/` value at 03:00 UTC, which is midnight in São Paulo. **Parse the `Data` string, not the epoch.**
- These endpoints are **undocumented and unsupported**. They can change without notice, and nothing grants a right to reuse the data in bulk. We found no terms of use for them.

**Physical-records suspensions** are on a separate HTML list at <https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ProcessosFisicos> (official). It is organised by comarca and unit and goes back to 2020. Example: "AGUAÍ – suspensão do expediente presencial e dos prazos dos processos físicos no dia 31 de julho de 2026". It also contains partial-hours entries, such as "ALTINÓPOLIS – suspensão do expediente presencial a partir das 10h50". There is a further page for second-instance suspensions at `/CanaisComunicacao/Feriados/Suspensao` (not reviewed).

**Outages** are listed at <https://www.tjsp.jus.br/Indisponibilidade> (official) as an HTML list, 10 per page. Each item opens a notice, `/Indisponibilidade/Comunicado?codigoComunicado=N`, that cites "artigo 8º da Resolução TJSP nº 551/2011, artigo 3º do Provimento nº 87/2013 da Presidência do TJSP, artigo 3º do Provimento CG Nº 26/2013". Examples:

- Comunicado 84328: "o sistema EPROC apresentou Indisponibilidade, por tempo superior a 60 minutos, das 8h00 às 10h40 do dia 27/11/2026."
- Comunicado 83216: Microsoft-related e-SAJ authentication problems "por volta de 14h30 do dia 12/11/2026 … a partir de 10h30 do dia 13/11/2026".

The notices are free text, with no structured fields or feed. Note that TJSP is **migrating from e-SAJ to eproc** during 2026, so outage notices cover both systems.

### 2.2 TRF3 (CNJ J=4, TR=03)

The TR code follows from Res. 65/2008 Art. 1 §5, which numbers the TRFs 01–05 by region.

**Not confirmed: every TRF3 and JFSP host (`www.trf3.jus.br`, `web.trf3.jus.br`, `www.jfsp.jus.br`) timed out from our network on 2026-12-02, using both WebFetch and curl, several times.** Everything below comes from search-engine index snippets only and must be re-checked before seeding.

- **Calendar page:** <https://www.trf3.jus.br/seju/calendario-dos-feriados> links to yearly PDF calendars and the portarias behind them. Examples from the index:
  - `…/Feriados/2025/2026_-_calendario_de_feriados_-_at_25.06.2026.pdf`
  - `…/Feriados/2027/2027_calendario_de_feriados_de_2027-_atualiz_01.09.2026.pdf`
- **2026 tribunal calendar:** Portaria CATRF3R nº 48 of 29/08/2025, amended by Portaria CATRF3R nº 58/2026, which added a date for the Turma Regional in Mato Grosso do Sul. Index snippets mention Carnaval 16–17/02, 01–03/04, 11/08, extra days on 20/04 and 05/06/2026, and the Art. 62 I recess. Portaria CATRF3R 53/2026 reportedly suspended deadlines on 02/03/2026.
- **First-instance subsections in São Paulo:** the Diretoria do Foro publishes the municipal holidays per subseção:
  - **Portaria DFORSP 338/2026** (16/01/2026) at `https://www.jfsp.jus.br/documentos/subsecoes/assis/atos-normativos/Portaria_DFORSP_338-2026.pdf`
  - **Portaria DFORSP 342/2026**, which moved Catanduva's holiday from 08/08 to 10/08/2026: <https://web.trf3.jus.br/atos-normativos/atos-normativos-dir/Diretoria%20do%20Foro%20de%20S%C3%A3o%20Paulo/Portarias/2026/Portaria0342.htm>

  **The territorial unit for TRF3 is the subseção judiciária, not the comarca.**
- **Outages:** "Certidões de Suspensão de Prazos por indisponibilidade" at <https://www.trf3.jus.br/seti/indisponibilidade-dos-sistemas-judiciais-eletronicos> covers PJe first and second instance, SISJEF and PepWeb. There is also <https://www.trf3.jus.br/pje/suspensao-de-prazos-por-indisponibilidade-do-sistema-pje>, which cites Portaria PRES 79/2016. The certificates are individual PDFs that cite Law 11.419/2006 Art. 10 §2.
- **Machine-readable:** none found. Everything is PDF or HTML.

### 2.3 TRT2 (CNJ J=5, TR=02)

The TR code follows from Res. 65/2008 Art. 1 §5, which numbers the TRTs 01–24 by region.

**Calendar page:** <https://ww2.trt2.jus.br/servicos/agenda/feriados-e-suspensoes-de-expediente> (official; "Atualizado em 19/08/2026"). It is a TYPO3 `calendarize` year, month and day view. Its colour legend has four categories:

- national or state holiday and days without court business across the whole TRT2 jurisdiction
- municipal holiday and days without court business in specified units
- forensic recess
- local suspension of public service or court business ordered by a TRT2 Portaria, and deadline suspensions ordered by a portaria

The page's own notes say:

- "Os dias assinalados não significam necessariamente suspensão dos prazos processuais. Cada evento deve ser necessariamente consultado para que se verifique o órgão afetado pela suspensão de expediente e de prazo."
- "A partir de 2019, o calendário registra apenas as suspensões de expediente/suspensões de prazo determinadas por ato normativo do Tribunal."
- Outage-related suspensions are kept on a separate page.

In the month view for November 2026, the event scope sits in each event's `title` attribute. Examples:

- "Feriado do Dia da Consciência Negra em todos os órgãos que integram o TRT da 2ª Região"
- "Feriado religioso no Município de Itapecerica da Serra"
- "Fórum Trabalhista de São Caetano do Sul"

The day view for 17/11/2026 reads: "Suspensão do expediente presencial, do atendimento presencial ao público e das audiências na modalidade semipresencial e presencial agendadas e não realizadas no Fórum Trabalhista de São Caetano do Sul (Portaria n. 28/GP.CR, de 17 de novembro de 2026)." This suspends **in-person service only**. It does not say that deadlines are suspended.

**The territorial unit for TRT2 is the municipality or Fórum Trabalhista (building).** We found no ICS export: `?type=1334` returned HTTP 500 and `format=ics` returned 404. The page is HTML only.

**Annual act and the January 2027 suspension.** According to an OAB-SP letter (secondary; we saw only search-index snippets of <https://www.oabsp.org.br/jornaldaadvocacia/26-11-13-1425-trt-2-suspende-prazos-processuais-por-dois-dias-uteis-apos-o-recesso-forense>), the 2027 calendar is "Portaria GP nº 19, de 12 de agosto" 2026, with recess from 20/12/2026 to 06/01/2027. TRT2 reportedly suspended deadlines on 21–22/01/2027 after OAB-SP asked, but the decision was described as "deferiu parcialmente", so the exact scope is **Not confirmed**.

**Outages:** <https://aplicacoes8.trt2.jus.br/sis/indisponibilidade/consulta> (official). It offers a structured HTML query by service, month and year, going back to 2017, and lists planned monthly maintenance weekends. Each record gives the day, system, time range, cause and a "Certidão" link. Example: "Dia 01 de Dezembro – PJe – 1º Grau – De 11:10 às 13:55 – Indisponibilidade do serviço causada por falha em sistema do TRT". The page is HTML only, but its structure makes it easy to parse.

## 3. APIs and datasets

| Source | What it gives | Checked 2026-12-02 | Trust for deadline math |
| --- | --- | --- | --- |
| **BrasilAPI** `GET https://brasilapi.com.br/api/feriados/v1/2026` | National list. For 2026 it returns Carnaval (16 and 17/02) and Corpus Christi (04/06) with `"type":"national"`, plus Easter Sunday. Its source code (<https://github.com/BrasilAPI/BrasilAPI/blob/main/services/holidays/index.js>) has a state map whose only SP entry is `01-25` "Aniversário da Cidade de São Paulo". That is a municipal holiday, and the map omits the state's 9 July. | Low. Mislabels optional days as national and gets SP state data wrong. No citations. |
| **Nager.Date** `GET https://date.nager.at/api/v3/PublicHolidays/2026/BR` | Corpus Christi marked `Public`, `global: true`. Carnaval marked `Bank`/`Optional`. 9 July marked BR-SP. No court data. | Low to medium. No citations, no court layer. |
| **TJSP JSON endpoints** (§2.1) | Statewide and municipal holidays plus unit suspensions, with the act named in the text. | High for content, since it is the court's own data. Low for stability, since it is undocumented. |
| **TRT2 calendar HTML** (§2.3) | Events with scope and portaria in the text. | High for content. Must be scraped. |
| **TRF3 PDFs and portarias** (§2.2) | Yearly PDF plus portarias. | High for content. Manual transcription only. **Not confirmed** (unreachable). |
| **CNJ** | No public holiday or calendar API found. A search for a PDPJ-Br calendar service turned up nothing. The CNJ publishes its own yearly holiday portaria (Secretaria-Geral) for its own expediente. atos.cnj.jus.br returned 403. | n/a |
| **AASP "Feriados forenses" pages** (<https://www.aasp.org.br/produtos-servicos/expediente-forense/feriados-forenses-2026/>) | Bar association compilation of many courts. | Secondary. Useful for cross-checking, not as a legal source. Not reviewed in detail. |

**Conclusion:** no third-party dataset is authoritative or complete. ActaZ should not call any of them at runtime. Statute-backed national dates belong in code, and court data should come from the court's own publications with the act attached.

## 4. Comparison table

| Source | Coverage | Access | Machine-readable | Authority | Freshness | Main risk |
| --- | --- | --- | --- | --- | --- | --- |
| Statutes (planalto) | National fixed dates | Web | No (we encode them in code) | Primary law | Changes only by new law (e.g. 20/11 added in 2023) | Missing a new law. Mitigation: a yearly legal review. |
| Law 5.010 Art. 62 | Federal justice and superior courts | Web | No (code or seed) | Primary law | Stable since 1979 | Applying it to the wrong segment |
| CNJ resolutions and portarias | National rules; ad hoc national suspensions | atos.cnj.jus.br (403 to bots); republished by courts | No | Primary | Ad hoc, can be **retroactive** | Late discovery |
| TJSP JSON (`PesquisarFeriados`/`PesquisarSuspensoes`) | Statewide + municipal + unit suspensions | Unauthenticated GET | **Yes (undocumented JSON)** | Court's own data | Updated as acts are published | Endpoint change; unit scope only in free text; duplicates |
| TJSP ProcessosFisicos / Indisponibilidade | Physical-records suspensions; outages | HTML | No | Court | Same day (outage notices) | Free text |
| TRF3 calendar PDFs + DFORSP portarias | Tribunal + SP subseções | PDF/HTML | No | Court | Yearly + amendments | **Unreachable during spike**; PDF transcription errors |
| TRF3 outage certidões | PJe/SISJEF/PepWeb | PDF list | No | Court (certidão) | Per event | PDF only |
| TRT2 TYPO3 calendar | Whole TRT + municipal + fórum | HTML (title attributes) | Semi (scrapable) | Court | Updated as portarias are issued | HTML change; needs reading to judge deadline effect |
| TRT2 outage query | All services, per day, with times | HTML form | Semi (structured HTML) | Court (certidão) | Same day | HTML change |
| BrasilAPI / Nager.Date | National (+ some state) | JSON API | Yes | Third party, uncited | Unknown | **Wrong labels** (see §3) |
| AASP compilations | Many courts | HTML/PDF | No | Secondary | Yearly | Not a legal source |

## 5. Partial hours and outages in practice

- **Partial hours** (CPC Art. 224 §1): TJSP's Ash Wednesday rule (public service from 13h, under Prov. CSM 2.813/2025 Art. 2 and 2.850/2026 Art. 2) and TJSP Altinópolis "a partir das 10h50" (ProcessosFisicos). These affect only a deadline whose **start or end** day falls on that date. They do not remove the day from the count.
- **Outages:** the courts publish the interval and the service, and issue a certidão. Whether the interval qualifies is a rule-based judgement: more than 60 minutes between 6h and 23h, any outage between 23h and 24h, nothing at night or on holidays. Res. 185 and 455 apply it to deadlines **ending** that day, while CPC Art. 224 §1 mentions both the start and end days. TJSP's notices often state the qualification themselves ("por tempo superior a 60 minutos").

## 6. Unscheduled suspensions: how they are announced and how fast ActaZ needs them

**How they are announced:**

- **Court acts.** These are TJSP Comunicados Conjuntos and Portarias, TRT2 Portarias GP/CR, and TRF3 Portarias CATRF3R and DFORSP. They appear in the DJE and on the court pages above, usually **a few days to weeks ahead**; for example, TJSP's eproc training suspensions were announced ahead of time. Emergency closures (building problems, floods) are announced the same day.
- **CNJ national acts** can be **retroactive**. Portaria 551/2026 was signed on 13/11 and covered 12 and 13/11.
- **Outages** must be reported by the 12h of the next day (Res. 185 Art. 10 §3) or within 12 hours (Res. 455 Art. 7 §3). In practice TJSP and TRT2 publish them the same day.

**Which direction is safe.** In nearly every case, a missing entry makes ActaZ's fatal date **earlier** than the real one. That is conservative: the firm files early. The exceptions, where missing or late information makes ActaZ's date **later** (unsafe), are:

1. A non-working day that is **revoked or moved** after ActaZ recorded it. For example, TJSP moved Dia do Servidor from 28/10 to 30/10/2026, so a calendar holding the original 28/10 would skip a working day.
2. A wrong entry added by a user, such as the wrong date or the wrong unit.
3. A court-level rule applied to the wrong segment or unit. For example, Art. 62's Holy Wednesday or 11/08 applied to TJSP.

**Required responsiveness:**

- Re-check the calendar of every court that has an open deadline due in the next 5 business days **at least daily**.
- Recalculate and flag those deadlines (#25) whenever an entry is added, changed or revoked. Never change a fatal date silently.
- Process revocations and changes with the same priority as additions. They are the safety-relevant direction.

## 7. Data-model proposal for #25

### 7.1 Principles

- **Three layers, resolved together for each day.**
  1. **Code:** weekends and the national statutory holidays (Laws 662/1949, 10.607/2002, 6.802/1980, 14.759/2023), with citations and no database dependency.
  2. **Global reference data:** court catalogue, tribunal and unit entries, and CNJ national acts. ActaZ maintains it and seeds it for TJSP, TRF3 and TRT2.
  3. **Firm data:** entries a firm adds for itself, such as a vara closure that the global data does not have yet.
- **Entries are defined by their effect on the engine**, not only by a label (§7.4).
- **Append-only revisions.** An entry is never updated in place. A change creates a new revision; a revocation creates a revision with `status = revoked`. Every deadline calculation records the entry revisions it used (§7.6).
- **Provenance is mandatory.** Every entry needs a legal-basis citation (act, number, date, DJE date). Entries that make deadlines **later** (all except informational ones) should also require a source URL or an attached document. That document doubles as appeal evidence under CPC Art. 1.003 §6.

### 7.2 Court identification and `CourtRef`

From the CNJ number `NNNNNNN-DD.AAAA.J.TR.OOOO` (Res. 65/2008):

- `J` identifies the segment.
- `TR` identifies the tribunal (8.26 TJSP, 4.03 TRF3, 5.02 TRT2).
- `OOOO` identifies the **unit of origin**, which is the first-instance forum. It does not identify where the case is now.

A case on appeal is still numbered with its origin, so the current court and instance must be stored on the case (#23 adds `court`, `court_unit`, `district`, `instance`). The calendar must not derive them from the number.

**Proposed canonical text for #24's nullable `deadlines.court_ref`:** `"{J}.{TR}"` for the tribunal (e.g. `"8.26"`), optionally followed by `"/{court_unit_id}"` once #25 exists (e.g. `"8.26/412"`).

- `NULL` means the court is unknown. The engine uses national rules only and keeps the "calendar not configured" warning.
- #25 should add a nullable `court_unit_id` FK where it is needed, and treat the string as a denormalised snapshot that is kept in the calculation trail.

```rust
/// Proposed shape; #24 owns the final definition. TODO(#24)
pub struct CourtRef {
    pub segment: u8,                 // CNJ J (1..=9)
    pub tribunal: u8,                // CNJ TR (00..=99)
    pub unit_id: Option<i64>,        // #25 court_units.id (comarca/foro/subseção/fórum/vara)
    pub physical_records: bool,      // TJSP publishes physical-only suspensions; see TODO(legal) L5
}
```

### 7.3 Tables

All global tables have `firm_id NULL` (see §7.7). Columns are suggestions; #25 decides names and types.

**`courts`** (global reference)

- `id`
- `segment smallint` (J)
- `tribunal_code smallint` (TR)
- `acronym` (`TJSP`, `TRF3`, `TRT2`)
- `name`
- `state` (UF, nullable for multi-state courts; TRF3 covers SP and MS)
- `UNIQUE(segment, tribunal_code)`

**`court_units`** (global reference; hierarchical)

- `id`
- `court_id`
- `parent_id` (nullable)
- `kind` (`comarca` | `foro_regional` | `subsecao` | `forum` | `vara` | `upj` | `nucleo` | `turma` | `other`)
- `name`
- `municipality_ibge_code` (nullable)
- `cnj_origin_code` (OOOO, nullable)
- `active`

The kinds are needed because the evidence shows scope at each of these levels:
- TJSP: comarca → foro regional → vara / UPJ / Núcleo 4.0
- TRF3: subseção
- TRT2: municipality and Fórum Trabalhista

**`calendar_entries`** (one row per revision)

| Column | Notes |
| --- | --- |
| `id` | |
| `entry_key uuid` | Stable identity across revisions |
| `revision int` | Starts at 1. `UNIQUE(entry_key, revision)` |
| `firm_id bigint NULL` | `NULL` = global reference data, otherwise firm-private |
| `scope` | `national` \| `segment` \| `tribunal` \| `unit` |
| `segment smallint NULL` | Required for `segment` scope (e.g. 4 for the Art. 62 dates) |
| `court_id NULL`, `court_unit_id NULL` | Required for `tribunal` and `unit` scope. A `unit` entry also applies to that unit's descendants |
| `records` | `all` \| `electronic` \| `physical` |
| `entry_type` | See §7.4 |
| `starts_on date`, `ends_on date` | Inclusive range in `America/Sao_Paulo` civil dates. One day means `starts_on = ends_on` |
| `starts_at timestamptz NULL`, `ends_at timestamptz NULL` | For `partial_hours` and `system_unavailability` (intraday) |
| `affected_service text NULL` | For outages, e.g. "PJe 1º grau", "eproc", "e-SAJ peticionamento" |
| `qualifies_for_extension bool NULL` | For outages, as certified by the court or decided by the reviewer under Res. 185 Art. 11 / Res. 455 Art. 8 |
| `title` | pt-BR display text |
| `legal_basis` | Citation, e.g. "Provimento CSM nº 2.813/2025, art. 1º" |
| `source_act_published_on date NULL` | DJE date |
| `source_url NULL`, `source_document_id NULL` | Attachment (#25 file storage) |
| `status` | `active` \| `revoked` |
| `change_reason text NULL` | Required for revisions above 1 |
| `entered_by_id`, `entered_at` | Who and when. `entered_at` is distinct from the effective dates, because retroactive acts exist |
| `verified_by_id NULL`, `verified_at NULL` | Optional second-person check before an entry takes effect (product decision, §11) |
| `import_source NULL`, `import_external_id NULL` | e.g. `tjsp_json`, plus a hash of `Descricao`+`Data`. Allows idempotent re-import and deduplication |

The "current" view is the latest revision per `entry_key`. Indexes: `(court_id, starts_on, ends_on)`, `(court_unit_id, starts_on)`, `(scope, segment, starts_on)`.

### 7.4 Entry types and their effect on the engine

This table is the contract between #25 and #24.

| `entry_type` | Example | Day counted (Art. 219)? | Business day for Art. 224 §2/§3? | Effect only on start/end day? |
| --- | --- | --- | --- | --- |
| `holiday` | Data Magna 09/07; municipal 25/01; Art. 62 dates for J=4 | No | No | — |
| `no_court_business` (Art. 216) | TJSP "suspensão do expediente" 20/04/2026 | No | No | — |
| `recess` | TJSP 20–31/12 and 01–06/01; Art. 62 I for J=4 | No | No | — |
| `deadline_suspension` (court is open) | TJSP CC 227/2026 for the listed varas; CNJ Portaria 551/2026 | No | **TODO(legal) L4.** Default: treat like Art. 220 (counting suspended, publication date unaffected) | — |
| `partial_hours` | TJSP Ash Wednesday (from 13h); Altinópolis closing at 10h50 | **Yes** | Yes | **Yes**: protract a start or end date on this day to the next business day (Art. 224 §1) |
| `system_unavailability` | TJSP eproc 27/11/2026 8h00–10h40; TRT2 PJe 01/12/2026 11:10–13:55 | **Yes** | Yes | **Yes**, and only if `qualifies_for_extension`. Extend to the next business day (Law 11.419 Art. 10 §2; Res. 185 Art. 11 / Res. 455 Art. 8; CPC Art. 224 §1) |
| `in_person_service_suspension` | TRT2 São Caetano, Portaria 28/GP.CR/2026 | **Yes** (informational) | Yes | No effect by default. Shown in the trail as a warning. TODO(legal) L5 |

The safety rule follows from this table. **An outage or partial-hours entry must never make the engine skip the day in the middle of a count.** Doing so would make the deadline later, which is the unsafe direction. Likewise, **the importer must not store the Art. 220 window (07–20/01) as an entry**, because #24 already handles it.

### 7.5 Mapping to the #24 `NonWorkingDays` trait

#24 defines roughly:

```rust
trait NonWorkingDays {
    fn non_working_reason(&self, court: &CourtRef, date: civil::Date) -> Option<NonWorkingReason>;
}
```

with Art. 220 handled separately. The proposed mapping:

- `non_working_reason` returns `Some(_)` only for the **not-counted** types: `holiday`, `no_court_business`, `recess` and `deadline_suspension`, plus weekends and code-level national holidays.
- The partial-hours and outage hook that #24 leaves open becomes a second method:

```rust
/// TODO(#24): suggested extension; #24 owns the trait.
trait NonWorkingDays {
    fn non_working_reason(&self, court: &CourtRef, date: civil::Date) -> Option<NonWorkingReason>;

    /// Art. 224 §1: reasons to protract a start or end date that falls on `date`.
    /// The default implementation returns an empty Vec (national-only calendar).
    fn boundary_protraction(&self, court: &CourtRef, date: civil::Date) -> Vec<BoundaryReason> { Vec::new() }
}

pub struct NonWorkingReason {
    pub kind: NonWorkingKind,          // Weekend | NationalHoliday | CourtHoliday | NoCourtBusiness | Recess | DeadlineSuspension
    pub label_pt_br: String,           // "Data Magna do Estado de São Paulo"
    pub legal_basis: String,           // "Provimento CSM nº 2.813/2025, art. 1º"
    pub entry_refs: Vec<EntryRef>,     // (entry_key, revision); empty for code-level rules
    pub others: Vec<NonWorkingReason>, // remaining matching reasons, so the trail lists them all
}

pub struct BoundaryReason {
    pub kind: BoundaryKind,            // PartialHours | SystemUnavailability
    pub legal_basis: String,           // "CPC art. 224, §1º; Res. CNJ 185/2013, art. 11"
    pub detail_pt_br: String,          // "eproc indisponível das 08h00 às 10h40"
    pub applies_to: BoundarySide,      // StartAndEnd (partial hours) | EndOnly (outage); see TODO(legal) L6
    pub entry_ref: EntryRef,
}
```

**Resolution when several entries match one date.** The day is not counted if **any** applicable not-counted entry matches. The primary reason is picked by precedence:

1. code statute
2. national data
3. segment
4. tribunal
5. unit (most specific last)
6. firm

All other matches go into `others`, so the trail cites everything.

**Applicability rule for an entry:**

- `scope = national`, or
- (`segment` matches and `scope = segment`), or
- (`court` matches and `scope = tribunal`), or
- (`scope = unit` and the `CourtRef.unit_id` is that unit or one of its descendants),

and in every case:

- `records` is `all` or matches `CourtRef.physical_records`, and
- `firm_id` is `NULL` or equals the deadline's firm.

**Caching** (#25): load a `(court, year) → BTreeMap<Date, Vec<Entry>>` per request or per job. Invalidate it on any write to `calendar_entries`. Calculations stay pure, because the engine receives an in-memory snapshot.

**Warning text** (#24): keep the "Calendário específico do tribunal não configurado" warning when `court_ref` is `NULL`, or when the court has no `holiday` or `recess` entries for the year being computed. #25 removes the warning only when both are present.

### 7.6 Versioning, audit and recalculation

- Store the used entry revisions in `deadlines.calculation` (#24's JSON trail): `[{entry_key, revision}]` plus `rule_version`.
- When an entry revision is created or revoked, #25 finds the open deadlines whose `court_ref` matches and whose window intersects the entry. It recomputes each one, stores the result as a **proposal** (before and after) and notifies the assignee. A user accepts the proposal, and that acceptance is logged in `activity_log`. **A fatal date never changes silently.**
- Global entries have no `firm_id`, so firm-scoped `activity_log` rows cannot audit them. Global entries are audited by their own append-only revision rows, which record `entered_by_id` and `change_reason`. Accepting a recalculation is audited per firm in `activity_log`.

### 7.7 Tenancy (AGENTS.md rule 1)

- `courts`, `court_units` and the `calendar_entries` rows with `firm_id IS NULL` are **global reference data**, not tenant data. This is a documented exception to "every tenant-owned table has `firm_id NOT NULL`": they hold no client or firm information. #25 must state this in an ADR and test it.
- Only an ActaZ platform role should write global entries. Who that is remains open (§11); it is not a per-firm `law.calendar.manage` holder.
- Firm entries (`firm_id = X`) are tenant-owned. They are visible and applied only for firm X, protected by a policy that requires `law.calendar.manage`, and covered by a cross-tenant 404 test.
- Firms can **suggest** a global entry. Promotion to global requires review.

### 7.8 Seed and import plan for #25

- **TJSP:** an import job calls `PesquisarFeriados` and `PesquisarSuspensoes` for each municipality the firm has cases in, and for each year. Each row becomes a **pending suggestion**: `import_source = tjsp_json`, deduplicated by hash. A reviewer sets scope (unit or comarca), type and `records`, then approves it. Do not auto-activate rows. The unit scope is only in free text, and the 07–20/01 rows must be dropped. Seed the statewide provimento dates for 2026 and 2027 with the act cited (see §8).
- **TRT2:** scrape the month view (event `title` plus day view) into suggestions. Seed the TRT-wide holidays and recess.
- **TRF3:** transcribe by hand from the yearly calendar PDF, the CATRF3R portarias and DFORSP 338/2026 plus 342/2026, after re-checking them (they were unreachable). Seed J=4 Art. 62 entries as `segment` scope.
- **CNJ national acts** (e.g. Portaria 551/2026): add by hand as `scope = national`, `deadline_suspension`.
- **Outages:** add by hand from each court's page, with the certidão attached. A later issue could parse the TRT2 query page.

## 8. Reference data gathered (for #25 seeds; re-verify before seeding)

**TJSP, statewide, 2026.** Source: Prov. CSM 2.813/2025 as amended by 2.845/2026, from TJSP JSON `PesquisarFeriados?…codigoMunicipio=7066&ano=2026` (checked 2026-12-02).

- **Holidays and days without court business:** 16/02, 17/02, 02/04, 03/04, 20/04 (suspension), 21/04, 01/05, 04/06, 05/06 (suspension), 09/07, 10/07 (suspension), 07/09, 12/10, **30/10** (Dia do Servidor, moved from 28/10), 02/11, 20/11, 07/12 (suspension), 08/12.
- **Recess:** 01–06/01 and 20–31/12 (RITJSP Art. 116 §2).
- **Partial hours:** 18/02, Ash Wednesday, with public service from 13h.
- **Municipal, São Paulo city:** 25/01 (a Sunday in 2026).

**TJSP, statewide, 2027.** Source: Prov. CSM 2.850/2026, from TJSP JSON (`ano=2027`).

- **Holidays and days without court business:** 08/02, 09/02, 25/03, 26/03, 21/04, 27/05, 28/05 (suspension), 09/07, 06/09 (suspension), 07/09, 11/10 (suspension), 12/10, 28/10, 01/11 (suspension), 02/11, 15/11, 08/12.
- **Recess:** 01–06/01 and 20–31/12.
- **Partial hours:** 10/02, Ash Wednesday, from 13h.

01/05/2027 and 20/11/2027 are Saturdays, so the provimento does not list them.

**Note:** TJSP observes Holy *Thursday and Friday*, not the Art. 62 II Wednesday to Sunday. It does not observe 11/08 and lists 01/11 only in 2027, as a bridge day. **This is the concrete reason Art. 62 must not be applied to J=8.**

**TRT2, 2026 (partial, from the November month view):** TRT-wide entries on 01/11, 02/11, 15/11 and 20/11. Municipal entries for Santana de Parnaíba, Itapecerica da Serra and Franco da Rocha. Fórum-level suspensions for São Caetano do Sul, Embu das Artes and Itaquaquecetuba. Recess 20/12/2026 to 06/01/2027 (secondary). The complete 2026 and 2027 lists are **Not confirmed**.

**TRF3:** **Not confirmed** (unreachable). See §2.2 for what to fetch.

## 9. Findings for parallel issues

- **#24:** The national code layer must include **20/11 (Law 14.759/2023)**, which is missing from the prompt's statute list.
- **#24:** The Law 5.010 Art. 62 movable and court holidays (Carnaval, Holy Week Wed–Sun, 11/08, 01/11, 08/12, and the 20/12–06/01 recess) apply to the **federal justice and superior courts** (J=4). Applied to all courts, they would make TJSP dates **later** than reality, for example on Holy Wednesday and 11/08. Suggestion:
  - For `court_ref = NULL`, use statute-only national days and keep the warning.
  - Apply Art. 62 only when the segment is 4 (and to superior courts).
  - Leave J=5 as `TODO(legal)` L2.
- **#24:** Add a boundary-only hook (`boundary_protraction`, §7.5) instead of encoding partial hours or outages as non-working days.
- **#24:** Use `court_ref` text of the form `J.TR[/unit_id]` (§7.2).
- **#23 / #25:** Cases may need a physical/electronic marker, because TJSP publishes suspensions that apply to physical records only. Also, the CNJ `OOOO` code is the unit of origin and is not enough to find the current court on appeal.

## 10. TODO(legal)

- **L1.** Confirm that the national code layer is exactly Law 662/1949 (as worded by Law 10.607/2002), Law 6.802/1980 and Law 14.759/2023, and that no other federal statute adds a national holiday.
- **L2.** Does Law 5.010/1966 Art. 62 (Carnaval, Holy Week, 11/08, 01/11, 08/12, and the 20/12–06/01 recess) bind the labour justice (J=5) and the electoral and military segments, or only J=4 and the superior courts? TRT2's calendar shows 01/11 and the recess, but we found no binding text.
- **L3.** Is Law 1.408/1951 Art. 5 (no court business on Dia da Justiça, Carnival Tuesday and Good Friday) still in force, and does it bind state courts on its own, independently of each court's annual act?
- **L4.** On a `deadline_suspension` day when the court **is open** (e.g. a TJSP vara during a UPJ set-up, or CNJ Portaria 551/2026), is the day a "dia útil" for Art. 224 §2 (publication date) and §3 (start of counting), or only excluded from counting?
- **L5.** Does a suspension of **in-person service only** (e.g. TRT2 Portaria 28/GP.CR/2026), or a late opening or early closing, affect deadlines in **electronic** cases, given Law 11.419/2006 Art. 10 §1 (filing until 24h)? And for physical records?
- **L6.** Outages:
  - Does Res. CNJ 455/2022 Art. 8 ("I … **e** II …") require both conditions, or is it read as "ou", as in Res. 185/2013 Art. 11?
  - Does the extension apply only to deadlines **ending** that day (Res. 185/455), or also to the **start** day (CPC Art. 224 §1)?
  - What is the current consolidated text of Res. 185/2013 after Res. 455/2022 and 656/2025?
- **L7.** Law 11.419/2006 Art. 10 §2 extends to "o primeiro dia útil seguinte à resolução do problema". For a multi-day outage, does that differ from the Res. 185 rule (next business day)?
- **L8.** For **substantive** deadlines (Civil Code Art. 132 §1), do court recess days and "suspensão do expediente" days count as "feriado" when deciding whether an end date is extended? Federal recess days are holidays under Art. 62 I; state recess days come from an administrative act.
- **L9.** Are retroactive national suspensions (e.g. CNJ Portaria 551/2026) binding on every segment, including the labour justice? TJSP republished it; we did not confirm TRT2 or TRF3.
- **L10.** Does the court's own certidão of unavailability settle the question by itself, or must ActaZ apply the 60-minute rule independently?
- **L11.** Confirm that SP state Law 9.497/1997 (Data Magna, 9 July) is in force. ALESP lists a 2023 bill to revoke and replace it.

## 11. Open questions for the product owner

1. Who maintains **global** calendar data: an ActaZ internal role, or a trusted firm admin with promotion review? Is a second-person verification (`verified_by`) required before an entry takes effect?
2. Should ActaZ automate the undocumented TJSP JSON import, as human-approved suggestions only, given that it has no published terms of use? The alternative is a manual process.
3. Which courts beyond TJSP, TRF3 and TRT2 should be seeded next (e.g. TJSP second instance, STJ, TST, TRT15)?

### Product owner decisions (2026-12-03)

1. **Maintenance:** calendar data is maintained by users holding a dedicated permission (e.g. `law.calendar.manage`). Admin users decide which profiles get it through the normal roles and permissions screen. **No second-person verification:** an entry takes effect when saved, and every change is still recorded in the activity log.
2. **TJSP feed:** yes. Import from TJSP's JSON endpoints as suggestions that a user with the calendar permission approves before they take effect.
3. **Courts:** seed TJSP, TRF3 and TRT2 only. Re-verify the TRF3 data before seeding, since its servers were unreachable during this spike.

## 12. Sources

All checked 2026-12-02. "Official" means the issuing body's own site. "Mirror" means another court's republication. "Secondary" means press, associations or third parties. "Index only" means we saw only a search-engine snippet.

| # | Source | Kind |
| --- | --- | --- |
| 1 | CPC: <https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm> | Official |
| 2 | Law 662/1949: <https://www.planalto.gov.br/ccivil_03/leis/l0662.htm> | Official |
| 3 | Law 10.607/2002: <https://www.planalto.gov.br/ccivil_03/leis/2002/l10607.htm> | Official |
| 4 | Law 6.802/1980: <https://www.planalto.gov.br/ccivil_03/leis/l6802.htm> | Official |
| 5 | Law 14.759/2023: <https://www.planalto.gov.br/ccivil_03/_ato2023-2026/2023/lei/l14759.htm> | Official |
| 6 | Law 9.093/1995: <https://www.planalto.gov.br/ccivil_03/leis/l9093.htm> | Official |
| 7 | Law 5.010/1966: <https://www.planalto.gov.br/ccivil_03/leis/l5010.htm> | Official |
| 8 | Law 1.408/1951: <https://www.planalto.gov.br/ccivil_03/leis/1950-1969/l1408.htm> | Official |
| 9 | Law 11.419/2006: <https://www.planalto.gov.br/ccivil_03/_ato2004-2006/2006/lei/l11419.htm> | Official |
| 10 | Law 14.939/2024: <https://www.planalto.gov.br/ccivil_03/_ato2023-2026/2024/lei/l14939.htm> | Official |
| 11 | Res. CNJ 244/2016: <https://www.tjes.jus.br/corregedoria/2016/09/16/resolucao-cnj-no-244-de-12092016/> (CNJ page <https://atos.cnj.jus.br/atos/detalhar/2349> returned 403) | Mirror |
| 12 | Res. CNJ 185/2013: <https://www.tjes.jus.br/corregedoria/2016/09/14/resolucao-cnj-no-185-de-18122013/> | Mirror |
| 13 | Res. CNJ 455/2022 (DJe-CNJ 101/2022): <https://stj.jus.br/internet_docs/biblioteca/clippinglegislacao/Res_455_2022_CNJ.pdf> | Official copy (STJ library) |
| 14 | Res. CNJ 65/2008: <https://www.tjes.jus.br/corregedoria/2016/09/14/resolucao-cnj-no-65-de-16122008/> | Mirror |
| 15 | Rec. CNJ 44/2020: <https://www.migalhas.com.br/quentes/338168/cnj--tribunais-devem-disponibilizar-calendario-de-feriados-locais-em-sites> | Secondary |
| 16 | TJSP expediente page and JSON endpoints: <https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ExpedienteForense>, `/CanaisComunicacao/Feriados/PesquisarFeriados`, `/PesquisarSuspensoes`, `/AutoComplete/ListarMunicipios` | Official |
| 17 | TJSP physical records: <https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ProcessosFisicos> | Official |
| 18 | TJSP outages: <https://www.tjsp.jus.br/Indisponibilidade>, `…/Indisponibilidade/Comunicado?codigoComunicado=84328`, `…=83216` | Official |
| 19 | Prov. CSM 2.813/2025: <https://cnbsp.org.br/2025/11/25/dje-csm-divulga-provimento-n-2813-2025-que-dispoe-sobre-a-suspensao-do-expediente-forense-no-exercicio-de-2026/> | Secondary |
| 20 | Prov. CSM 2.850/2026: <https://portaldori.com.br/2026/11/18/feriados-forenses-em-2027-tjsp-provimento-csm-no-2850-2026-dispoe-sobre-a-suspensao-do-expediente-forense-no-exercicio-de-2027-e-da-outras-providencias/> | Secondary |
| 21 | TRT2 calendar: <https://ww2.trt2.jus.br/servicos/agenda/feriados-e-suspensoes-de-expediente> (month, day views) | Official |
| 22 | TRT2 outages: <https://aplicacoes8.trt2.jus.br/sis/indisponibilidade/consulta> | Official |
| 23 | OAB-SP on TRT2 Jan 2027: <https://www.oabsp.org.br/jornaldaadvocacia/26-11-13-1425-trt-2-suspende-prazos-processuais-por-dois-dias-uteis-apos-o-recesso-forense> | Secondary, index only |
| 24 | TRF3 calendar: <https://www.trf3.jus.br/seju/calendario-dos-feriados> | Official, **index only** (host unreachable) |
| 25 | TRF3 Portaria CATRF3R 48/2025: <https://web.trf3.jus.br/atos-normativos/atos-normativos-dir/Conselho%20de%20Administra%C3%A7%C3%A3o/Portarias/2025/Portaria0048.htm> | Official, **index only** |
| 26 | Portaria DFORSP 338/2026 and 342/2026 (URLs in §2.2) | Official, **index only** |
| 27 | TRF3 outages: <https://www.trf3.jus.br/seti/indisponibilidade-dos-sistemas-judiciais-eletronicos> | Official, **index only** |
| 28 | BrasilAPI: <https://brasilapi.com.br/api/feriados/v1/2026>; source <https://github.com/BrasilAPI/BrasilAPI/blob/main/services/holidays/index.js> | Third party |
| 29 | Nager.Date: <https://date.nager.at/api/v3/PublicHolidays/2026/BR> | Third party |
| 30 | CNJ Portaria Presidência 551/2026, text as republished in TJSP `PesquisarSuspensoes` (2026, São Paulo) | Mirror (TJSP) |
| 31 | SP Law 9.497/1997: <https://www.al.sp.gov.br/repositorio/legislacao/lei/1997/compilacao-lei-9497-05.03.1997.html> | Official, **index only** |
