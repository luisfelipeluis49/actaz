# ADR 0042: Boleto and Pix charges with automatic write-off

- Status: Accepted (Asaas implemented; boleto go-live gated)
- Date: 2026-12-05
- Issue: #46
- Related: [ADR 0034](0034-payment-provider-selection.md), [ADR 0035](0035-finance-core.md), [ADR 0037](0037-finance-payables-receivables.md), [finance legal rules 13, 15, and 17](../domain/finance-legal-rules.md)

## Decision

Implement provider charges on open or partial `receber` titles through a firm-owned Asaas connection. Use the #47 settlement service when verified provider receipts arrive. Boleto production remains blocked by the firm-level evidence gate in ADR 0034. Efí is represented by the provider trait and stored connection shape, but creating an Efí connection returns “em breve” until its adapter and callback verification are implemented.

## Storage and tenancy

- `payment_provider_connections` has one firm-scoped connection, provider/environment, encrypted credentials, encrypted random webhook token, a required firm-scoped bank settlement account, status, and creator membership. Provider credentials and tokens are write-only; they never enter page props or flashed old input. The webhook token appears once on connection, rotation, or explicit regeneration. Credential rotation replaces the token too. `sealed:rotate-keys` re-encrypts these values.
- `finance_contact_documents` keeps the payer CPF/CNPJ encrypted and firm-scoped because the contact model has no tax-document field. CPF, legacy numeric CNPJ, and current alphanumeric CNPJ check digits are validated; charge creation requires a client contact with a document and returns 422 when it is missing. Alphanumeric CNPJ validation follows the [Receita Federal/SERPRO calculation manual](https://www.gov.br/receitafederal/pt-br/centrais-de-conteudo/publicacoes/documentos-tecnicos/cnpj/manual-dv-cnpj.pdf).
- `finance_charges` links one charge to its firm, provider connection, and receivable title. A partial unique index allows only one `criando`, `pendente`, or `confirmado` charge per title. Boleto URLs and Pix copy-and-paste payloads are encrypted at rest and are returned only on the finance page with encrypted history and `private, no-store`.
- `payment_webhook_inbox` stores encrypted callback bodies before returning HTTP 200, deduplicated by firm/provider/event ID. The public callback is outside auth and CSRF, caps bodies at 256 KiB, compares the random callback token in constant time, and throttles 120 requests per minute per connection public ID.
- `finance_charge_settlements` enforces one receipt and one fee entry per `(firm_id, provider, provider_payment_id, kind)`.

All charge/account/title IDs are resolved inside the current firm. Foreign-firm records return 404. Connection and go-live settings require an administrator with `finance.manage`; charge operations and payer-document maintenance require `finance.manage`. Audit records contain entity IDs and event kinds only, not credentials, callback tokens, payer documents, webhook payloads, or payment instructions.

## Provider and charge behavior

`PaymentProvider` exposes validate, create, get, and cancel operations. The production Asaas adapter uses the HTTPS v3 API, chooses the sandbox or production host from the firm connection, and applies a 15-second timeout. Local development and tests select `FakeProvider`; neither makes provider network calls.

Connection validation calls `GET /myAccount/status/`. Charge creation first posts a customer with `name`, `cpfCnpj`, and `notificationDisabled: true`, then posts `/payments` with `billingType`, `value` (BRL), `dueDate`, the generic `description`, and an internal `externalReference`. It explicitly sends `fine: { value: 0, type: "FIXED" }` and `interest: { value: 0 }` so provider account defaults do not silently change contract terms; passing contract snapshots waits for #48’s charge fields (`TODO(#48)`). Pix copy-and-paste text comes from `/payments/{id}/pixQrCode`; boleto uses the returned `bankSlipUrl` or `invoiceUrl`. Cancellation uses `DELETE /payments/{id}`.

The payment request does not send a protest or credit-bureau suppression field. **No verified Asaas suppression field name is currently available; the API field(s) and account settings that prevent protest and Serasa reporting are to confirm with the provider.** This is an open launch blocker, not an assumption that omission disables those actions. No legal-fee boleto can be created in `producao` until an administrator records the provider’s written confirmation date and document reference. Sandbox boletos are allowed with a visible test-environment banner; Pix is allowed in production while the boleto gate is closed.

The payer-document validator supports Receita Federal's alphanumeric CNPJ format. Asaas acceptance of alphanumeric CNPJ values in `cpfCnpj` is **to confirm with the provider** before using such records in production.

The third-party description is generated server-side as `Honorários advocatícios — Título nº {id} — Ref. MM/AAAA`; no title description, case number, parties, or free text reaches the provider. Charge value defaults to the title’s remaining principal or accepts a positive partial amount no larger than that balance. Provider payment URLs and Pix payloads are encrypted.

## Webhook processing and write-off

The scheduled inbox worker processes Asaas callbacks. `PAYMENT_CONFIRMED` updates charge status only; `PAYMENT_RECEIVED_IN_CASH` is ignored even when no matching charge exists; only `PAYMENT_RECEIVED` can settle. Before booking, the worker re-fetches the charge from Asaas and verifies provider charge ID, gross amount, BRL, received status, payment date, and the original firm/connection. Retryable errors use exponential backoff starting at 30 seconds and capped at one hour; after eight failures, the inbox row becomes `erro`.

The worker calls the #47 title settlement service for the gross principal on the connection’s required configured bank account using the provider payment date. When Asaas net value is lower than gross, it records the difference as a separate `saida` in `Tarifas bancárias`; the category is seeded for existing firms and created for future firms. Unique receipt/fee markers and the ledger writes share one database transaction, so duplicate callbacks and retries do not book twice. After eight attempts, an inbox row becomes `erro` and appears in the administrator view. Refunds and chargebacks mark the charge and create an administrator task for manual review; they do not reverse the ledger automatically.

## Open confirmations

- **Boleto go-live stays BLOCKED** until Asaas confirms in writing that protest and credit-bureau reporting can be prevented and the firm demonstrates the relevant API, charge, and dashboard settings. The API suppression field name(s) and dashboard control(s) are **to confirm with the provider**; none is guessed or sent by this implementation.
- Contract-specific multa/juros snapshots await #48. Until those fields are available, the adapter sends zero values explicitly.
- Automated refund/chargeback reversal is not implemented; the admin task requires manual review.
