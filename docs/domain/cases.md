# Case registry and dossier (Jurídico)

Issue #23. The case registry lists a firm's judicial and extrajudicial matters (`LegalCase`) and
opens each one as a dossier. Code: `src/models/legal_case.rs`, `src/http/handlers/law/cases.rs`,
`src/support/cnj.rs`, `resources/js/pages/Erp/Law/Cases/`. Tests: `tests/legal_cases.rs` and the
unit tests in `src/support/cnj.rs` and `src/support/money.rs`.

## Routes

| Method | Path | Handler | Permission |
| --- | --- | --- | --- |
| GET | `/erp/juridico/processos` | `law::cases::index` | `law.cases.view` |
| GET | `/erp/juridico/processos/novo` | `law::cases::create` | `law.cases.manage`; with `?oportunidade=` also `crm.contacts.view` |
| POST | `/erp/juridico/processos` | `law::cases::store` | `law.cases.manage` |
| GET | `/erp/juridico/cases/{id}` | `law::cases::show` (dossier) | `law.cases.view` |
| GET | `/erp/juridico/cases/{id}/editar` | `law::cases::edit` | `law.cases.manage` |
| PUT | `/erp/juridico/cases/{id}` | `law::cases::update` | `law.cases.manage` |
| PUT | `/erp/juridico/cases/{id}/desfecho` | `law::case_outcomes::update` | `law.cases.manage` (and the case must be visible) |

There is no delete route. A case leaves the active list by moving to `closed` or `archived`.

## Data

`legal_cases` keeps its original columns. Migration
`2026_12_03_000100_add_registry_fields_to_legal_cases_table` adds nullable or defaulted columns:

