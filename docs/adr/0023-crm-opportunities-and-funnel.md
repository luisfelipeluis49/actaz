# ADR 0023: CRM opportunities and service funnel

- **Status:** Accepted
- **Issues:** #33, #35
- **Legal decisions:** [CRM legal rules](../domain/crm-legal-rules.md), rules 4, 6, 7, 9 and 15, and the owner decisions of 2026-12-03

## Opportunities

An `opportunities` row is one legal matter for one contact and is the card on the Kanban. A contact can have many. Each row stores the firm, contact, stage, a short title, a fixed `practice_area` (`civel`, `trabalhista`, `previdenciario`, `criminal`, `familia`, `tributario`, `empresarial`, `consumidor`, `outro`), an optional responsible member, a status (`open`, `won`, `lost`), `won_at`, `lost_at`, `loss_reason`, and timestamps. Composite foreign keys bind the contact, stage and responsible member to the same firm. A third key, `(firm_id, stage_id, status) → funnel_stages(firm_id, id, kind)`, makes the status always match the kind of the current stage. Check constraints tie `won_at` to `won`, and `lost_at` and `loss_reason` to `lost`.

Every new lead opens an opportunity in the first open stage inside the intake transaction from [ADR 0021](0021-crm-intake-and-consent.md). This covers the website form, booking, chatbot and staff triage. Intake cards use the generic title `Atendimento inicial`, never the encrypted subject or description, so triage text stays off the board (LGPD art. 6º III). A forward-only migration backfills one such opportunity for every existing lead that has none. Clients are not backfilled. Staff with legal triage can add more opportunities from the contact detail and edit their title, practice area and responsible member. The form asks for a generic label without sensitive data.

## Stages

Each firm sets its own `funnel_stages` (name, position, kind `open`/`won`/`lost`, `lawyer_only`). Names are unique per firm, ignoring case and accents: a unique index on `funnel_stage_name_key(name)` backs a server check with a pt-BR error. The migration installs the trusted `unaccent` extension when it can; without it, the key only ignores case. A partial unique index allows exactly one `won` and one `lost` stage per firm. A trigger stops those two stages from being deleted or changing kind while the firm exists. An `AFTER INSERT` trigger on `firms` seeds Novo → Triagem → Reunião → Proposta enviada → Ganho / Perdido, and the migration seeds the same stages for existing firms. Proposta enviada, Ganho and Perdido are `lawyer_only`. Stages added later default to `lawyer_only` too, the conservative choice. Firms can't toggle the flag yet. Stage settings state the flag in text. Rule 6 follows the flag, never the name.

Members with the Administrator profile and `crm.funnel.manage` can rename any stage, reorder open stages, and add or remove open stages. The server refuses to remove a stage that still holds opportunities, or the last open stage, since intake needs one. Stage changes, intake and card moves lock the firm row (`FOR NO KEY UPDATE`), which serializes them per firm.

## Moving cards

`PATCH /erp/crm/funil/oportunidades/{id}/etapa` requires `crm.funnel.manage`. The opportunity is resolved in the firm before authorization and validation, so other firms' records answer 404 (AGENTS.md §5.1). Rules:

