# Spike 0092: STF publications source (outside DJEN)

- **Issue:** #92 (spike 0007, draft 7; feeds #27 publication capture, #24 deadline engine and #25 court calendar)
- **Status:** Findings complete; **legal review pending** (see [TODO(legal)](#todolegal))
- **Checked on:** every URL below was fetched or queried on **2026-12-03** (America/Sao_Paulo) unless a different date is given. "Checked" means the page, PDF or endpoint was actually retrieved. Anything seen only in search-result snippets is marked **unconfirmed**.
- **Method:**
  - Reading the official texts: atos.cnj.jus.br, and STF normative acts on stf.jus.br and portal.stf.jus.br.
  - A few anonymous, read-only requests to public pages and to the public DJEN API.
  - No sign-ups, no credentials, no forms submitted, no one contacted.
  - **STF Digital:** we read only its public HTML and JavaScript shell. No internal endpoint was called (see 2.3).
  - Personal data seen on public pages is not reproduced here.

## TL;DR

1. **The STF is outside Res. CNJ 455/2022 and not in DJEN.** Art. 27: "As normas previstas nesta Resolução não alcançam o Supremo Tribunal Federal que, todavia, poderá integrar-se ao Portal de Serviços, ao DJEN e ao Domicílio Eletrônico."
   - On 2026-12-03 the DJEN tribunal list had no `STF` entry. STJ, TST, TSE and STM are all listed.
   - A DJEN search with `siglaTribunal=STF` failed with HTTP 500, the same response as a made-up acronym.
   - No source found says the STF has joined DJEN.
2. **The STF still publishes its own *Diário da Justiça eletrônico* (DJe-STF).**
   - Legal basis: STF Res. 341/2007 and Res. 700/2020.
   - It is released on weekdays **from 19h**. The publication date is the first business day after release (Res. 700 Arts. 2–3).
   - Since about 2023 the content lives only in the **STF Digital** web app (`https://digital.stf.jus.br/publico/publicacoes`, one item per `.../publico/publicacao/{id}`). It is a JavaScript single-page app.
   - The legacy DJe search on portal.stf.jus.br covers editions **up to 31/12/2022** only.
3. **There is no documented public API, no bulk download and no published terms of use for STF publications.**
   - The `/processos` path of the STF portal is `Disallow`ed in `robots.txt`.
   - The STF has said publicly that "robôs" collecting public data cause access problems (press report, 2021).
   - Automated collection from the STF would be **scraping with no stated permission**.
4. **No aggregator was confirmed to cover the DJe-STF.**
   - Judit's diário product monitors **DJEN only** and accepts no tribunal filter.
   - Judit lists STF coverage only as **process monitoring via the "Consulta pública"**, i.e. case movements scraped from the portal, not the DJe.
   - Escavador and Jusbrasil don't publish their STF sources. Codilo's site was offline.
5. **STF matching differs from DJEN.**
   - RISTF Art. 82 and STF Res. 404/2009 Art. 1 require the lawyer's **name**, not the OAB number, and allow **only one** of the party's lawyers to be named.
   - Appeals (RE/ARE) carry an STF class and number. The CNJ number on file may be the origin court's, so deriving the court from the CNJ digits would put an STF publication on the **origin court's calendar**.
   - The STF has its own recess and *férias* (RISTF Arts. 78, 85, 105).

**Recommendation:** build a **separate STF path, not an aggregator**, in stages.
- **Now:** a manual **"STF watch"** for cases flagged as being at the STF. It stores the STF class and number, deep-links to the STF pages, and puts an STF item in the human triage flow. There is **no automated fetching**.
- **Cheap automatic exit:** the DJEN freshness monitor (spike 0007, draft 4) alerts when `STF` appears in the DJEN tribunal list. From then on the existing `DjenPublicationSource` covers the STF at no extra cost.
- **Later:** a real `StfPublicationSource` behind the #27 trait, but **only** once the STF publishes a documented API, or gives written permission for automated access, and legal clears the terms.

Details in [Recommended approach](#recommended-approach).

---

## 1. Legal basis

### 1.1 The STF is outside Res. CNJ 455/2022

From the compiled text of **Res. CNJ 455/2022** ("Texto compilado a partir da redação dada pela Resolução n. 569/2024 e pela Resolução n. 624/2025"), <https://atos.cnj.jus.br/files/compilado18070620250603683f39ca8ca16.pdf>, checked 2026-12-03:

- **Art. 27:** "As normas previstas nesta Resolução não alcançam o Supremo Tribunal Federal que, todavia, poderá integrar-se ao Portal de Serviços, ao DJEN e ao Domicílio Eletrônico."

So the rule of Res. 455 Art. 11 §3 (deadlines run from DJEN since 16/05/2025; spike 0007 §1.1) **does not reach the STF**. STF deadlines still run from the STF's own DJe, or from an STF electronic intimation where that applies (1.3).

Secondary source, consistent with this: Conjur, "Saiba o que muda com a nova sistemática para comunicações e prazos judiciais" (Renato Ramalho, 16/05/2025, <https://conjur.com.br/2025-mai-16/saiba-o-que-muda-com-a-nova-sistematica-para-comunicacoes-e-prazos-judiciais-2/>, checked 2026-12-03): use of DJEN and the Domicílio "é obrigatória para todos os tribunais, inclusive cortes superiores, porém facultativa ao STF".

### 1.2 The STF DJe

STF normative acts, from stf.jus.br, checked 2026-12-03:

- **Res. 341/2007** (<https://www.stf.jus.br/arquivo/norma/resolucao341-2007.pdf>):
  - **Art. 1:** "Fica instituído o Diário da Justiça Eletrônico como instrumento de comunicação oficial, publicação e divulgação dos atos judiciais do Supremo Tribunal Federal."
  - **Art. 3:** "Considera-se como data da publicação o primeiro dia útil seguinte ao da divulgação da informação no Diário da Justiça Eletrônico." **§1:** "Os prazos processuais terão início no primeiro dia útil que seguir ao considerado como data da publicação."
  - **Art. 5:** editions "serão assinadas digitalmente" (ICP-Brasil).
  - **Art. 2** originally said "a partir das 10h". Res. 700 Art. 8 changed it to 19h (below).
- **Res. 700/2020** (<https://www.stf.jus.br/arquivo/norma/resolucao700-2020.pdf>), in force since 31/08/2020:
  - **Art. 1 §1:** "O DJe será publicado em HTML e os documentos poderão ser visualizados em formato PDF ou similar." **§2:** the new platform "substituirá gradualmente a atual e estará disponível no Portal do STF na internet."
  - **Art. 2:** "O DJe será divulgado de segunda a sexta-feira a partir das 19h, exceto nos dias em que não houver expediente."
  - **Art. 3:** "Considera-se como data da publicação dos documentos o primeiro dia útil seguinte ao de sua divulgação no DJe."
    - **§1:** "Os prazos processuais terão início no primeiro dia útil após a publicação dos respectivos documentos no DJe, salvo nas hipóteses em que a intimação se der por outro meio."
    - **§2:** "O evento de publicação deverá ensejar, automaticamente: I - o lançamento do andamento dos processos no Portal, para seu acompanhamento externo; II - a contagem do decurso dos prazos, nas hipóteses em que a intimação se der com a publicação do respectivo pronunciamento judicial no DJe; e III - o envio de intimação eletrônica, nas hipóteses em que a lei exigir intimação pessoal, condicionada ao cadastro previsto no § 3º do art. 7º da Resolução 404, de 7 de agosto de 2009."
  - **Art. 4:** "Após a divulgação do DJe, os documentos nele contidos não poderão ser excluídos nem sofrer modificações ou supressões." **§1:** "Eventuais retificações de documentos deverão ser publicadas em outra edição do DJe."
  - **Art. 5 §2:** "Os documentos de processos sigilosos e aqueles expressamente indicados pelos Gabinetes em campo específico não serão publicados automaticamente, observado procedimento próprio."
  - **Art. 7:** the Res. 341 DJe "será mantida até que a publicação de todos os documentos seja feita no novo formato do DJe."

Statutes, from planalto.gov.br, checked 2026-12-03 (planalto refused plain HTTP clients, so the text was read through a page-fetch tool):

- **Lei 11.419/2006 Art. 4 §3:** "Considera-se como data da publicação o primeiro dia útil seguinte ao da disponibilização da informação no Diário da Justiça eletrônico." **§4:** "Os prazos processuais terão início no primeiro dia útil que seguir ao considerado como data da publicação." (<https://www.planalto.gov.br/ccivil_03/_ato2004-2006/2006/lei/l11419.htm>)
- **CPC Art. 224 §2:** "Considera-se como data de publicação o primeiro dia útil seguinte ao da disponibilização da informação no Diário da Justiça eletrônico." **§3:** "A contagem do prazo terá início no primeiro dia útil que seguir ao da publicação." (<https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm>)

**What this means for ActaZ:**
- Same structure as DJEN: there is a release date, and publication is the next business day **on the STF's calendar**.
- **Different release time:** 19h the day before, not DJEN's 03:00 cadernos.
- **No in-place edits:** a correction is a **new** DJe item, not a revision of the old one (Art. 4 §1). Contrast DJEN, where cancelled items are rewritten (ADR 0013, decision 4).

### 1.3 Intimations at the STF: who is named, and other channels

- **RISTF** (<https://www.stf.jus.br/arquivo/cms/legislacaoRegimentoInterno/anexo/RISTF.pdf>, checked 2026-12-03). The PDF says "Atualizado até a Emenda Regimental n. 58/2022". **Later amendments are unconfirmed.** The PDF prints superseded wording next to the current wording; the quotes below are the current wording.
  - **Art. 82 caput** (ER 6/1996): "Da publicação do expediente de cada processo constará, além do nome das partes e o de seu advogado, o número sequencial indicativo de sua posição na edição respectiva."
  - **§1:** "Nos recursos, figurarão os nomes dos advogados constituídos pelas partes no processo, salvo se constituído perante o Tribunal outro advogado que requeira a menção de seu nome nas publicações."
  - **§2:** "É suficiente a indicação do nome de um dos advogados, quando a parte houver constituído mais de um, ou o constituído substabelecer a outro com reserva de poderes."
  - **§5:** an error or omission in the alphabetical or numeric indexes "implicará a ineficácia da respectiva publicação."
- **STF Res. 404/2009** (<https://www.stf.jus.br/arquivo/norma/resolucao404-2009.pdf>; the PDF is the original text):
  - **Art. 1:** "No Supremo Tribunal Federal, as intimações das decisões serão feitas em nome de apenas um dos procuradores da(s) parte(s) […] salvo deliberação contrária do Relator." **§1:** "Caberá à(s) parte(s) a indicação do procurador em cujo nome serão realizadas as intimações."
  - **Art. 7 §1** (original, not amended): "As intimações feitas por meio eletrônico, inclusive da Fazenda Pública, serão consideradas pessoais para todos os efeitos legais […]"
  - **Art. 7 caput and §§2–3** were rewritten by **STF Res. 693/2020 Art. 37** (<https://www.stf.jus.br/arquivo/norma/resolucao693-2020.pdf>):
    - caput: "Aplicam-se aos processos em meio eletrônico as disposições desta Resolução, devendo as intimações ser efetivadas mediante igual meio, observado o disposto no art. 5º da Lei nº 11.419/06 e nos arts. 193 a 199 do Código de Processo Civil."
    - §2: "O processamento das intimações eletrônicas de partes e respectivos procuradores fica condicionado ao prévio cadastramento do usuário no endereço eletrônico institucional do STF."
    - §3: "O processamento das intimações eletrônicas das entidades públicas fica condicionado à prévia integração dos sistemas Web disponibilizados pelo STF […]"
- **STF Res. 693/2020** (same PDF):
  - **Art. 11:** "As publicações e as intimações pessoais serão realizadas por meio eletrônico, nos termos da legislação específica."
  - **Art. 16 §1:** "É livre a consulta, no sítio do Tribunal, às certidões e aos atos decisórios proferidos por esta Corte em processos eletrônicos."
  - **Art. 18:** sealed cases "só podem ser consultados pelas partes e pelos procuradores habilitados".
  - Res. 848/2024 (<https://www.stf.jus.br/arquivo/norma/resolucao848-2024.pdf>) amended only Arts. 23 and 25 (how appeals are sent to the STF), not the articles quoted here.

**What this means for ActaZ:**
- **OAB-based matching does not carry over.** RISTF Art. 82 asks for the lawyer's *name*, not the OAB number. CPC Art. 272 §2 (<https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm>) does require it: "Sob pena de nulidade, é indispensável que da publicação constem os nomes das partes e de seus advogados, com o respectivo número de inscrição na Ordem dos Advogados do Brasil, ou, se assim requerido, da sociedade de advogados." But whether DJe-STF items actually print it could not be checked (2.3).
- **Only one lawyer may be named** (Res. 404 Art. 1). An STF publication on a firm's case may name a lawyer from another firm, or a firm colleague who is not an ActaZ user. Matching must use the **STF case identifier** first.
- **Electronic intimation through the STF system is a separate channel and counts as personal** (Res. 404 Art. 7 §1). Res. 700 Art. 3 §1 ("salvo nas hipóteses em que a intimação se der por outro meio") means that, where it applies, it may be the operative intimation, much like the Domicílio for other courts.
  - **ActaZ must never log into a lawyer's STF account, hold STF credentials, or open STF intimations automatically.** Same rule as the Domicílio in spike 0007 §2.
  - Which channel starts a private lawyer's deadline is a TODO(legal).

### 1.4 STF calendar (input for #24 and #25)

From the RISTF (above):

- **Art. 78:** "O ano judiciário no Tribunal divide-se em dois períodos, recaindo as férias em janeiro e julho."
  - **§1** (ER 50/2016): "Constituem recesso os feriados forenses compreendidos entre os dias 20 de dezembro e 6 de janeiro, inclusive."
  - **§2** (ER 42/2010): work is suspended "durante o recesso e as férias, bem como nos sábados, domingos, feriados e nos dias em que o Tribunal o determinar."
- **Art. 85:** "Nenhuma publicação terá efeito de citação ou intimação, quando ocorrida durante o recesso ou as férias do Tribunal."
- **Art. 105:** "Não correm os prazos nos períodos de férias e recesso, salvo as hipóteses previstas em lei ou neste Regimento." **§1:** deadlines "começam ou continuam a fluir no dia de reabertura do expediente."
- **Lei 5.010/1966 Art. 62** (<https://www.planalto.gov.br/ccivil_03/leis/l5010.htm>, checked 2026-12-03): "Além dos fixados em lei, serão feriados na Justiça Federal, inclusive nos Tribunais Superiores: I - os dias compreendidos entre 20 de dezembro e 6 de janeiro, inclusive; II - os dias da Semana Santa, compreendidos entre a quarta-feira e o Domingo de Páscoa; III - os dias de segunda e terça-feira de Carnaval; IV - os dias 11 de agosto, 1º e 2 de novembro e 8 de dezembro." (IV as worded by Lei 6.741/1979.) See also spike 0008 §1.3.
- **CPC Art. 220 caput** (<https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm>): "Suspende-se o curso do prazo processual nos dias compreendidos entre 20 de dezembro e 20 de janeiro, inclusive."

So the STF needs **its own court calendar** in #25. How RISTF *férias* in January and July interact with the CPC Art. 220 suspension (20/12–20/01) is a TODO(legal).

### 1.5 Case numbers at the STF

**Res. CNJ 65/2008** (compiled, <https://atos.cnj.jus.br/files/resolucao_comp_65_16122008_26032019140041.pdf>, checked 2026-12-03):

- **Art. 1 §4 I:** segment `J` = 1 for the "Supremo Tribunal Federal".
- **§5 I:** in original cases of the STF and the other superior courts, "o campo (TR) deve ser preenchido com zero".
- **Art. 3 §1:** appeals "quando autuados em apartado, devem receber numeração própria e independente".
- **Art. 3 §4:** "os sistemas processuais devem registrar a vinculação entre os processos e possibilitar a consulta também pelo número original."

The STF portal search offers separate modes: "Por Classe e Número", "Por Número Único" and "Por Número na Origem" (`portal.stf.jus.br`, checked 2026-12-03). **Unconfirmed:** whether an RE/ARE shows the STF's own *número único* (`…1.00.0000`) or the origin court's CNJ number. It cannot be checked without crawling `/processos`, which `robots.txt` disallows (2.4). Either way, an ActaZ case that went up to the STF needs an **STF identifier** (class + number, e.g. `ARE 1234567`) next to its origin CNJ number.

---

## 2. Access to STF publications

### 2.1 DJEN: the STF is absent

- `GET https://comunicaapi.pje.jus.br/api/v1/comunicacao/tribunal` (checked 2026-12-03) returned **119 institution entries**. The "Nacional" group listed CJF, CNJ, PJeCor, SEEU, **STJ, STM, TSE, TST**. There was **no `STF`**.
- `GET /api/v1/comunicacao?siglaTribunal=STF&dataDisponibilizacaoInicio=2026-12-01&dataDisponibilizacaoFim=2026-12-01&itensPorPagina=5` returned **HTTP 500**, `"O sistema está muito ocupado. Tente novamente mais tarde."`, three times in a row.
  - The same query with `siglaTribunal=STJ` returned HTTP 200.
  - With a made-up acronym `XYZ` it returned the same HTTP 500.
  - So the API treats `STF` as an unknown tribunal. This is not "zero results".
- No STF or CNJ announcement of the STF joining DJEN was found (searched 2026-12-03).

### 2.2 Legacy DJe search (portal.stf.jus.br)

- **Search page:** <https://portal.stf.jus.br/servicos/dje/pesquisarDiarioJustica.asp> (checked 2026-12-03).
  - The form searches by "Número DJ/DJe" (year list 1997–**2022**) or by "Período" (`max="2022-12-31"`).
  - A hidden block offers "Número do Processo", "Nome da Parte/Advogado" and "Pesquisa no Teor do Documento".
  - **This is an archive of the old format.** There is no OAB search.
- **Per-case DJ list:** `https://portal.stf.jus.br/servicos/dje/listarDiarioJustica.asp?tipoPesquisaDJ=AP&classe={CLASSE}&numero={N}` (checked for one public HC, 2026-12-03). It is server-rendered HTML and lists every DJ entry for the case, newest first.
  - Entries up to **14/09/2022** show the old index text ("DJ Nr. 183 do dia 14/09/2022 Secretaria Judiciária Processos Originários …").
  - Later entries, up to **02/10/2026**, show only "DJ do dia dd/MM/yyyy Para consultar essa publicação, acesse https://digital.stf.jus.br/publico/publicacoes." There is **no text and no item id**, only a generic link.
  - **Unconfirmed:** whether "DJ do dia" is the **release** date (*divulgação*) or the **publication** date. They differ by one business day (Res. 700 Art. 3).
- The old `listarDiarioJustica.asp?tipoVisualizaDJ=ultimoDJ` ("latest DJ") returned an **empty body** (HTTP 200, 0 bytes).

### 2.3 New-format DJe (STF Digital)

- **UI:** <https://digital.stf.jus.br/publico/publicacoes>. Single items are at `https://digital.stf.jus.br/publico/publicacao/{id}`, with a numeric id.
  - Example ids come from the STF "Editais" page (<https://portal.stf.jus.br/textos/verTexto.asp?servico=processoEdital>, checked 2026-12-03). It listed editais "DJe 30/11/2026" linking to `/publico/publicacao/1059258` and `/1059014`. The ids grow over time.
- **Format:** the server returns the same AngularJS shell (`<html ng-app="app">`, "STF Digital") for every path, **including `/robots.txt`**. The content is loaded by JavaScript from internal endpoints.
  - The app also serves the STF's internal case-management work: its public client code includes staff features such as tasks and sectors, and a Microsoft identity sign-in.
  - **We read only the public HTML and JavaScript shell, and called no internal endpoint.** One attempt to read an internal route list was refused by our own permission controls. The spike treats that backend as off-limits: it is undocumented and not offered for third-party use, and designing on it would be scraping a private backend.
- **Fields actually visible to us:** none. Res. 700 promises HTML with PDF views. Whether items carry the CNJ number, the STF class and number, and lawyer names with or without OAB numbers is **unconfirmed**.
- **Freshness:** released from 19h on weekdays (Res. 700 Art. 2). The 30/11/2026 editais show that the DJe is active.
- **Sealed cases:** not published automatically (Res. 700 Art. 5 §2).

### 2.4 APIs, push services, open data, terms of use

- **Public API:** none found. `portal.stf.jus.br/api`, `/dje` and `/diariojustica` return the portal's 404 page. `api.stf.jus.br` and `dje.stf.jus.br` don't resolve (checked 2026-12-03).
- **Web-service integration** exists only for **public entities**: STF Res. 404 Art. 7 §3, as amended by Res. 693 Art. 37 (1.3). It is not offered to private lawyers or software vendors.
- **STF Push** (e-mail alerts on case movements): <https://portal.stf.jus.br/push/> returned HTTP 200, but its content is rendered by JavaScript and could not be read. **Unconfirmed:** whether it covers DJe publications, needs an account, or has terms. It is e-mail to a person, not an API. ActaZ should not register on behalf of lawyers.
- **Open data (Corte Aberta):** panels and CSV datasets of court statistics (STF news, <https://noticias.stf.jus.br/postsnoticias/corte-aberta-reune-dados-do-stf-em-paineis-interativos-e-bases-para-download/>, **seen in search results only, unconfirmed**). These are statistics, not publications.
- **DataJud** (CNJ): the endpoint list (<https://datajud-wiki.cnj.jus.br/api-publica/endpoints/>, checked 2026-12-03) has `api_publica_stj`, `api_publica_stm`, `api_publica_tse` and `api_publica_tst`, and **no STF alias**. It is barred for ActaZ anyway (spike 0007 §4).
- **robots.txt:** <https://portal.stf.jus.br/robots.txt> (checked 2026-12-03) says `User-agent: *` / `Disallow: /processos`. The case pages, with their movements and DJ dates, are **off-limits to crawlers**. `/servicos/dje/` is not disallowed.
- **Terms of use:** no terms of use for the STF portal or STF Digital were found (searched 2026-12-03).
- **Automated access:** CNN Brasil, "STF identifica acessos fora do padrão em seu portal" (07/05/2021, <https://www.cnnbrasil.com.br/politica/stf-identifica-acessos-fora-do-padrao-em-seu-portal/>, checked 2026-12-03) quotes the STF on "um aumento expressivo na quantidade de acessos no portal por meio de 'robôs'" used by companies and legal professionals to capture public data, and the portal was taken offline. Other figures circulating in the press (requests per second, a monthly case-view limit) were **not confirmed** and are not relied on.
- **Rate limits:** none documented.

---

## 3. Commercial aggregators

No account was created and no one was contacted. Prices are as published on 2026-12-03 and can change.

| Vendor | STF coverage found | What it is | Pricing (as published) |
| --- | --- | --- | --- |
| **Judit** | Court-coverage page (<https://judit.io/cobertura-dos-tribunais/>): "STF Supremo Tribunal Federal Nacional 3ª Consulta pública Disponível". API docs (<https://docs.judit.io/resource/courtCoverage.md>) list the `STF` key for `tribunals.keys`. | **Process monitoring** by CNJ number, collected from the STF's *public consultation*, i.e. the portal's case pages. Its **diário** product (<https://docs.judit.io/tracking/tracking-communication.md>) "varre diariamente o Diário de Justiça Eletrônico Nacional (DJEN)" and "não aceita filtros adicionais (`filter`, `side`, `tribunals` etc.)". It is **DJEN-only**, so it **does not cover the DJe-STF**. | <https://judit.io/planos-api/>: "Monitoramento processual — Atualização diária, o mês todo — Cobrança: Valor por transação — Chave de consulta CNJ", from R$ 1,50 (R$ 1k/month tier) down to R$ 0,45 (R$ 35k/month tier). "Monitoramento de Processo via DJEN" is charged "Por processo/mês" and doesn't help for the STF. |
| **Escavador** | API v2 docs (<https://api.escavador.com/v2/docs/>, checked 2026-12-03) mention "consulta e monitoramento em diários oficiais" and an endpoint "Listar Tribunais disponíveis", but the STF is not named. | Case lookup and monitoring, plus *diários* from Escavador's own database | Prices only in the logged-in panel (spike 0007). **Unconfirmed** |
| **Jusbrasil Soluções** | Nothing public about STF sources | Case search and monitoring API (spike 0007) | Not public |
| **Codilo** | <https://www.codilo.com.br/> still shows a hosting "O site está parado" page (checked 2026-12-03) | **Unconfirmed** | **Unconfirmed** |

**Assessment.**
- The only confirmed STF offer, Judit's, is **case-movement monitoring built on the STF portal's public pages**, the same `/processos` pages that `robots.txt` disallows. It is not the DJe.
- Buying it moves the scraping question to a vendor without answering it. It also adds a data processor under LGPD (a DPA is needed) and a per-transaction cost.
- Its output is the portal's movement log ("andamentos"), which Res. 700 Art. 3 §2 I fills automatically on publication. It can **signal** that something was published, but it is not the legal text, and it is no better than the free per-case DJ list (2.2).
- Coverage is small: a firm typically has few cases at the STF, so a manual process is affordable.

---

## 4. Comparison table

| | Direct: STF Digital DJe | Direct: per-case DJ list (portal) | Aggregator (Judit process monitoring, `STF`) | Manual "STF watch" (deep links) | DJEN (if the STF joins) |
| --- | --- | --- | --- | --- | --- |
| **Legal weight** | Official: deadlines run from the DJe (Res. 700 Art. 3) | Index only (dates) | None (derived copy of movements) | Lawyer reads the official source | Would be official for DJEN-published acts, if the STF opts in |
| **Access** | JavaScript app; internal API undocumented | Server-rendered HTML per case | REST + webhook | Browser, by a human | Public REST (spike 0007) |
| **Auth** | None for public items | None | Vendor key | None | None |
| **Terms / robots** | No terms found; internal API not offered | No terms found; `/servicos/dje` not disallowed | Vendor contract + DPA; vendor reads disallowed `/processos` | n/a | As spike 0007 (TODO(legal) #81) |
| **Text available** | Yes (to humans) | **No**: date + generic link | Movement descriptions (**unconfirmed** if they include DJe text) | Yes (to humans) | Yes (`texto`) |
| **Matching keys** | **Unconfirmed** | STF class + number (query input) | CNJ number | STF class + number | CNJ number, OAB |
| **Freshness** | 19h release, next business day publication | Same day (unconfirmed) | Daily | When the lawyer checks | 03:00 cadernos |
| **Cost** | Build + upkeep of a scraper | Small | R$ 0,45–1,50 "por transação" + DPA | Staff time | Free |
| **Fit** | **No** (until a documented API or written permission exists) | Possible later as a *signal*, after legal clears it | **No** (no DJe, same scraping issue) | **Yes, now** | **Yes, automatically** |

---

## Recommended approach

The recommendation is a **separate STF path behind the #27 design, not an aggregator**, staged so that nothing automated touches STF systems until access is cleared.

### Stage 0: automatic pick-up if the STF joins DJEN (cheap, do it with draft 4 of spike 0007)

- The tribunal freshness monitor already reads `GET /api/v1/comunicacao/tribunal`. Add a check: **if an `STF` entry appears, alert the product owner.**
- `DjenPublicationSource` would then return STF items with no new connector. The only changes would be the calendar and court mapping in Stage 1.

### Stage 1: STF case identity, STF calendar, and a manual "STF watch" (now)

1. **STF identifier on the case.** Add an optional `stf_class` (e.g. `RE`, `ARE`, `HC`, `ADI`) and `stf_number` (digits) to legal cases, or a child table if a case can have several STF incidents (ARE, then AgR, then ED).
   - Validate the class against a closed list.
   - It is a case attribute, so sealed-case rules apply (ADR 0014): blind index, and encryption where the case is sealed.
2. **STF court in the deadline engine.** Add an STF `CourtRef` and **an STF court calendar** in #25, with RISTF Art. 78 recess and *férias*, Art. 85, Art. 105 and Lei 5.010 Art. 62.
   - **Never derive the court from the CNJ digits for an STF item.** For an RE/ARE these may be the origin court's (J/TR), which would compute the publication date on, say, TJSP's calendar.
   - Any STF item must carry `tribunal = "STF"`, and the import must take the court from the tribunal when it is `STF`.
3. **"STF watch" in the publications inbox (Jurídico > Publicações).** For each active case with an STF identifier, show:
   - a deep link to the STF case page;
   - a deep link to the per-case DJ list (`listarDiarioJustica.asp?tipoPesquisaDJ=AP&classe=…&numero=…`);
   - a link to `digital.stf.jus.br/publico/publicacoes`.

   The lawyer checks these. When they find a publication, they **register it manually**:
   - they paste the text, the release date and the STF item id/URL;
   - this creates a `publications` row with `source = "stf_manual"`, `source_id = "stf:{id}"` and `tribunal = "STF"`;
   - it then goes through the existing triage and "create deadline" flow, with the STF calendar.

   ActaZ makes no server-side requests to the STF in this stage.
4. **Corrections.** Because DJe items are never edited (Res. 700 Art. 4), a correction is a new item. Triage should let the user mark an item as "retifica" another, which links them. The `publication_revisions` mechanism does not apply.
5. **Matching.** Deterministic, on the STF identifier only. **No name-based auto-matching:** names are ambiguous and only one lawyer is named (Res. 404 Art. 1). An optional name hint may *suggest*, never *match*.

### Stage 2: `StfPublicationSource` (deferred, blocked)

Build it **only if** one of the following is true:
- (a) the STF publishes a documented public API or bulk download for the DJe;
- (b) the STF gives written permission for low-volume automated access to the per-case DJ list or STF Digital;
- (c) legal clears a specific, robots-respecting access pattern.

Minimum viable design within ADR 0013:

- **Trait:** `key() = "stf_dje"`. Add one variant to `SourceQuery`: `ByStfCase { class: String, number: String, from: Date, to: Date }`. Sources still never touch the database.
- **Queries:** one per active case with an STF identifier, once a day, **after 19h + margin, or the next morning**.
  - Use a **separate `RateLimiter`** from DJEN's: one request at a time, with a conservative fixed delay.
  - Use one IP and an identifying User-Agent.
  - Stop on any 4xx/5xx for the day.
- **Normalisation:**
  - `source_id` = STF item id;
  - `tribunal = "STF"`;
  - `availability_date` = the **release** date (only once 2.2's unconfirmed date semantics are settled);
  - `case_number` only if the item prints a CNJ number, otherwise `None` and match on the STF identifier;
  - `lawyers` from names, with OAB only when printed;
  - `active = true`, because DJe items don't change.
- **Gate:** `STF_IMPORT_ENABLED=false` by default, like `DJEN_IMPORT_ENABLED`.
- **Privacy:** `SourceError` and redacted audit keys as in ADR 0013 decision 6 (e.g. `STF/ARE…67`).
- **Not in scope, ever:**
  - logging into STF systems;
  - holding lawyers' STF credentials or certificates;
  - registering for STF Push on a lawyer's behalf;
  - opening electronic intimations (1.3);
  - crawling `/processos`.

### Why not the aggregator

- It doesn't cover the DJe-STF.
- Its STF data comes from the very pages that `robots.txt` disallows.
- It costs money per transaction and needs a DPA.
- For the few STF cases a typical firm has, the manual watch is cheaper and keeps the legal source in front of the lawyer.

If the product owner wants automation before Stage 2 is possible, a Judit trial for the `STF` key can be wired as a `JuditPublicationSource` behind the same trait. It would be a **signal only** (it never feeds the deadline engine), and needs legal sign-off and a DPA first.

---

## Follow-up issues (drafts)

### Draft 1: STF case identifier and STF court calendar

> **Context.** Spike 0092 §1.4–1.5. STF items must not be put on the origin court's calendar.
>
> **Scope.** Optional STF class + number on legal cases (sealed-aware). An STF `CourtRef` and calendar in #25: RISTF Arts. 78, 85 and 105, and Lei 5.010 Art. 62. The import takes the court from `tribunal = "STF"`, never from the CNJ digits.
>
> **Acceptance criteria.**
> - [ ] Class validated against a closed list; number digits only.
> - [ ] Engine test: an STF release on a Friday before the recess yields the publication date and deadline start per the STF calendar.
> - [ ] Cross-tenant and sealed-case tests.

### Draft 2: Manual "STF watch" and manual STF publication entry

> **Context.** Spike 0092, Stage 1. There is no lawful automated source today.
>
> **Scope.** An inbox panel listing active STF cases with deep links. A form to register an STF publication (`source = "stf_manual"`), with text, release date and STF item URL/id. A "retifica" link between items. The existing triage and deadline flow.
>
> **Acceptance criteria.**
> - [ ] No server-side request to STF hosts.
> - [ ] Deadline uses the STF calendar.
> - [ ] Permissions as in `docs/domain/publications.md` §6.

### Draft 3: Alert when the STF appears in DJEN

> **Context.** Res. CNJ 455 Art. 27 lets the STF opt in.
>
> **Scope.** Extend the DJEN tribunal freshness monitor (spike 0007, draft 4) to alert when `STF` appears in `/comunicacao/tribunal`.
>
> **Acceptance criteria.**
> - [ ] Fixture-based test, no live call in CI.

### Draft 4: `StfPublicationSource` (blocked)

> **Context.** Spike 0092, Stage 2.
>
> **Scope.** Connector per the minimum viable design, once a documented API exists, or the STF gives written permission, or legal clears an access pattern.
>
> **Label:** needs-legal-review, blocked.

---

## TODO(legal)

1. **Automated access to STF pages.** No terms of use were found for portal.stf.jus.br or STF Digital, and `robots.txt` disallows `/processos`. May ActaZ automatically read the per-case DJ list (`/servicos/dje/…`) or public STF Digital items for paying customers? Should we ask the STF in writing first?
2. **Which channel starts the deadline for a private lawyer at the STF.** The DJe (Res. 341 Art. 3; Res. 700 Art. 3) or an STF electronic intimation (Res. 404 Art. 7 §1, "consideradas pessoais"; Res. 700 Art. 3 §1 "salvo nas hipóteses em que a intimação se der por outro meio")? Do tacit-*ciência* rules apply to STF electronic intimations? Lei 11.419 Art. 5 §3 (<https://www.planalto.gov.br/ccivil_03/_ato2004-2006/2006/lei/l11419.htm>): "A consulta referida nos §§ 1º e 2º deste artigo deverá ser feita em até 10 (dez) dias corridos contados da data do envio da intimação, sob pena de considerar-se a intimação automaticamente realizada na data do término desse prazo."
3. **"DJ do dia" date semantics** on the per-case DJ list: release or publication date? No STF item may feed the deadline engine until this is settled.
4. **STF recess and *férias* versus CPC Art. 220.** How RISTF Arts. 78, 85 and 105 (January and July *férias*; recess 20/12–06/01) combine with CPC Art. 220 (20/12–20/01) for the start and suspension of deadlines. Also whether the RISTF has amendments after ER 58/2022 that change Arts. 78–105.
5. **Monitoring duty when the firm's lawyer is not the one named** (Res. 404 Art. 1; RISTF Art. 82 §2). Does the firm's duty of care require watching all its STF cases regardless of who is named? This decides whether the STF watch is per case or per lawyer.
6. **Aggregator data from disallowed pages.** If Judit (or another vendor) is ever used for STF: the LGPD basis, the DPA, and the risk of relying on data collected from robots-disallowed pages.
7. **LGPD for manually entered STF texts.** The same basis and retention questions as spike 0007 TODO(legal) 9, applied to `stf_manual` items.

## Open questions for the product owner

1. Is a **manual STF watch** (Stage 1) acceptable as the STF solution for now, or is automation a must-have? If it is a must-have, is there a budget for an aggregator trial (signal only), subject to legal review?
2. May ActaZ (legal or management) **write to the STF** (Secretaria Judiciária / Ouvidoria) to ask whether a documented API exists, or whether low-volume automated reading of public DJe items is permitted? The answer unblocks Stage 2.
3. How many active STF cases does a typical customer firm have? This decides whether manual is enough.

## Sources (all checked 2026-12-03)

- Res. CNJ 455/2022, compiled (Art. 27): <https://atos.cnj.jus.br/files/compilado18070620250603683f39ca8ca16.pdf>
- Res. CNJ 65/2008, compiled: <https://atos.cnj.jus.br/files/resolucao_comp_65_16122008_26032019140041.pdf>
- STF Res. 341/2007: <https://www.stf.jus.br/arquivo/norma/resolucao341-2007.pdf>
- STF Res. 700/2020: <https://www.stf.jus.br/arquivo/norma/resolucao700-2020.pdf>
- STF Res. 693/2020: <https://www.stf.jus.br/arquivo/norma/resolucao693-2020.pdf>
- STF Res. 404/2009: <https://www.stf.jus.br/arquivo/norma/resolucao404-2009.pdf>
- STF Res. 848/2024: <https://www.stf.jus.br/arquivo/norma/resolucao848-2024.pdf>
- Lei 11.419/2006: <https://www.planalto.gov.br/ccivil_03/_ato2004-2006/2006/lei/l11419.htm>
- CPC (Lei 13.105/2015): <https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm>
- Lei 5.010/1966: <https://www.planalto.gov.br/ccivil_03/leis/l5010.htm>
- RISTF (updated to ER 58/2022): <https://www.stf.jus.br/arquivo/cms/legislacaoRegimentoInterno/anexo/RISTF.pdf>
- STF legacy DJe search: <https://portal.stf.jus.br/servicos/dje/pesquisarDiarioJustica.asp>; per-case list pattern: `https://portal.stf.jus.br/servicos/dje/listarDiarioJustica.asp?tipoPesquisaDJ=AP&classe=…&numero=…`
- STF Digital public publications: <https://digital.stf.jus.br/publico/publicacoes>
- STF Editais page: <https://portal.stf.jus.br/textos/verTexto.asp?servico=processoEdital>
- STF Push: <https://portal.stf.jus.br/push/>
- STF portal robots.txt: <https://portal.stf.jus.br/robots.txt>
- DJEN API: <https://comunicaapi.pje.jus.br/api/v1/comunicacao/tribunal>, <https://comunicaapi.pje.jus.br/api/v1/comunicacao>
- DataJud endpoints: <https://datajud-wiki.cnj.jus.br/api-publica/endpoints/>
- Conjur 16/05/2025: <https://conjur.com.br/2025-mai-16/saiba-o-que-muda-com-a-nova-sistematica-para-comunicacoes-e-prazos-judiciais-2/>
- CNN Brasil 07/05/2021: <https://www.cnnbrasil.com.br/politica/stf-identifica-acessos-fora-do-padrao-em-seu-portal/>
- Judit: <https://judit.io/cobertura-dos-tribunais/>, <https://docs.judit.io/resource/courtCoverage.md>, <https://docs.judit.io/tracking/tracking-communication.md>, <https://judit.io/planos-api/>
- Escavador: <https://api.escavador.com/v2/docs/>
- Codilo: <https://www.codilo.com.br/>

**Not reviewed / unconfirmed:**

- the content and fields of new-format DJe items (STF Digital is client-rendered; only its public shell was read and no internal endpoint was called);
- whether RE/ARE records show an STF *número único* or the origin CNJ number;
- STF Push terms and coverage;
- RISTF amendments after ER 58/2022;
- Corte Aberta (search results only);
- Escavador's and Jusbrasil's STF sources and prices.
