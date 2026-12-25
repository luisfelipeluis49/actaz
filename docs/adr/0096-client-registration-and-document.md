# ADR 0096: Client registration, and one place for the CPF or CNPJ

- **Status:** Accepted
- **Date:** 2026-12-25
- **Issue:** [#519](https://github.com/luisfelipeluis49/actaz/issues/519)
- **Related:** [ADR 0042](0042-boleto-pix-charges.md) (check digits), [ADR 0061](0061-multichannel-capture-unification.md) (matching), [ADR 0066](0066-document-templates-clause-library.md) (merge fields), [ADR 0086](0086-nfse-issuance.md) (address and tax answers)

## Context

A walkthrough of the app found that a client could not be written down: no screen had a field for the CPF or CNPJ, the address or "pessoa jurídica", and nobody could edit a contact. A new client had to start as a lead. The retention page refused every CNPJ with a whole page "422", because nothing could say that a client is a company.

The number itself had two places:

| Place | Written by | Read by |
| --- | --- | --- |
| `finance_contact_documents` (encrypted, with kind, address and tax answers) | charges, invoices, NFS-e | the same, client funds, LGPD export |
| `contacts.tax_document_encrypted` (encrypted) | retention page, capture of leads | retention page, document templates, the PF/PJ split of the livro-caixa |

A CPF typed for an invoice was unknown to a contract template, and the other way round. The second place took any 11 or 14 digits, so it holds numbers with wrong check digits.

## Decision

### One place

`finance_contact_documents` is the only place for the CPF or CNPJ of a contact, client or lead. It already has the check digits, the encryption with key rotation, and beside the number the address and the tax answers that belong to it. All reads and writes go through `services::client_documents`:

- `ClientDocument` can only hold a number whose check digits are right (`support::br_documents`, also the CNPJ with letters). The kind follows from the number.
- `save_tx` stores it, drops address and tax answers of another number (as before, #459), recomputes the blind index (`contact_match_keys`) and logs `finance.payer_document.updated` with the kind only.

The table keeps its name: a rename would touch every finance module for no gain. `updated_by` may now be empty, for a number from a capture or from the migration.

`domicilio_clients.cnpj` stays apart. It is the public number of a company that the Domicílio is asked about, and it can be a branch of the client.

### Migration

`2026_12_25_005130_keep_one_client_document` moves what `contacts.tax_document_encrypted` holds:

| Old number | What happens |
| --- | --- |
| Valid, and the contact has no other | Moves |
| The same as the stored one | The copy is cleared |
| Wrong check digits, unreadable, or different from the stored one | Stays, and the client's page shows its last four digits: "número antigo a conferir". Saving the form with a valid document settles it. |
| On an anonymized contact | Cleared. The erasure used to forget this column. |

No number is lost and none is guessed. Until a valid document is saved, the retention page shows the old number too, the livro-caixa counts the contact as the person or company it is registered as, and the LGPD export has the number. Invoices, charges and the retention page may save a document without clearing a different old number, because they don't show it; only the client's form does. A merge keeps the number of the selected contact, and its dialog says so; one that nobody can read gives way to a readable one of the other contact. The column stays for the numbers of the third row and nothing writes to it any more. It can be dropped when no firm has one left.

The migration does not change `is_company`, because taxes on invoices depend on it. The form shows the kind of the stored number, so the first save puts both in line.

### The form

"Novo cliente" (`/erp/crm/clientes/novo`) and "Editar" (`/erp/crm/contacts/{id}/editar`, for clients and leads) are one form: person or company, name, document, contact person of a company, e-mail, phone, address.

- **Permission:** `crm.contacts.manage` for both. The same people read the whole number and the address on the page of the contact. Others see the last four digits and no address. Document templates follow the same rule, or `modelos.gerir` as before.
- **Only name and kind are required.** A missing name, a wrong e-mail or a text that is too long is named first; after that every problem of the document and the address is named together.
- **A stored document can be replaced and not emptied**, because invoices and retention depend on it.
- **The address needs a document**, because it is kept beside it. The person picks the city by name; its IBGE code and state follow. The list of cities is part of the app (IBGE, 5,571 rows), so no address goes to an outside service. This is also why the CEP does not fill in the street.
- **The same document on another contact** is shown with a link and can be confirmed. It is not forbidden: a firm may keep one contact for each branch or matter on purpose, and a merge exists for true duplicates.
- **An old page never wins.** The form carries a revision of the contact and its document. When somebody else saved in between, it is refused with the request to load the page again; the comparison runs under the lock of the row.
- **Portal:** the client portal sends its login to the e-mail of the contact. While the contact has portal access, changing the e-mail also needs the permission to manage the portal, and open login links and sessions of the old address end. An LGPD correction of the e-mail ends them too. A login checks under the lock of the access that the contact still has the address it was asked for, so no link outlives a change.
- **One e-mail, several contacts:** a family or a company may share an address. The portal looks for the contact whose access allows a login, so contacts without access don't lock anybody out. When more than one has access, the login opens none of them, because the address doesn't say who is asking and a guess could show one client the cases of another. The page answers as for an unknown address, `portal.login.shared_email` in the portal's audit log tells the firm, and both "Editar" and the invitation to the portal refuse an address that already opens the portal for another contact.
- **Log:** `contact.created` and `contact.updated` (`{"fields": ["name", "document"]}`): names of fields, never what they hold.
- **Keyboard:** the cursor starts in the name, Enter saves, "Salvar e cadastrar outro" opens an empty form, and an error moves the cursor to its field.

A client registered here has no opportunity, status `active`, source `manual` and the legal basis of the contract (`lgpd_7_v`), as a won lead has.

### No conflict check at registration

A lead passes the conflict check on its way to "Ganho". A client registered here does not: these are people who are clients already, often in large numbers from another system, and there is no opposing party yet to check. The check still runs for each new opportunity and the new contact takes part in it as any other.

### Errors at the field

The retention page answers with errors at `tax_document` and `contract_mandate_ended_on`. When the number does not fit the kind of the client, it says so and points to "Editar"; it does not change the kind by the way.

## Consequences

- A stored value that no key opens counts as missing. The page of the contact, the retention page and the reports open; the form asks for the number again.
- The PF/PJ split of the livro-caixa follows the kind of the document, so it also counts documents typed for invoices. The withholding report shows the document of the client, and the Domicílio number only when there is none.
- `cliente.documento` is now formatted (`529.982.247-25`), and `cliente.endereco` is filled in when there is an address.
- A capture with an invalid CPF or CNPJ creates the lead without the number.
- Merge: the target takes the document of the source with its kind when it has none; the contact person fills in when empty. Erasure clears the contact person and the old column. The LGPD export has the contact person and whether the contact is a company.
