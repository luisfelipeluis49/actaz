# ADR 0095: finding records

- **Status:** Accepted
- **Date:** 2026-12-25
- **Issue:** [#519](https://github.com/luisfelipeluis49/actaz/issues/519)
- **Related:** [ADR 0014](0014-sealed-cases-encryption-and-visibility.md) (sealed text), [docs/domain/sealed-cases.md](../domain/sealed-cases.md)

## Context

The command menu (Ctrl+K) listed only pages: a case, a client or a document could not be found from it. The case list
did not find "Ação" when "acao" was typed.

## Decision

- **One way to compare text:** `funnel_stage_name_key` (lower case, no accents, the function of the funnel stages) in
  the database, and its twin `support::search::search_key` for text that is only ciphertext there. Every word typed
  must be found.
- **One index per search:** `legal_case_search_key` and `contact_search_key` put together what a search reads, and a
  `pg_trgm` GIN index is built on each, so query and index cannot differ. Without `pg_trgm` the search still works.
- **`POST /erp/busca`** answers the command menu: cases, contacts and Vault documents, 5 of each, 60 requests a minute.
  It is a `POST` so that the text stays out of addresses, and so out of access logs. The text is not logged.
- **No new visibility rule.** Each group asks the policy and the query of its own list (`LegalCase::visible_to`,
  `VaultDocument::is_visible_to`, …). A sealed case is found as the case list finds it: by CNJ number or client name.
- **Vault titles are encrypted** (a key per document), so their search decrypts the titles the person may see, in
  memory, newest first. A document shown in a result is logged as viewed, as on the Vault page.

## Consequences

- A firm with very many documents waits longer for the document group, because every title is decrypted until 5
  match. A search index of the titles would leak what the encryption protects; revisit only with that trade-off.
- The contact list's own search still compares accents (not part of this change).
