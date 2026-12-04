# ADR 0034: Payment provider selection for boleto and Pix

- Status: Proposed
- Date: 2026-12-04
- Issue: [#10 — Spike: Boleto / PIX provider selection](https://github.com/luisfelipeluis49/actaz/issues/10)

## Context

ActaZ needs boleto and Pix collections for firm legal fees. Each law firm must be the merchant and receive directly into its own provider account. ActaZ must not hold, pool, or route a firm’s or client’s funds. Legal-fee boletos must never be protested or sent to a credit bureau (CED art. 52); do not infer this restriction from absence of a field in public docs.

The provider comparison and checked-date sources are in [payment-providers.md](../research/payment-providers.md).

## Decision

Recommend **Asaas primary**, through a formally approved BaaS/subaccount arrangement, and **Efí fallback**, with each firm connecting its own Efí account. The primary/fallback designation remains conditional on written provider confirmation that protesto and credit-bureau negativação cannot be triggered for ActaZ legal-fee charges. A provider that cannot confirm both controls is not acceptable for these boletos.

Asaas subaccounts keep each firm’s customers and charges under that firm’s account, support boleto, Pix, card, webhooks, and NFS-e, and provide public small-business rates. The BaaS path requires prior provider enablement, firm KYC, disclosure of Asaas as provider, and a production regulatory evaluation period with temporary account/volume limits. Efí is the fallback because a firm-owned account, due-date boleto, immediate and due-date Pix, OAuth2/mTLS security, webhook notifications, and daily confirmation files are documented. [A1–A10, E1–E9]

## Account onboarding and ownership

1. ActaZ’s owner opens the platform’s legal-entity Asaas account and obtains written enablement for BaaS/subaccounts. No charges may be created from the parent balance.
2. A firm submits its own legal entity and authorized representative details in the provider onboarding; Asaas completes its KYC and account approval. ActaZ stores the provider subaccount ID and API key as a firm-scoped encrypted secret. BaaS touchpoints show the Asaas identification/branding required by the provider.
3. All charge creation and payment lookups use the firm’s subaccount key. No platform split or fee is attached to legal-fee charges. The firm’s Asaas subaccount is the beneficiary and receives the proceeds into its own separate Asaas account.
4. For Efí fallback, the firm first opens/approves its own Efí account, creates API credentials and the required Pix client certificate, then connects them to its ActaZ firm profile. Store credentials and certificate encrypted and scoped to that firm. Collections are created only in that firm’s Efí account.
5. Disconnecting a firm revokes/forgets that firm’s credentials after retained reconciliation requirements are met. Provider credentials must never be logged or exposed to other tenants.

## Webhook and ledger flow

For Asaas, register one charge webhook per subaccount, all pointing to ActaZ’s TLS callback endpoint, each with its own random `authToken`. Match the incoming `asaas-access-token` to the firm/subaccount and validate it in constant time. Persist the event before returning HTTP 2xx, then process asynchronously. Use provider event `id` as the webhook deduplication key. [A5, A6]

For a payment event, load the corresponding charge from that firm’s Asaas account and verify paid status, amount, BRL currency, firm, and internal fee reference. Only then change the fee to `pago` and append one ledger receipt entry. Enforce uniqueness on `(firm_id, provider, provider_payment_id, entry_kind)` so retries and repeated status updates cannot add a second entry. Keep webhook event, provider charge ID, internal fee ID, and ledger entry linked for audit. Reconcile provider charges/payments and statements to ledger records; alert on missing, duplicate, reversed, refunded, and amount-mismatch records. Treat webhook callbacks as at-least-once, and never use a browser redirect as settlement proof.

## Boleto and legal controls

- Store the approved contract `multa` and `juros` parameters with the fee and pass the exact snapshot to the provider. No provider default may silently set a legal term.
- Keep the boleto and Pix free text generic. Do not put client identity, case number, court, facts, or strategy in payer-visible descriptions or instructions.
- Do not integrate Asaas’s `paymentDunnings`/credit-bureau endpoint, protesto, PEFIN, or equivalent actions. Disable the provider controls at the account level where available. Before go-live, require written Asaas and Efí confirmation for both non-protest and non-negative reporting at account and charge level. If either provider cannot prove this, pause its legal-fee boleto path.
- Validate boleto rendering and overdue calculation under the firm’s actual contracts before a production pilot.

## Owner actions

- Create the Asaas platform account; request BaaS/subaccount contracting, regulatory onboarding requirements, fee schedule, supported NFS-e cities, and explicit legal-fee protest/negativação restrictions.
- Owner creates this platform `.env` entry; do not commit or share its value: `ASAAS_API_KEY`. Generate each firm’s Asaas webhook token separately and store it with that firm’s subaccount key in the encrypted secret store.
- Owner provisions the fallback Efí TLS callback endpoint. Each firm’s Efí credentials and Pix client certificate are encrypted tenant secrets, not shared `.env` values.
- Procure and approve the provider DPA/processor terms, subprocessors, data locations, retention, breach notice, and account termination/export process.

## Risks and trade-offs

- Asaas’s BaaS is not a self-serve switch: provider approval, BaaS branding, KYC, new-account review, and limited evaluation-period volume may delay multi-tenant onboarding. Per-subaccount fees are contract-specific.
- Public sources do not establish per-charge deny controls for protesto and negativação. This is a launch blocker until contract and account settings demonstrate the hard prohibition.
- Efí’s split API model is not selected; each firm must bring an account. Pix requires per-firm certificate management. Its sandbox does not simulate a successful payment webhook for Pix charges above R$10.
- Published fees are indicative, checked 2026-12-04; negotiated fees, non-settled boleto fees, transfer costs, and subaccount charges can change total cost. A R$100 assumed Pix ticket is used for percentage-fee scenarios.
- Public privacy pages do not replace a negotiated DPA or prove processor/controller roles and data residency. Legal/procurement review remains required.
- NFS-e availability is municipality-specific and should not become a dependency for collection/write-off. Asaas’s docs note the national NFS-e portal transition for Simples Nacional issuers from 2026-11-01.

## Consequences

- The provider adapter must be tenant-scoped and secrets must be encrypted per firm.
- The ledger remains ActaZ’s audit record; provider balance/extrato and webhook notifications are external evidence to reconcile against it.
- Firms receive funds in provider-owned accounts; ActaZ has no collection or custody balance.
- Boleto protest/negative reporting stays prohibited regardless of provider capability.
