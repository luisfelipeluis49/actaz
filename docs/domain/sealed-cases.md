# Sealed cases and court credentials (Jurídico)

Issue #28 (labels `needs-legal-review`, `lgpd`); strict secrecy and the view log: #99; lifting the secrecy, retention
and erasure: #105. AGENTS.md rule 3: sealed-case data and court credentials are encrypted at rest and never logged,
sent to LLMs or exposed in error messages. Architecture: ADR 0014, amended by ADR 0017 (strict secrecy and view log)
and ADR 0019 (retention and erasure). Retention periods: [retention.md](retention.md); processing activities:
[ropa.md](ropa.md).

Code: `src/models/legal_case.rs` (visibility helper, `CaseText`, sealing), `src/services/case_sealing.rs` (everything
else that follows a sealed case), `src/models/case_member.rs`,
`src/models/court_credential.rs`, `src/models/sealed_case_view.rs`, `src/support/blind_index.rs`,
`src/http/handlers/law/{cases, case_members, confidentiality, strict_seals, secrecy_liftings, case_releases,
erasure_requests, court_credentials, court_credential_reveals}.rs`, `src/services/{retention, member_removal}.rs`, `src/console/sealed_keys.rs`, `resources/js/components/law/`,
`resources/js/pages/Erp/Law/Credentials/Index.tsx`.
Tests: `tests/sealed_cases.rs`, `tests/sealed_publications.rs`, `tests/strict_secrecy/`, `tests/court_credentials.rs`,
`tests/retention/`, `tests/erasure/`.

## Legal basis

Lei 13.105/2015 (CPC), official text at https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm
(checked 2026-12-03):

> Art. 189. Os atos processuais são públicos, todavia tramitam em segredo de justiça os processos:
>
> I - em que o exija o interesse público ou social;
>
> II - que versem sobre casamento, separação de corpos, divórcio, separação, união estável, filiação, alimentos e
> guarda de crianças e adolescentes;
>
> III - em que constem dados protegidos pelo direito constitucional à intimidade;
>
> IV - que versem sobre arbitragem, inclusive sobre cumprimento de carta arbitral, desde que a confidencialidade
> estipulada na arbitragem seja comprovada perante o juízo.
>
> § 1º O direito de consultar os autos de processo que tramite em segredo de justiça e de pedir certidões de seus
> atos é restrito às partes e aos seus procuradores.
>
> § 2º O terceiro que demonstrar interesse jurídico pode requerer ao juiz certidão do dispositivo da sentença, bem
> como de inventário e de partilha resultantes de divórcio ou separação.

Related: Art. 11, parágrafo único ("Nos casos de segredo de justiça, pode ser autorizada a presença somente das
partes, de seus advogados, de defensores públicos ou do Ministério Público.") and Art. 107, I (the lawyer may examine
records "salvo na hipótese de segredo de justiça, nas quais apenas o advogado constituído terá acesso aos autos").

Lei 13.709/2018 (LGPD), https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709.htm (checked
2026-12-03):

> Art. 46. Os agentes de tratamento devem adotar medidas de segurança, técnicas e administrativas aptas a proteger
> os dados pessoais de acessos não autorizados e de situações acidentais ou ilícitas de destruição, perda,
> alteração, comunicação ou qualquer forma de tratamento inadequado ou ilícito.
>
> § 2º As medidas de que trata o caput deste artigo deverão ser observadas desde a fase de concepção do produto ou
> do serviço até a sua execução.

Art. 189 limits who may consult the court records; it says nothing about software. ActaZ applies the same idea to its
own copy of the case: inside the firm, only the members on the case's allow-list, and the firm's partners, know the
case exists. Who else should be on that list is a firm decision the product does not make (see TODO(legal) below).

**Partners see every sealed case by default (product owner decision, 2026-12-03).** Holders of
`law.cases.sealed.manage` (seeded for the Administrator profile, i.e. the sócios) see and manage every sealed case of
their firm without being on its allow-list, **unless the case is under strict secrecy** (below). The owner's
reasoning: the partners answer for the firm's acts (EOAB Art. 17) and so supervise every case, and professional
secrecy (Código de Ética e Disciplina da OAB) binds everyone in the firm who works on or has access to the case.
Art. 189 CPC makes the records secret towards third parties and the public; it does not by itself build a wall inside
the firm that represents the party.

**Strict secrecy (#99, ADR 0017).** The legal review of #81 (D1) pointed out that the power of attorney is not
granted to the firm as a whole. Lei 8.906/1994 (EOAB), https://www.planalto.gov.br/ccivil_03/leis/l8906.htm (checked
2026-12-03):