| Column | Type | Notes |
| --- | --- | --- |
| `case_type` | text, default `judicial` | `judicial` or `extrajudicial` |
| `case_number` (existing) | text | CNJ number, stored masked; judicial only; optional (pre-filing) |
| `court` (existing), `court_unit`, `district`, `state`, `instance`, `phase` | text | Judicial only. `court_unit` = vara/órgão julgador, `district` = comarca/foro, `state` = UF |
| `subject` | text | Required for extrajudicial matters (negotiation, consultancy, administrative proceeding) |
| `opposing_party` | text | Free text |
| `cause_value_cents` | bigint | Valor da causa in BRL cents (ADR 0008) |
| `opened_on`, `closed_on` | date | `closed_on` may not precede `opened_on` |
| `description` | text | Notes |
| `status` (existing) | text | `active`, `suspended`, `closed`, `archived`. The migration maps the placeholder value `open` to `active` |
| `practice_area` (existing) | text | A slug from `PRACTICE_AREAS` (`src/support/practice_areas.rs`, shared with the website). New areas may be added; a slug never changes |
| `client_polo` | text | Optional client side (`ativo`, `passivo`, `terceiro`, #198); unencrypted enum key even on sealed cases |
| `contact_id`, `responsible_user_id` (existing) | bigint | Client contact and responsible member |

Enumerated values stay `String` in the Rust model so other modules' factories and fixtures keep
compiling; the form validates them with `one_of`. pt-BR labels live in `resources/js/i18n/cases.ts`.

| Code | pt-BR label |
| --- | --- |
| `instance`: `first`, `second`, `superior` | 1ª instância, 2ª instância, Tribunais superiores |
| `phase`: `knowledge`, `appeal`, `enforcement`, `closed` | Conhecimento, Recursal, Execução / cumprimento de sentença, Encerrado |
| `status`: `active`, `suspended`, `closed`, `archived` | Ativo, Suspenso, Encerrado, Arquivado |
| `client_polo`: `ativo`, `passivo`, `terceiro` | Polo ativo, Polo passivo, Terceiro |

`is_sealed` (segredo de justiça), its allow-list and the encryption of `title`, `case_number`, `subject`,
`opposing_party` and `description` are described in `docs/domain/sealed-cases.md` (#28). Read those five
fields through `LegalCase::text()`, never from the columns: a sealed case stores a placeholder there.

## Behaviour

### A case from an opportunity (#498)

On the contact page, the menu of a won opportunity has **Cadastrar processo**, for members with `law.cases.manage`. It opens
the form with `?oportunidade={id}`. The form chooses the client and the practice area that matches the area of the funnel
(`Opportunity::case_area`), and says where the area comes from. `outro` has no single match, so the area stays empty. An
opportunity that is not won suggests nothing, because winning runs the conflict check. Nothing is saved before the person
saves the form, and the case keeps no link to the opportunity.

### Conflicts of interest (#519)

Saving a new case, or a new client or opposing party of a case, compares both with the clients, opportunities and cases of
the firm (CED arts. 19–21, [ADR 0025](../adr/0025-crm-conflict-check.md)). The case is always saved. A possible conflict, or
a check that did not end, stands as a warning above the dossier. **Conflitos de interesses**, in the part **Partes**, shows
the matches on demand and clears them with a justification. Cases from before this check say “Conflitos ainda não
verificados.”, which is not “no conflict”.

### Type switch

One form serves create and edit. Choosing **Judicial** shows the CNJ number and the court fields
(Juízo). Choosing **Extrajudicial** hides them and requires `subject`. The server enforces the same
rule: on save, an extrajudicial case gets `case_number`, `court`, `court_unit`, `district`, `state`,
`instance` and `phase` set to `NULL`, so switching an existing case to extrajudicial leaves no stale
court data.

### CNJ unique number (Res. CNJ 65/2008)

Source: Res. CNJ 65/2008, compiled text, https://atos.cnj.jus.br/files/compilado23285720221017634de539229ab.pdf
(checked 2026-12-02).

> Art. 1º Fica instituída a numeração única de processos no âmbito do Poder Judiciário, observada a
> estrutura NNNNNNN-DD.AAAA.J.TR.OOOO, composta de 6 (seis) campos obrigatórios [...]
>
> § 2º O campo (DD), com 2 (dois) dígitos, identifica o dígito verificador, cujo cálculo de
> verificação deve ser efetuado pela aplicação do algoritmo Módulo 97 Base 10, conforme Norma ISO
> 7064:2003, nos termos das instruções constantes do Anexo VIII desta Resolução.

Anexo VIII:

> II – Inicialmente, os dígitos verificadores D1 D0 devem ser deslocados para o final do número do
> processo e receber valor zero: N6 N5 N4 N3 N2 N1 N0 A3 A2 A1 A0 J2 T1 R0 O3 O2 O1 O0 01 00
>
> III – [...] D1 D0 = 98 – (N6 N5 N4 N3 N2 N1 N0 A3 A2 A1 A0 J2 T1 R0 O3 O2 O1 O0 01 00 módulo 97)
>
> VI – A verificação da correção do número único do processo deve ser realizada pela aplicação da
> seguinte fórmula, cujo resultado deve ser igual a 1 (um): N6 N5 N4 N3 N2 N1 N0 A3 A2 A1 A0 J2 T1 R0
> O3 O2 O1 O0 D1D0 módulo 97

(Quoted from a text extraction of the PDF, which flattens the annex's subscript notation: "01 00" is
the two zeroed check digits and "J2 T1 R0" is the J and TR fields.)

ActaZ accepts the number masked (`1000123-35.2024.8.26.0100`) or as 20 bare digits, checks the
layout, then applies item VI. It stores the masked form. Errors are in pt-BR:

- Wrong layout: "Informe o número CNJ no formato NNNNNNN-DD.AAAA.J.TR.OOOO."
- Wrong check digits: "Número CNJ inválido: o dígito verificador não confere (Res. CNJ 65/2008, Anexo VIII)."

Art. 1º §1º lets courts *hide* the sequential number's leading zeros. ActaZ still requires all 7
digits, because a shortened number cannot be stored unambiguously; the hint text tells users to type
the full number. The number is optional: a judicial matter may be registered before filing.

The parser checks only the layout and check digits. It does not validate whether `J`, `TR` or `OOOO`
name an existing court or unit.

### Money

`cause_value` is typed in pt-BR (`1.234,56`, optional `R$`). The comma is the decimal separator and
dots only group thousands, so `1234.56` is rejected as ambiguous. The value is stored as integer cents.

### Client and responsible member

`contact_id` must be a contact of the same firm, and `responsible_user_id` must be an **active**
member of the same firm. Otherwise the form fails on that field ("Escolha um cliente cadastrado neste
escritório." / "Escolha um responsável ativo neste escritório."), so another firm's IDs are never
accepted. One exception: when editing, a case may keep its current responsible member even if that
member was deactivated since. The edit form lists them as "Nome (inativo)", so unrelated edits neither
fail nor silently clear the responsible member. Assigning a deactivated member to a case is rejected.

### Closing and archiving

Saving a case as `closed` or `archived` keeps `closed_on` as entered: it is never filled in automatically
(product decision, 2026-12-03). The phase "encerrado" and the status "closed" are independent: a case may be in its
final phase and still active, so both stay.

### List

- Search (`q`) matches title, subject, CNJ number (substring), the exact normalized CNJ number when
  `q` parses as one (so bare digits find a masked number), and the client's name. All matches are
  case-insensitive.
- Filters: `status`, `case_type`, `practice_area`, `client_polo`, `responsible_user_id`. Invalid filter values are
  ignored rather than failing the page.
- 20 cases per page, ordered by last update, with filters kept in the page links.
- Empty states differ for "no cases yet" and "no case matches the filters".

### Dossier

The dossier shows the summary, the client and opposing party, the case's deadlines (read-only:
title, kind, internal target date and fatal date, open/overdue/completed), its tasks, and the activity
timeline. Deadlines, tasks and activity entries are all filtered by the firm and the case. Creating
deadlines or tasks belongs to #24 and #26.

### Activity log

| Action | When | Metadata |
| --- | --- | --- |
| `legal_case.created` | A case is created | `case_type`, `status` |
| `legal_case.updated` | A save changes at least one field | `fields`: the names of the changed columns |
| `legal_case.status_changed` | A save changes `status` | `from`, `to` |

Entries use `subject_type = "LegalCase"`. Metadata holds field **names**, never values, so sealed-case
content (#28) never reaches `activity_log`.

## Authorization and tenancy

`LegalCasePolicy` (in `src/models/legal_case.rs`):

| Ability | Rule |
| --- | --- |
| `view_any(firm_id)` | Active membership in the firm with `law.cases.view` |
| `view(case)` | Active membership in the case's firm with `law.cases.view` |
| `create(firm_id)` | `law.cases.manage` |
| `update(case)` | `law.cases.manage` in the case's firm |

Before #23, `view` required only membership. It now also requires `law.cases.view`, which every
seeded profile holds; a profile without it gets 403.

Every query goes through `LegalCase::visible_to` / `find_visible` (#28), which filters by the current
firm and hides sealed cases from users outside their allow-list. A case of another firm, or a sealed case
the user isn't authorised for, returns **404** on show, edit and update, and never appears in the list or
search. The form's `ValidatesRequest::authorize` checks
`law.cases.manage` before validating, so a member without it gets 403 rather than validation feedback.
The Collaborator profile has `law.cases.view` but not `law.cases.manage`, so it can read cases but not
create or edit them.

### Outcome (desfecho, #71, #186)

`outcome` (`procedente`, `parcialmente_procedente`, `improcedente`, `acordo`, `desistencia`, `extinto_sem_merito`,
`outro`), `outcome_at` (date, not in the future) and the optional `outcome_amount_cents` record the result **from the
firm's client's side**. They are set from the case page at any time, not only when the case closes, and cleared by
choosing "Sem desfecho". The form carries the `revision` it was rendered with; the handler locks the row
`FOR UPDATE`, answers 409 on a mismatch and bumps the revision on a change. Activity `legal_case.outcome_updated`
lists field names only. The values are plain (no free text, no personal data) and are part of the LGPD export of
non-sealed cases. Statistics over them: [ADR 0071](../adr/0071-jurimetrics-and-case-outcomes.md).

## Known limits

- Court, vara and comarca are free text. A structured court reference (CNJ segment J + tribunal TR +
  unit) comes with the court calendar in #25.
- Several parties per side and lawyer-by-party records are out of scope. `opposing_party` is free text.
- A sealed case is searchable only by exact CNJ number and client name (its text is encrypted, #28).
