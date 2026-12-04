# ADR 0026 — Public site identity and intake gate

- **Status:** Accepted
- **Issue:** [#115](https://github.com/luisfelipeluis49/actaz/issues/115)
- **Legal basis for the design:** [CED arts. 39, 44 and 46](https://www.oab.org.br/leisnormas/legislacao/codigo-de-etica) and [Provimento 205/2021, Anexo Único, “Chatbot”](https://www.oab.org.br/leisnormas/legislacao/provimentos/205-2021).

Store public identity as one nullable JSONB setting on the firm. The setting holds the name chosen by the firm, up to ten OAB number/UF pairs, and a public email or telephone for revocation requests. Administrators enter the society's registration or the responsible lawyer's registrations explicitly. Public identity stays independent of the legal team roster and its publication-matching registrations. The form validates and normalizes the pairs using the existing OAB rules.

Administrators can read the current firm's settings at `GET /adm/site-identity` and save them at `PATCH /adm/site-identity/{firm_id}`. The write checks the active firm before looking at the submitted values and returns 404 for a different firm ID. Only the active firm's Administrator profile can read or update settings. Settings allow partial saves. The transaction appends an activity with the actor, firm and resulting publication status.

Publishing is automatic when the saved setting has a responsible name, at least one OAB registration, and at least one revocation channel. Public pages and POSTs both evaluate the setting for the firm resolved by the existing site host rules. The contact form, booking form, and assistant render a neutral availability notice while the setting is incomplete. All four intake POSTs then return 403 before intake processing or an assistant provider call. A request is admitted against the setting read at its start. The ERP checklist names the missing requirements.

When available, the forms, assistant, and footer show the responsible name and OAB registrations. The assistant keeps the informational notice above the conversation and triage. The Privacy page publishes each configured revocation channel, including when intake is closed.

The website and chatbot copy is source-controlled and their FAQ is populated by the seeder. The ethics text warning belongs with a future editor for firm-managed site or chatbot copy. Newly seeded local and test databases receive a fictional demo identity and a reserved example email for exercising the gate. Production and staging require an Administrator to enter verified public details. The migration leaves existing firms' settings empty, including firms with old unverified OAB metadata.
