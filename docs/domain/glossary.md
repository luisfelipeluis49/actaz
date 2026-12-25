# ActaZ Domain Glossary

| Portuguese Term | Code / Identifier | Definition |
| --- | --- | --- |
| Escritório / Sociedade | `Firm` | Tenant law firm using ActaZ |
| Perfil de Acesso | `Profile` | RBAC profile (`Administrator`, `AutonomousLawyer`, `SupervisedLawyer`, `Collaborator`) |
| Permissão | `Permission` | Granular capability key (`<area>.<resource>.<action>`) |
| Contato | `Contact` | Lead or client (`type`: `lead` \| `client`) |
| Oportunidade | `Opportunity` | One legal matter for a contact; a card on the service funnel (`status`: `open` \| `won` \| `lost`) |
| Proposta de honorários | `Proposal` | Versioned offer tied to an opportunity, with terms, validity and a record of issuance and response (#34) |
| Tabela seccional | `SeccionalFeeMinimum` | Firm-maintained minimum fee by service and UF, used during proposal pricing (#34) |
| Etapa do funil | `FunnelStage` | Firm-defined funnel column (`kind`: `open` \| `won` \| `lost`) |
| Motivo da perda | `loss_reason` | Fixed category recorded when an opportunity is lost; no free text (#35) |
| Follow-up | `FollowUp` | Internal reminder to contact a lead who asked for service and hasn't replied; at most 3 per intake opportunity (rule 7, [ADR 0024](../adr/0024-crm-follow-ups.md)) |
| Processo | `LegalCase` | Judicial or extrajudicial legal matter |
| Tarefa | `Task` | Actionable work item shared across CRM, Law, and ADM |
| Prazo | `Deadline` | Procedural or substantive legal deadline |
| Prazo Processual | `DeadlineKind::Procedural` | Counted in business days (Art. 219 CPC) with court holidays/suspensions |
| Prazo Material | `DeadlineKind::Substantive` | Statutes of limitation / decadence (calendar days) |
| Disponibilização | `availability_date` | Date notice is made available in the official gazette |
| Publicação / Leitura | `publication_date` | Date legally deemed published/read |
| Prazo Interno | `soft_deadline` | Internal buffer deadline before the fatal date |
| Prazo Fatal | `fatal_deadline` | Statutory last day for filing |
| Marco inicial | `TriggerKind` (`trigger_kind`, `trigger_date`) | Event that starts a deadline: availability, publication, intimation, tacit electronic intimation, or a manual start day |
| Dia do começo | `Calculation::start_date` | Day excluded from counting (Art. 224 caput CPC; Art. 132 CC) |
| Prazo em dobro | `DoubledReason` | Doubled procedural deadline chosen by the user (Arts. 180, 183, 186, 229 CPC); never inferred |
| Recesso forense | `is_in_recess` | 20/12–20/01: course of procedural deadlines suspended (Art. 220 CPC) |
| Intimação tácita | `TriggerKind::TacitElectronic` | Electronic intimation deemed made 10 calendar days after sending (Lei 11.419/2006 Art. 5º §3º) |
| Memória de cálculo | `Calculation::trail` | Ordered calculation steps with date, event and legal basis, stored with `rule_version` |
| Tribunal (J.TR) | `CourtRef` | Court identified by the CNJ number segments J and TR (Res. CNJ 65/2008), e.g. `8.26` |
| Calendário forense | `CalendarEntry`, `CourtCalendar` | Per-court holidays, closures, suspensions, reduced hours and outages, with revisions and sources (#25) |
| Suspensão do expediente | `CalendarEntryType::NoCourtBusiness` | Day without forensic business, a forensic holiday under Art. 216 CPC |
| Suspensão de prazos | `CalendarEntryType::DeadlineSuspension` | Court open, counting suspended |
| Expediente reduzido / Indisponibilidade | `PartialHours` / `SystemUnavailability` | Only move a start or end day (Art. 224 §1º CPC) |
| Revisão de prazo | `DeadlineReview` | Proposed new fatal date after a calendar change; accepted or dismissed by a user |
| Triagem (de prazo) | `WorkflowStatus::Triage` | Deadline created without a responsible lawyer, waiting to be assigned (#29) |
| Protocolo | `WorkflowStatus::Filed`, `FilingProof::protocol_number` | Filing of a petition in court; also the number the court system returns for it (Lei 11.419/2006 Art. 3º) |
| Comprovante de protocolo | `FilingProof` | Receipt (PDF or image) proving the filing, uploaded when a deadline is filed; stored privately, encrypted for sealed cases (ADR 0015) |
| Dupla checagem | `deadline_workflow::approve` / `return_to_work` | Review of a filing by a second user, never the filer, before the deadline counts as cumprido (#29) |
| Prazo cumprido | `WorkflowStatus::Completed`, `completed_at` | Deadline filed and double-checked |
| Revisão de publicação | `PublicationReview` | Pending decision on a deadline whose source publication was cancelled or changed: keep, recalculate or cancel (#91) |
| Caderno do DJEN | `CadernoRun` | A tribunal's complete daily DJEN file (ZIP of JSON pages); reconciled daily to find communications the targeted queries missed (#89) |
| Último envio ao DJEN | `DjenTribunal::last_sent_on` | `dataUltimoEnvio`: date a tribunal last sent a batch to DJEN; stale tribunals are flagged (#90) |
| Prazo cancelado | `Deadline::cancelled_at` | Deadline closed by a lawyer's decision after its source publication was cancelled or changed; not the same as cumprido |
| Segredo de Justiça | `is_sealed` | Sealed proceeding (Art. 189 CPC) requiring restricted access & encryption |
| Sigilo estrito | `strict_seal` | Sealed case visible to its allow-list only, partners included (#99, ADR 0017) |
| Levantamento do sigilo | `secrecy_lifted_on`, `secrecy_lift_decision` | The court's decision lifting a case's secrecy; recorded first, then the case is released to the firm after a confirmation (#105, ADR 0019) |
| Arquivamento definitivo | `services::retention::archived_on` | A case with status `closed` or `archived` and a `closed_on` date; starts the 5-year retention clock (#105) |
| Prazo de retenção | `services::retention` | LGPD storage period after which data is erased (#81 F5, `docs/domain/retention.md`) |
| Pseudonimização | `usuario_removido_<uuid>` | Replacing a removed member's personal data in the logs (LGPD Art. 13 §4º; #105). Pages show "Usuário removido (3f2a)" |
| Pedido de eliminação | `lgpd.erasure_refused` / `lgpd.erasure_fulfilled` | A data subject's erasure request on case data, answered by the retention period (#105) |
| Membros autorizados | `CaseMember` | Allow-list of a sealed case (`case_members`) |
| Credencial de portal / Cofre | `CourtCredential` | Encrypted court portal login kept in the vault, revealed on demand |
| DJEN / DJE | `Djen` / `Dje` | National / State Electronic Justice Gazettes |
| Publicação / Intimação (capturada) | `Publication` | Court communication captured from a source (DJEN) and stored per firm; see `docs/domain/publications.md` |
| Inscrição na OAB (principal / suplementar) | `MemberOabRegistration` (`kind`: `principal` \| `supplementary`) | A member's OAB registration, identified by (number, state) (Lei 8.906/1994 Art. 10) |
| Domicílio Judicial Eletrônico | `services::domicilio`, `DomicilioClient` | CNJ portal for electronic citations and intimations to companies; followed per client company (#82, `docs/domain/domicilio.md`) |
| Ciência (no Domicílio) | `DomicilioOpening` | Taking notice of a communication: opening its content registers it in the company's name and starts the term (Res. CNJ 455 Art. 20) |
| Abrir teor | `services::domicilio::opening` | The only action that opens a Domicílio communication, behind a blocking confirmation; logged in the append-only `domicilio_openings` |
| Ciência automática / tácita | `TriggerKind::TacitElectronic` | Ciência deemed taken 10 calendar days after sending (Res. 455 Art. 20 §§3º-A, 4º; Lei 11.419 Art. 5º §3º) |
| Citação não confirmada | `OUTCOME_CITATION_NOT_CONFIRMED` | A private company's electronic citation not confirmed in 3 business days: no deadline, alert about the fine of up to 5% (CPC Art. 246 §§1º-A–1º-C) |
| Representante (Domicílio) | `DomicilioRepresentative` | Firm member whose CPF the company registered in the Domicílio; sent in `On-behalf-Of` |
| Natureza jurídica | `DomicilioClient.legal_nature` (`private`, `public`) | Direito privado (incl. empresas públicas and sociedades de economia mista) or direito público |
| Honorários Convencionados | `ContractedFee` | Fees agreed by contract with the client |
| Cobrança do honorário | `services::fee_billing` / `case_fee_plans` | How a case bills its agreed fee: the months of a monthly fee (start, end, pauses) or the instalments of a fixed fee ([ADR 0099](../adr/0099-agreed-fees-and-the-client-invoice.md)) |
| Parcela | `case_fee_instalments` | One dated part of a fixed fee; it goes on one invoice |
| Parcela desistida | `case_fee_instalments.given_up` | An instalment, or the unplanned rest of a replaced fixed fee, that the firm no longer charges; it counts as done |
| Conta das faturas | `finance_accounts.shown_on_invoices` | The one bank account and PIX key that the client's invoice shows |
| Honorários de Sucumbência | `SuccumbenceFee` | Fees awarded by the court against the losing party |
| Arbitramento Judicial | `CourtAssessedFee` | Fees fixed by judicial determination |
| Perícia | `ExpertExamination` | Court-ordered technical expert examination |
| Audiência | `Hearing` | Court hearing of a case: conciliação/mediação (Art. 334 CPC), instrução e julgamento (Arts. 358 ff.), sustentação oral |
| Perito / Assistente técnico | `expert_name` / `assistant_expert_name` | Court-appointed expert / a party's technical assistant (Arts. 465–466 CPC) |
| Quesitos | `DerivedDeadlineRule::QuestionsAndAssistant` | Questions to the expert, due with the assistant's nomination within 15 days (Art. 465 §1º CPC) |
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
| Processo parado | `StagnationAlert` | Active case with no movement for at least its threshold; alerts the responsible lawyer and resolves itself on movement (#31, `docs/domain/stagnation-alerts.md`) |
| Movimentação | `services::stagnation::last_movements` | Latest São Paulo date of a publication, deadline, task, appointment, hearing, expert examination or activity-log row about the case |
| Dias de alerta (regra de paralisação) | `StagnationRule` | Days without movement (7–730) that make a case "parado": one firm default plus optional per-practice-area overrides |
| Descarte / adiamento do alerta | `StagnationAlert.dismissed_reason` / `dismissed_until` | Dismissal with a required reason; suppresses the alert until movement or until the optional snooze date |
| Prazos legais de paralisação | `services::stall_periods` | Statutory stall alerts on top of the firm thresholds: CPC Art. 485 II (300/365 days stopped) and III (20/30 days of a pending plaintiff act), CPC Art. 921 and Lei 6.830/1980 Art. 40 (suspension and *prescrição intercorrente*) (#106) |
| Ciência da primeira tentativa infrutífera | `LegalCase.unsuccessful_attempt_known_on` | Milestone of CPC Art. 921 §4º: start of the one-year suspension and then of the intercurrent prescription |
| Execução / cumprimento de sentença / execução fiscal | `LegalCase.enforcement_kind` (`execution`, `sentence_enforcement`, `tax_enforcement`) | Kind of enforcement that decides which statute governs the stall alerts |
| Desfecho do processo | `LegalCase.outcome` (`procedente`, `parcialmente_procedente`, `improcedente`, `acordo`, `desistencia`, `extinto_sem_merito`, `outro`), `outcome_at`, `outcome_amount_cents` | Result of the case from the firm's client's side, set from the case page with a stale-tab `revision` ([ADR 0071](../adr/0071-jurimetrics-and-case-outcomes.md)) |
| Jurimetria / taxa de êxito / estimativa | `services::jurimetrics` (`jurimetria.ver`) | Historical outcome statistics of the firm's own cases; êxito = (procedente + parcialmente procedente) over cases decided on the merits; estimate = observed rate among similar closed cases with a Wilson 95% interval, shown from 10 cases; groups under 5 are hidden ([ADR 0071](../adr/0071-jurimetrics-and-case-outcomes.md)) |

- **Andamento (court movement)**: one event in a case's court history, received from a commercial aggregator for the cases the firm monitors. Status `nova`, `lida` or `triada`; a movement never creates a deadline ([ADR 0073](../adr/0073-public-process-monitoring.md)).
- **Assinatura eletrônica (electronic signature request)**: a request to sign one approved Vault PDF through a hosted provider. Created and sent by a human with `assinaturas.gerir` ([ADR 0068](../adr/0068-electronic-signatures.md)). Not an ICP-Brasil A3 signature by itself.
| Relatórios gerenciais | `services::reports` (`relatorios.ver`) | Read-only management figures (KPIs, tarefas, financeiro, conversão, perdas) over firm data, with sealed cases excluded ([ADR 0069](../adr/0069-management-reports.md)) |

- **Apuração (tax assessment)**: the monthly estimate of the firm's own taxes. **DAS** is the Simples Nacional monthly guide; **RBT12** is the gross revenue of the 12 months before the period, which selects the Simples bracket; **Conferido** is the append-only snapshot a member stores after reviewing a month ([ADR 0072](../adr/0072-taxes.md), estimates only).