> Art. 15, § 3º As procurações devem ser outorgadas individualmente aos advogados e indicar a sociedade de que façam
> parte.

(An earlier version of this page paraphrased §3º as granting the procuração "to the partners and associates of the
sociedade"; the statute says it goes to each lawyer individually, naming the firm.) So a partner who is not named in
the procuração is not that case's "advogado constituído" (CPC Art. 107, I, quoted above: "apenas o advogado
constituído terá acesso aos autos"; Art. 189 §1º: "restrito às partes e aos seus procuradores"), and a client may ask
for an ethical wall even from other partners. Hence the per-case **strict secrecy** flag: the partner exception does
not apply to a strict case, and only its allow-list sees it. Visibility is **not** extended to everyone with
`law.cases.view` (owner decision, #81).

## Visibility

A case is **visible** to a user when it belongs to the user's current firm and either `is_sealed = false`, or the
user is in `case_members` for it. Permissions (`law.cases.view`, `law.cases.manage`, ...) are checked on top of that by
the policies, as before. Active members whose profile holds `law.cases.sealed.manage` also see every sealed case of
their firm that is **not strict** (`strict_seal = false`, see above); an inactive member, or another firm's
administrator, does not. Active members whose profile holds `law.cases.all.view` (the firm's owners and
administrators; owner decision 2026-12-03) see **every** case of their firm, strict ones included. A strict case is
otherwise visible to its allow-list only.

The strict rule lives inside `LegalCase::visible_to` (and `LegalCase::can_view` asks the database through
`can_view_id`, so both agree), so every surface listed below follows it without its own check: the cases list and
search, the dossier, deadlines (list, form, the #29 deadline page, workflow actions and filing-proof downloads), the
agenda, tasks, appointments, hearings and examinations, publications and their reviews, the credentials vault and
stagnation alerts.

Users who can't see a sealed case get **404** on every route that names it, and the case never appears in lists,
search results, counts, selects, the agenda, the deadlines list or the vault. A sealed case looks exactly like a case
that doesn't exist.

### The helper (one place, in `src/models/legal_case.rs`)

| Function | Use |
| --- | --- |
| `LegalCase::visible_to(user_id, firm_id) -> Condition` | Filter a `LegalCase` query. Includes the firm scope. |
| `LegalCase::visible_ids(user_id, firm_id) -> Builder` | Subquery for linked records: `Deadline::legal_case_id.is_in(LegalCase::visible_ids(..))`. For a nullable link, `X::legal_case_id.is_null() \| X::legal_case_id.is_in(..)`. |
| `LegalCase::find_visible(user_id, firm_id, case_id)` | Load one case or 404. |
| `LegalCase::can_view_id(user_id, firm_id, Option<case_id>)` | Check an optional link (`None` is visible). |
| `LegalCase::can_view(user_id, &case)` | Check a loaded case. |
| `LegalCase::find_visible_by_cnj(user_id, firm_id, &CnjNumber)` | CNJ lookup through the plain column or the blind index. |
| `LegalCase::cnj_condition(firm_id, &CnjNumber)` | CNJ match without visibility, for system jobs such as publication matching (#27); apply `visible_to` per user before showing anything. |
| `LegalCase::text()` | The real title, CNJ number, subject, opposing party and description. Never read those columns directly. |
| `SealedCaseView::record(user_id, &case, SURFACE_*)` | Log one view of a sealed case's own page (no-op for an unsealed case). Call once per page, after the policy check. |

### Call sites guarded

| Area | Call site | How |
| --- | --- | --- |
| Cases | `law::cases::index` (list, filters, counts) | `visible_to` |
| Cases | `law::cases::index` search (`search_condition`) | plain columns of unsealed cases, the client's name and the CNJ blind index; under `visible_to` |
| Search | `erp::search::store` (`POST /erp/busca`, command menu) | cases: `LegalCasePolicy::view_any`, `visible_to`, `search_condition`; documents: `disclosure_visibility`, `VaultDocument::is_visible_to`. A hit logs nothing; the Vault page it opens logs `SURFACE_VAULT` ([ADR 0095](../adr/0095-finding-records.md)) |
| Start page | `erp::home::first_steps` (the step "first case" of a new firm) | `visible_to`: the tick follows what the case list shows |
| Cases | `law::cases::show` (dossier: summary, deadlines, tasks, activity) | `find_visible` |
| Cases | `law::cases::edit`, `law::cases::update` | `find_visible` (replaces `find_in_firm`) |
| Cases | `LegalCasePolicy::view`, `LegalCasePolicy::update` | also require `can_view` |
| Deadlines | `deadlines::index` deadline query (including the `legal_case_id` filter) | `visible_ids` |
| Deadlines | `deadlines::firm_cases` (list filter and form select) | `visible_to`; now takes `&User` |
| Deadlines | `deadlines::find_firm_case` (store) | `find_visible`; now takes `&User` |
| Deadlines | `deadline_previews::show` | `find_firm_case` |
| Deadlines | `deadline_completions::store` (not in the issue's list; a non-member could otherwise complete a sealed case's deadline) | `visible_ids` |
| Deadlines | `models::deadline::court_for` | reads the CNJ number through `text()`, so a sealed case keeps its court (AGENTS.md rule 5) |
| Agenda | `agenda::firm_cases` (case select and `case_titles`) | `visible_to`; now takes the user |
| Agenda | `agenda::board_tasks`, `items::collect_appointments`, `items::collect_task_due_dates`, `items::collect_deadline_dates` | `AgendaScope::visible_case_ids()` (`AgendaScope` gained `user_id`) |
| Agenda | `agenda::ensure_linkable_case` (task and appointment forms) | `can_view_id`, same error message as for another firm's case |
| Agenda | `models::task::can_view_linked_case` (`TaskPolicy` view/update/delete, `AppointmentPolicy`, both `find_for_user`, task status moves) | `can_view_id` |
| Vault | `CourtCredential::visible_to` / `find_visible`, `court_credentials` handlers, dossier panel | `visible_ids` / `can_view_id` |
| Strict secrecy | `law::strict_seals::update` (#99) | `find_visible`, then `LegalCasePolicy::manage_strict_seal` |

| Publications | `law::publications::visible_cases` (list, show, link, deadline) and `case_summary` | `visible_to`, `text()` |
| Publications | import matching `find_case_by_cnj` and the weekly catch-up `queried_case_numbers` (system level, no user) | `cnj_condition`, `text()` |
| Hearings | `law::court_events::{visible_cases, find_visible_case}` and its case options; agenda hearing and examination items | `visible_to`, `text()`, `visible_case_ids()` |

## Marking a case sealed

- The case form shows the "Tramita em segredo de justiça (art. 189 do CPC)" checkbox only to holders of
  `law.cases.sealed.manage` (seeded for Administrator only). For anyone else the server ignores the field and keeps
  the stored value, so a member editing a sealed case can't unseal it by accident.
- Sealing (on create or update) adds the acting user and the responsible lawyer to the allow-list and logs
  `legal_case.sealed` with empty metadata.
- Changing the responsible lawyer of an already sealed case does **not** add the new lawyer to the list; a manager
  adds them in the dossier. Otherwise `law.cases.manage` alone could grant access.
- **Unsealing** is no longer done from the case form (#105): unticking the box of a sealed case is refused with
  "Para retirar o sigilo, registre o levantamento no painel “Sigilo e credenciais” do processo." (the checkbox is
  disabled there). The secrecy is lifted in two steps, below.

## Lifting the secrecy (#105, #81 F6)

When the court lifts the segredo de justiça, the dossier panel "Sigilo e credenciais" records it and then asks before
anyone outside the allow-list can see the case. Who: `LegalCasePolicy::lift_secrecy`, i.e. `law.cases.manage` and
`law.cases.sealed.manage` on a sealed case the user can see (others: 404 if they can't see it, 403 otherwise).

1. **Record the lifting** (`POST /erp/juridico/cases/{id}/levantamento-sigilo`, `law::secrecy_liftings::store`): the
   date of the decision (`secrecy_lifted_on`, required, not in the future) and the decision itself
   (`secrecy_lift_decision`, required, up to 2,000 characters, **encrypted** with APP_KEY because it is entered while
   the case is sealed; it stays encrypted after the release and is never sent to the page). The case **stays
   sealed**: the allow-list still applies. Logged as `legal_case.secrecy_lifted` with `{ "lifted_on" }` only.
2. **Release to the firm** (`POST /erp/juridico/cases/{id}/liberacao`, `law::case_releases::store`): the panel asks
   **"Deseja liberar este processo para todo o escritório?"** ("Sim, liberar" / "Cancelar"), and the server requires
   `confirm` to be accepted and the lifting to be recorded (409 otherwise). The case is then unsealed through
   `LegalCase::unseal`: the text moves back to the plain columns, its publications and filing proofs are decrypted,
   strict secrecy is turned off, and `legal_case.unsealed`, `legal_case.released` (and
   `legal_case.strict_seal_disabled` if it was strict) are logged with `{}`.

The allow-list rows are **kept**. While the case is `normal` they have no effect; while it is `confidencial` they are its team (ADR 0064, #519); sealing again restores the same members
(plus the actor and responsible lawyer) and clears the previous lifting. After the release the panel shows
"Segredo de justiça levantado por decisão de dd/MM/yyyy".

Out of scope: per-document secrecy (partial secrecy, F6), which waits for documents (GED #65, Vault #59).

## Strict secrecy (sigilo estrito, #99)

`legal_cases.strict_seal` (boolean, column default `false`; a CHECK constraint keeps it `false` unless `is_sealed`).
**Sealing a case turns it on** (owner decision 2026-12-03): a newly sealed case is strict until someone allowed
relaxes it.

- **Effect:** the partner exception no longer applies; only the case's `case_members` **and the firm's
  administrators** (`law.cases.all.view`) see the case, everywhere (see Visibility). Everyone else, partners
  included, gets 404.
- **Who may set it:** an administrator (`law.cases.all.view`), or someone **on the allow-list** who is a partner (`law.cases.sealed.manage`) or the case's
  responsible lawyer, with `law.cases.view` (`LegalCasePolicy::manage_strict_seal`). Being on the list is required, so
  nobody can lock themselves out, and a partner who sees the case only through the partner exception can't use it
  (403; the panel tells them to authorize themselves first). Users who can't see the case get 404; an unsealed case
  is a 404 too.
- **Where:** the "Sigilo e credenciais" panel of the dossier, "Ativar / Desativar sigilo estrito"
  (`PUT /erp/juridico/cases/{id}/sigilo-estrito`, field `strict`, handler `law::strict_seals::update`). Not in the
  case form, because the responsible lawyer may lack `law.cases.manage` and `law.cases.sealed.manage`.
- **Unsealing** turns it off (`LegalCase::write_text`), and sealing again starts strict.
- **Activity:** `legal_case.strict_seal_enabled` and `legal_case.strict_seal_disabled` (also when unsealing turns it
  off), metadata `{}`.
- **Recovery:** administrators see every strict case, so they can always relax it or fix its allow-list, even when
  the list holds no partner and not the responsible lawyer. Their views are logged like anyone else's.

## View log (#99)

`sealed_case_views (id, firm_id, legal_case_id, user_id, surface, viewed_at)` (`src/models/sealed_case_view.rs`).

- **Append-only:** the model has no update or delete path, and a database trigger rejects `UPDATE` and `DELETE`.
  The foreign keys have no `ON DELETE` action, so no cascade rewrites a row.
- **Ids only:** firm, case and user ids, a surface name and a timestamp. Never a title, CNJ number or any case text.
- **When:** one insert per page view of a sealed case's own pages, after the visibility and policy checks pass (a
  refused request logs nothing). Unsealed cases log nothing. List pages (cases, deadlines, agenda, publications
  inbox) are not logged: they show only the label the user may already see, and logging them would cost one insert
  per row.

| Surface | Page |
| --- | --- |
| `dossier` | `law::cases::show` |
| `case_edit` | `law::cases::edit` |
| `deadline` | `law::deadline_details::show` (#29) |
| `filing_proof` | `law::filing_proofs::show` (download, #29) |
| `search` | `law::vault::search` (Ctrl+K): titles of documents of the case were shown; one entry for each search (ADR 0095) |
| `publication` | `law::publications::show`, when the linked case is sealed |
| `publication_review` | `law::publication_reviews::show` (#91) |

- **Who sees it:** the panel "Registro de acessos" in "Sigilo e credenciais" shows the latest 50 views (who, where,
  when) to everyone who can see the case (`SealedCaseViewPolicy::view_for_case`).
- **Retention (#105, #81 F5):** 5 years after the view or after the case's final archiving (status `closed` or
  `archived` with `closed_on`), whichever is later. A view of a case that is still open is kept. The daily retention
  job deletes expired rows ([retention.md](retention.md)).
- **Erasure (#105, #81 I11):** the trigger (migration `2026_12_04_000200`, ADR 0019) still refuses every ordinary
  `UPDATE` and `DELETE`. Inside a transaction that set `actaz.erasure = 'on'` it allows exactly two writes: the
  pseudonymization of a removed member (`user_id` → `NULL`, `user_pseudonym` → `usuario_removido_<uuid>`, nothing
  else changes) and the deletion of an expired row (the trigger re-checks the period). `legal_case_id` and `user_id`
  are plain ids, not foreign keys, so the log never blocks deleting a user or a case.
- **Removing a member (#519, ADR 0019):** the dialog counts the open work of visible cases only. Work in hidden cases goes
  to somebody who may already see the case, and nobody joins an allow-list by a hand-over.

## Deadlines of people without access (#519)

- Nobody without access can become responsible for a deadline, a hearing or an examination of a sealed case, and no form adds
  anyone to the allow-list on the way. The refusal has the same words for a member and for an unknown id.
- When the responsible person of a deadline loses access, the people who may see the case and can take it are asked for someone else. The
  notice does not say why, and the person who lost access gets none.

## Allow-list

Dossier panel "Sigilo e credenciais" (`CaseConfidentialityPanel.tsx`). Everyone who can see the case sees the list;
holders of `law.cases.sealed.manage` who can see the case (every non-strict sealed case of their firm, on the list or
not; a strict case only from the list, unless they also hold `law.cases.all.view`) can add active firm members and
remove members.

| Method | Path | Handler | Rule |
| --- | --- | --- | --- |
| POST | `/erp/juridico/cases/{id}/membros` | `law::case_members::store` | `CaseMemberPolicy::manage`; `user_id` must be an active member of the firm |
| DELETE | `/erp/juridico/cases/{id}/membros/{user_id}` | `law::case_members::destroy` | same; the last member can't be removed ("O processo sigiloso precisa de pelo menos um membro autorizado.") |

The same routes change the team of a confidential case (`cases.md`). They 404 for normal cases and for users who can't see the case. Activity: `legal_case.member_added` and
`legal_case.member_removed` with `{ "user_id": ... }`. Sealing a case in the form logs `member_added` for the people it puts on the
list, and needs standing access: with emergency access only, it is refused (ADR 0064).

## Encryption at rest

For a sealed case, `title`, `case_number`, `subject`, `opposing_party` and `description` are stored as one encrypted
JSON value in `legal_cases.sealed_text` (`Encrypted<CaseText>`, APP_KEY, AES-256-CBC + HMAC). The plain columns hold
`title = "Processo sigiloso"` and `NULL`s. The CNJ number is encrypted too: it identifies the case at the court and,
with the parties' names, is exactly what Art. 189 protects. Exact lookups use `case_number_index`, a keyed HMAC
blind index (ADR 0014), set for every numbered case.

Not encrypted (decision, revisit with legal review): court, vara, comarca, UF, instance, phase, practice area,
status, dates, cause value, client link and responsible lawyer. They stay plain so the engine and filters work. The
client's name lives in `contacts` and is not encrypted (CRM data, out of scope).

**Publications of sealed cases.** While a publication is linked to a sealed case, its `raw_text`, `raw_payload` and
CNJ number are stored only in `publications.sealed_content` (`Encrypted<PublicationContent>`); the plain columns hold
`""`, `{}` and `NULL`. Revisions keep their payload in `publication_revisions.sealed_payload` the same way. Readers use
`Publication::content()` / `real_case_number()` and `PublicationRevision::payload()`. The state follows the case:
importing or linking a publication to a sealed case encrypts it (`Publication::sync_sealing`), and sealing,
unsealing or re-keying a case (`LegalCase::write_text`) re-encrypts or restores all its publications
(`Publication::reseal_for_case`). `content_sha256` stays plain: it only detects changes in the source and is a hash of
the tribunal's own published text.

Search: a sealed case matches only its exact CNJ number (masked or 20 digits) and its client's name, because its
text is ciphertext. Lists sort sealed cases by their decrypted title in memory.

## Court credentials (Jurídico > Cofre)

`court_credentials`: `firm_id`, `legal_case_id` (nullable), `court_ref` (J.TR, nullable), `portal_name`, `login`,
`password`, `notes` (all three encrypted), `created_by_id`, `holder_user_id` (nullable, #105: the member whose
personal login it is; empty for a firm login).

Retention (#105, #81 F5): none. Deleting a credential (revocation) is a hard delete, and removing a member from the
firm hard-deletes the credentials they hold (`holder_user_id`). Reveals are logged for 5 years after each reveal.

| Method | Path | Handler | Permission |
| --- | --- | --- | --- |
| GET | `/erp/juridico/cofre` | `law::court_credentials::index` | `law.credentials.view` |
| POST | `/erp/juridico/cofre` | `law::court_credentials::store` | `law.credentials.manage` |
| PUT | `/erp/juridico/cofre/{id}` | `law::court_credentials::update` | `law.credentials.manage` (blank login, password or notes keep the stored value; "Remover observações" clears notes) |
| DELETE | `/erp/juridico/cofre/{id}` | `law::court_credentials::destroy` | `law.credentials.manage` |
| POST | `/erp/juridico/cofre/{id}/revelacao` | `law::court_credential_reveals::store` | `law.credentials.view`, current password, throttled 10/min |

Seeded grants: Administrator (all), Advogado Autônomo (view and manage), Advogado Supervisionado (view). Colaborador
has neither.

- Pages receive only labels (portal, court, case title, author, date), never login, password or notes.
- **Reveal** is a JSON `fetch` that sends the user's password (`current_password` rule; laravel-rust 0.1.4 has no
  "recently confirmed" middleware, so every reveal asks). The response carries `Cache-Control: no-store` and the value
  lives only in the component's state until "Ocultar". Each reveal logs `court_credential.revealed` (who, when, which
  credential; metadata `legal_case_id` only). A wrong password logs nothing and returns 422 "Senha incorreta.".
- A credential linked to a sealed case follows its allow-list (404 and unlisted for others). Linking a credential to
  a case the user can't see fails with the same message as another firm's case.
- Activity: `court_credential.created` (`legal_case_id`), `court_credential.updated` (`fields`: names),
  `court_credential.deleted` (`{}`).

## Never leak

- **Activity metadata**: field names and ids only. `legal_case.updated` compares decrypted text, so editing a sealed
  case's title logs `"fields": ["title"]`, never a value.
- **Errors**: every refusal is a plain 404 or the same pt-BR validation message as for another firm's case. Tests run
  with `APP_DEBUG=true` and assert the 404 bodies contain none of the sealed values.
- **Old input**: `src/app.rs` `dont_flash`es `title`, `case_number`, `subject`, `opposing_party`, `description` and the
  credential fields, so a failed validation never writes them into the session. Inertia forms keep their own state.
- **Debug output**: `Encrypted<T>` and `CaseText` print as `[redacted]`; the plain columns of a sealed case hold only
  the placeholder.
- **Inertia props**: users who can't see the case never get a page for it; credential values are never props.
- **LLM paths**: `tests/sealed_cases.rs::llm_paths_cannot_reach_case_or_credential_data` fails if
  `src/services/agents/*` or `src/services/site_assistant.rs` mention cases, deadlines, tasks, appointments, case
  members, credentials or `crypt::`, or if a new file appears in `src/services/agents/` without being added to it.

## Known limits

- With `APP_DEBUG=true`, a *server error* page shows the request, which may include form fields. Production must run
  with `APP_DEBUG=false` (`docs/deploy.md`).
- Task, appointment and deadline titles are not encrypted; they are hidden from non-members but stored in plain text.
- `task.deleted` and `appointment.deleted` (#26) keep the deleted item's title in activity metadata. A task linked to
  a sealed case may carry revealing text there; follow-up for the agenda owner.
- The client contact of a sealed case is visible in the CRM.
- After an APP_KEY rotation, run `sealed:rotate-keys` (ADR 0014) before removing the old key.

## TODO(legal)

- Who besides the parties' counsel may access a sealed case inside the firm under Art. 189 §1 and Art. 107 I
  ("apenas o advogado constituído")? Interns (estagiários), the firm's other lawyers not constituted in the case,
  administrative staff? ActaZ leaves it to the firm's allow-list and seals with the acting user and responsible lawyer.
- Strict secrecy is the default for sealed cases, and administrators (`law.cases.all.view`) see every case, strict
  ones included (owner decisions 2026-12-03). Confirm with counsel that administrators who are not named in the
  procuração may see a sealed case (CPC Arts. 107 I and 189 §1º; EOAB Art. 15 §3º), with the view log as the control.
- Retention of the sealed-case view log: decided in #81 F5 and implemented in #105 (5 years, see above).
- Lifting the secrecy: decided in #81 F6 and implemented in #105. Partial secrecy waits for documents (#65, #59).
- Is encrypting the CNJ number required, or are the parties' names enough? ActaZ encrypts it.
- Court credentials and reveals: decided in #81 F5 and implemented in #105 (no retention for credentials; 5 years
  for reveals).
