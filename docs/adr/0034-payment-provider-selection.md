# ADR 0034: Payment provider selection for boleto and Pix

- Status: Accepted (Asaas implemented; boleto go-live gated)
- Date: 2026-12-04
- Issue: [#10 — Spike: Boleto / PIX provider selection](https://github.com/luisfelipeluis49/actaz/issues/10)

## Context

ActaZ needs boleto and Pix collections for law-firm fees. Each firm is the provider account holder, completes its own KYC, and receives its collections directly into that account. ActaZ never holds, guarantees, sweeps, or moves firm funds. Provider credentials are tenant-scoped secrets, encrypted at rest and rotated/revoked per firm.

Legal-fee boleto go-live for issue #46 has a strict gate described below. The provider comparison and checked-date source list are in [payment-providers.md](../research/payment-providers.md).

Implementation note (#46): ActaZ now supports a firm-owned Asaas connection, encrypted per-firm credentials, boleto/Pix creation, and an idempotent webhook-to-ledger flow. Efí remains deferred. Production boleto remains blocked per firm until the written confirmation and dashboard/API demonstration below are recorded. No unverified protest or credit-bureau suppression field is sent; see [ADR 0042](0042-boleto-pix-charges.md) for the implemented request fields and the provider confirmations (resolved 2026-12-05).

## Decision

Recommend **Asaas as primary**, connected to each firm’s own Asaas account with that firm’s API key. Use **Efí as fallback**, connected to each firm’s own Efí account with that firm’s OAuth client credentials and Pix certificate. This is a provider integration choice; it does not authorize boleto go-live before the evidence gate in this ADR is met. [A1, A5, E1, E4]

Reject Asaas BaaS/subaccounts for now. Asaas terms §§5.1.5–5.1.7 make the parent account responsible for subaccount deficits, authorize debiting the parent and later recovering funds from the subaccount, and grant consent/mandates over subaccount transaction information and account actions. This conflicts with ActaZ’s firm-owned account boundary. BaaS also raises regulatory and LGPD role/data-allocation uncertainty under BCB Resolução Conjunta 16/2025. Reconsider only if a signed agreement proves direct settlement to each firm and expressly excludes any parent guarantee or liability. [A15, A16]

## Account onboarding and ownership

1. A firm opens and verifies its own Asaas account, completes provider KYC, and creates its own API key. An authorized firm administrator connects that key to the firm’s ActaZ profile. ActaZ validates the connection and stores the key encrypted and scoped to that `firm_id`.
2. For Efí fallback, the firm opens and verifies its own Efí account, completes KYC, creates an OAuth client, and obtains the required Pix certificate. The firm administrator connects the client ID, client secret, and certificate to that firm’s ActaZ profile; ActaZ stores them encrypted and scoped to that `firm_id`. [E4]
3. ActaZ creates charges only in the connected firm account. No parent account, marketplace split, platform fee deduction, pooled balance, guarantee, sweep, or funds transfer is part of the flow. The provider settles directly to the firm’s account.
4. The firm may disconnect or rotate credentials. Revoke old credentials at the provider, rotate encrypted values, and retain only the minimum provider identifiers and event history needed for reconciliation and audit. Never log credentials or expose one firm’s credentials to another tenant.
5. Existing charges remain attached to the provider account that created them. A provider switch applies only to new charges; reconcile and resolve existing charges through their original provider.

The owner does not need to create a platform provider account or add provider API keys to the shared `.env`. Webhook callback tokens are random, generated per firm, and stored encrypted with that firm’s connection. No shared payment secret or provider-key environment variable is used.

## Webhook and ledger flow

1. Authenticate the callback and resolve the connected firm/provider account. Before returning HTTP 2xx, persist the event in a durable inbox row scoped to the firm. Use the provider event ID as the idempotency key and enforce uniqueness on `(firm_id, provider, provider_event_id)`. Acknowledge only after the inbox transaction commits.
2. A worker claims pending inbox events and processes them asynchronously. Pending events remain recoverable after a crash; retries must not create duplicate receipts.
3. Verify the charge against the originating provider account and internal fee: provider charge ID, firm, amount, BRL currency, and current status. In one database transaction, update the charge/fee and create its ledger entry when eligible. Enforce unique `(firm_id, provider, provider_payment_id, entry_kind)` for ledger receipts.
4. For Asaas, key inbox rows by webhook event `id`. `PAYMENT_CONFIRMED` / `CONFIRMED` is not settled money. Only `PAYMENT_RECEIVED` / `RECEIVED` creates the provider ledger receipt and changes the fee to `pago`. Exclude `PAYMENT_RECEIVED_IN_CASH` from the provider receipt path; manual cash receipts use their separate workflow. [A5]
5. For Efí Pix, require the inbound webhook’s mTLS validation and use the Pix `endToEndId` as the provider event ID. For boleto, query the callback token before acknowledging and persist each returned status change using the provider token plus its incrementing notification-history `id` as the event ID; this handles the same token arriving again after a new change. Efí Pix callbacks have up to 8 automatic retries (9 attempts total). Outbound Pix API calls use the firm’s OAuth credentials and P12/PFX certificate. [E4–E6]
6. Reconcile webhook state and ledger entries against provider history, confirmation files, and the firm’s statement. Alert on missing, duplicate, reversed, refunded, or amount-mismatched records. A browser redirect is never proof of payment.

## Boleto and legal controls

### Issue #46 go-live gate: BLOCKED

**Boleto go-live for legal fees is BLOCKED** until an administrator records all four dated, referenced attestations for the selected provider: (a) written provider confirmation; (b) charge/API settings verified with protest and Serasa negativação disabled; (c) the dashboard protest feature demonstrated disabled or unavailable; and (d) Serasa/negativação demonstrated disabled or unavailable. Each document reference is limited to 120 characters. The demonstration must include every applicable provider dashboard action as well as the API and charge settings. “Not automatic” is insufficient: Asaas documents a dashboard protest notice and a separate Serasa negativação feature; Efí’s terms assign protest actions to the account holder. If the selected provider cannot establish the prohibition across these paths, legal-fee boletos remain disabled. [A7, A17, E19, E20]

For the Asaas adapter, **confirmed with Asaas (owner, 2026-12-05): there is no automatic protest or credit-bureau reporting and no API suppression field**; protest and negativação are manual dashboard actions only. The integration sends no suppression parameter, and the per-firm gate remains closed until all four attestations are recorded, because the manual actions remain available. See [ADR 0042](0042-boleto-pix-charges.md).

Use a registered cobrança boleto for legal fees, never a DM/duplicata or another mercantile title. CED art. 52 bars duplicatas and other mercantile titles for lawyer fees and says an invoice issued at the client’s request cannot be protested. It does not establish ActaZ’s separate ban on credit reporting; that prohibition is ActaZ’s `finance-legal-rules.md` rule 15. [A18]

### Charge terms and text

- Store the approved contract `multa` percentage and `juros` parameters with the fee and pass the exact snapshot to the provider. Do not let provider defaults silently set a legal term.
- Keep payer-visible descriptions and instructions generic. Do not put client identity, case number, court, facts, or strategy in free text. Apply a conservative ActaZ limit where a provider’s documented limit is unavailable and confirm provider-specific fields before release. [E1]
- Do not use provider NFS-e issuance as evidence of collection or write-off. Municipality coverage and tax configuration are separate from payment settlement. [A8, A13]

## Owner actions

- Each firm creates and verifies its own Asaas or Efí account and connects its own credentials through the firm’s ActaZ profile. No platform account is required.
- Keep each firm’s API key, OAuth client secret, Pix certificate, and webhook token in the encrypted per-firm credential store; enable rotation and revocation. The owner adds no provider credentials to shared `.env`.
- No payment-provider environment variable is required. Never put provider credentials or webhook tokens in docs or source control.
- Configure the ActaZ TLS callback endpoint. For Efí inbound Pix webhooks, configure mTLS trust and the firm-specific callback; for boleto notifications, implement token lookup against Efí’s API.
- Before #46 go-live, obtain and retain the written provider confirmation and demonstration required above, including dashboard controls and the registered boleto type. Approve the firm-level DPA/processor roles, subprocessors, data location/retention, fee schedule, credential rotation/revocation, and refund/reversal handling.

## Risks and trade-offs

- **Boleto prohibition relies on the firm.** Asaas confirmed (2026-12-05) that it never protests or reports automatically; the remaining risk is a manual dashboard action, which the per-firm attestation gate covers.
- **Credential operations move to every firm.** Each firm must maintain a provider account and authorize ActaZ’s connection. ActaZ must securely store, rotate, revoke, and scope each firm’s secrets and Efí certificates.
- **No BaaS parent liability is accepted.** Asaas’s subaccount terms can expose the parent to subaccount deficits and transaction/account mandates. Revisit only under the signed direct-settlement/no-parent-guarantee condition above; regulatory and LGPD roles also need to be resolved.
- **Efí sandbox limitation.** Its Pix homologation does not simulate successful payment/webhook for amounts over R$10, limiting realistic settlement testing. [E2, E3]
- **Fees and privacy terms can change.** Public pricing is indicative as checked 2026-12-04; firm-specific contracts and transaction mix may differ. Public privacy pages do not replace DPA review or establish all controller/processor roles and data residency.
- **NFS-e is not uniform.** Availability is municipality-specific and must not become a dependency for collection or write-off. [A8, A13]

## Consequences

- The payment adapter and credential store must be tenant-scoped; credentials are encrypted and rotated per firm.
- The durable webhook inbox and ledger enforce provider-event and receipt idempotency. The ledger remains ActaZ’s audit record; provider history and statements are evidence to reconcile against it.
- Firm-owned provider accounts receive the funds directly. ActaZ has no custody or collection balance and never guarantees, sweeps, or moves firm funds.
- Issue #46 cannot enable legal-fee boleto issuance until the documented go-live gate is satisfied.
