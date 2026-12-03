# ActaZ Domain Glossary

| Portuguese Term | Code / Identifier | Definition |
| --- | --- | --- |
| Escritório / Sociedade | `Firm` | Tenant law firm using ActaZ |
| Perfil de Acesso | `Profile` | RBAC profile (`Administrator`, `AutonomousLawyer`, `SupervisedLawyer`, `Collaborator`) |
| Permissão | `Permission` | Granular capability key (`<area>.<resource>.<action>`) |
| Contato | `Contact` | Lead or client (`type`: `lead` \| `client`) |
| Processo | `LegalCase` | Judicial or extrajudicial legal matter |
| Tarefa | `Task` | Actionable work item shared across CRM, Law, and ADM |
| Prazo | `Deadline` | Procedural or substantive legal deadline |
| Prazo Processual | `DeadlineKind::Procedural` | Counted in business days (Art. 219 CPC) with court holidays/suspensions |
| Prazo Material | `DeadlineKind::Substantive` | Statutes of limitation / decadence (calendar days) |
| Disponibilização | `availability_date` | Date notice is made available in the official gazette |
| Publicação / Leitura | `publication_date` | Date legally deemed published/read |
| Prazo Interno | `soft_deadline` | Internal buffer deadline before the fatal date |
| Prazo Fatal | `fatal_deadline` | Statutory last day for filing |
| Segredo de Justiça | `is_sealed` | Sealed proceeding (Art. 189 CPC) requiring restricted access & encryption |
| DJEN / DJE | `Djen` / `Dje` | National / State Electronic Justice Gazettes |
| Domicílio Judicial Eletrônico | `ElectronicDomicile` | CNJ portal for electronic citations and intimations |
| Honorários Convencionados | `ContractedFee` | Fees agreed by contract with the client |
| Honorários de Sucumbência | `SuccumbenceFee` | Fees awarded by the court against the losing party |
| Arbitramento Judicial | `CourtAssessedFee` | Fees fixed by judicial determination |
| Perícia | `ExpertExamination` | Court-ordered technical expert examination |
| GED | `DocumentManagement` | Electronic Document Management lifecycle |
| ICP-Brasil A1/A3 | `IcpBrasil` | Brazilian official digital certificate standards |
| Boleto / PIX | `Boleto` / `Pix` | Brazilian bank slip and instant payment rails |
| LGPD | `Lgpd` | Lei Geral de Proteção de Dados (Law 13.709/2018) |
| EOAB | `Eoab` | Estatuto da Advocacia e a OAB (Law 8.906/1994) |
| Processo judicial / Caso extrajudicial | `LegalCase.case_type` (`judicial` \| `extrajudicial`) | A matter in court, or one handled outside court (negotiation, consultancy, administrative proceeding) |
| Número único CNJ | `CnjNumber` / `LegalCase.case_number` | `NNNNNNN-DD.AAAA.J.TR.OOOO` with mod 97 check digits (Res. CNJ 65/2008) |
| Vara / Órgão julgador | `court_unit` | Court unit handling the case |
| Comarca / Foro | `district` | Judicial district or courthouse |
| UF | `state` | Federative unit (state) of the court |
| Instância | `instance` (`first`, `second`, `superior`) | Level of jurisdiction |
| Fase processual | `phase` (`knowledge`, `appeal`, `enforcement`, `closed`) | Conhecimento, recursal, execução/cumprimento, encerrado |
| Valor da causa | `cause_value_cents` | Amount in dispute, in BRL cents |
| Parte contrária | `opposing_party` | The other side of the case |
| Dossiê | Case dossier (`Erp/Law/Cases/Show`) | Summary, parties, deadlines, tasks and history of a case |
| Agenda & Tarefas | `Task` / `Appointment` / `AgendaItem` | Shared board for CRM, Jurídico and ADM; see `docs/domain/agenda.md` |
| Compromisso | `Appointment` | Dated commitment on the agenda (meeting, call, visit), stored in UTC |
| Quadro (Kanban) | `Task::status` | Task columns `todo` (A fazer), `in_progress` (Em andamento), `done` (Concluída) |
| Item da agenda | `AgendaItem` | Typed union of what has a date on the agenda: appointment, task due date, deadline date |