- **Lost.** Requires a `loss_reason` from the fixed list `preco`, `concorrencia`, `fora_do_escopo`, `conflito_interesses`, `sem_retorno`, `desistencia`, `outro`. There is no free text, so pejorative remarks or sensitive data can't be recorded (rule 15; LGPD art. 6º I and III). A reason sent with any other stage is rejected. `lost_at` is set. `TODO(#113)`: `lost_at` starts the six-month retention clock of rule 4.
- **Won.** Sets `won_at` and converts a lead to a client (`contact_type = client`, `status = converted`, `legal_basis = lgpd_7_v`, the value [ADR 0021](0021-crm-intake-and-consent.md) records for client engagements; art. 7º VI and art. 11 II "d" cover the proceedings activity). It logs `contact.converted`. [ADR 0025](0025-crm-conflict-check.md) blocks this move while a rule 9 conflict hit is unresolved.
- **Reopen.** Moving a won or lost card to an open stage clears the outcome fields and is logged with `reopened: true`. Reopening a won card turns a funnel-converted contact (`status = converted`) back into a lead (`status = active`, `legal_basis = lgpd_7_v`) when it has no other won opportunity and no case in the firm, and logs `contact.reverted_to_lead`. Clients registered outside the funnel keep their type. The lead's earlier status isn't stored, so `active` stands for a lead already in service. A card can't move straight from won to lost or the other way; it must be reopened first.
- **Locks.** Acquire the firm, contact, target membership, opportunity and follow-up locks in that order when a write needs them. Stage moves take the firm and contact locks before updating the opportunity and cancelling follow-ups. Opportunity creation takes the firm lock and shares the target membership lock before inserting the opportunity. An edit shares the target membership lock before locking the opportunity. Demotion writes the membership before clearing assignments, and the opportunity trigger updates the follow-ups last. Intake inserts a new contact under the firm lock before inserting the opportunity and reminders. Consent revocation locks the contact row, so it sees the whole conversion. It retains sensitive text under art. 11 II "d" when the contact has a won opportunity or linked case.
- **Follow-up-only writes.** Inbound interaction logging locks the contact before cancelling its follow-ups. Case linking writes the case and checks its contact foreign key before cancelling. The sweep reads opportunities, cases, interactions and recipient memberships without row locks. It locks only the follow-up it changes. Manual actions also lock the follow-up, and their actor foreign keys take membership key-share locks, which are compatible with profile changes and soft deactivation.

Creating an opportunity (at intake or by hand) writes `opportunity.created` with the contact, stage and responsible member ids. Editing one writes `opportunity.updated` with the old and new responsible member ids. Stage changes write `funnel_stage.created`, `funnel_stage.renamed`, `funnel_stage.reordered` and `funnel_stage.removed` with ids and positions only; names are firm data and stay out of the log, like opportunity titles. Each move writes `opportunity.stage_changed` to the activity log and dispatches `OpportunityStageChanged`. A win or loss also writes `opportunity.won` / `opportunity.lost` and dispatches `OpportunityWon` / `OpportunityLost`. All payloads hold only internal ids. Follow-ups (#36) listen to `OpportunityLost` and `OpportunityWon` to stop reminders ([ADR 0024](0024-crm-follow-ups.md), rule 7).

## Rule 6 (EOAB art. 1º II)

Only active Administrator or AutonomousLawyer members can be the responsible member. The server checks this on every write, and a trigger on `firm_user` clears the assignment when a member is deactivated or moved to another profile. Collaborators can view the board with `crm.contacts.view`. If granted `crm.funnel.manage`, they can move cards only between stages that aren't `lawyer_only`, such as Novo → Triagem → Reunião for scheduling. They can't set the title, practice area or responsible member. SupervisedLawyer keeps its current permissions (view only by default) until #124 defines the supervising-lawyer requirement (`TODO(#124)`).

## Board

`GET /erp/crm/funil` renders `Erp/Crm/Funnel` with columns per stage. Open columns show every card. Won and lost columns show outcomes from the last 90 days (by `won_at` / `lost_at`); older ones are counted per stage, practice area and responsible member, so the browser filters apply to the count as well. Cards show the contact name, title, practice area, responsible member and age in calendar days in `America/Sao_Paulo`, with no encrypted data. Filters by responsible member and practice area run in the browser. Drag and drop is only an enhancement. Every card has a labelled "Mover para…" select and button that work by keyboard and screen reader, and the result is announced in a live region. The loss reason is chosen in a modal `<dialog>`. The page inherits encrypted Inertia history and `Cache-Control: private, no-store`.

Contact detail lists the contact's opportunities. Interactions can link one of the same contact's opportunities through a nullable `contact_interactions.opportunity_id`, with a composite foreign key to the same firm and contact. A supplied id is resolved in the firm and contact before the payload is validated, so unknown or foreign ids answer 404. A correction inherits the original's link.

## Consequences

- Conversion and loss reports (#38) can aggregate `loss_reason` by firm without free text, and keep only aggregates after anonymization (#113).
- Lead distribution (#34) can count open opportunities per member as workload.
- The proposal module will attach to an opportunity rather than to a contact.
