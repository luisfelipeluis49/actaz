# ActaZ Outbound Webhooks

ActaZ delivers signed HTTPS webhooks for selected firm events. Payloads intentionally contain **only resource identifiers**—never publication text, case titles, or personal data (LGPD & Art. 189 CPC). Sealed cases (`is_sealed = true`) never emit webhooks.

## Payload Contract

```json
{
  "event": "case.created",
  "delivery_id": "550e8400-e29b-41d4-a716-446655440000",
  "firm_id": 42,
  "occurred_at": "2026-12-19T14:30:00Z",
  "resource_type": "legal_case",
  "resource_id": 108
}
```

Supported events:
- `case.created`, `case.updated` (`resource_type`: `legal_case`)
- `deadline.created`, `deadline.filed` (`resource_type`: `deadline`)
- `publication.captured` (`resource_type`: `publication`)
- `hearing.scheduled` (`resource_type`: `hearing`)

Fetch full authorized details via the Public API (`/api/v1/cases/{id}`, `/api/v1/deadlines`) using a Personal Access Token.

## Headers & Signature Format

Every delivery includes:
- `Content-Type: application/json`
- `X-ActaZ-Event: <event_name>`
- `X-ActaZ-Delivery: <delivery_id>`
- `X-ActaZ-Timestamp: <unix_timestamp_seconds>`
- `X-ActaZ-Signature: t=<unix_timestamp_seconds>,v1=<hex_hmac_sha256>`

During a 24-hour secret rotation grace window, `X-ActaZ-Signature` includes two `v1=` values (the new secret and the previous secret):

```text
X-ActaZ-Signature: t=1797690600,v1=<new_sig>,v1=<prev_sig>
```

The signed payload is the UTF-8 string `"{timestamp}.{raw_body}"`, signed with HMAC-SHA256 using your webhook signing secret.

## Verification

1. Parse `t` and all `v1` values from `X-ActaZ-Signature` and verify `t` matches `X-ActaZ-Timestamp`.
2. Reject the request if `|now_unix_secs - t| > 300` (5-minute replay window).
3. Compute `expected = hex(HMAC-SHA256(secret, "{t}.{raw_body}"))`.
4. Accept if any `v1` matches `expected` using a **constant-time comparison**.

### TypeScript (Node.js) Example

```ts
import crypto from 'node:crypto';

export function verifyActaZWebhook(
  secret: string,
  timestampHeader: string,
  signatureHeader: string,
  rawBody: string,
  nowSecs = Math.floor(Date.now() / 1000),
): boolean {
  const parts = signatureHeader.split(',').map((p) => p.trim());
  const tsPart = parts.find((p) => p.startsWith('t='));
  const sigs = parts.filter((p) => p.startsWith('v1=')).map((p) => p.slice(3));
  if (!tsPart || sigs.length === 0) return false;

  const ts = Number(tsPart.slice(2));
  if (!Number.isInteger(ts) || String(ts) !== timestampHeader.trim()) return false;
  if (Math.abs(nowSecs - ts) > 300) return false;

  const expected = crypto
    .createHmac('sha256', secret)
    .update(`${ts}.${rawBody}`, 'utf8')
    .digest();

  return sigs.some((hexSig) => {
    const actual = Buffer.from(hexSig, 'hex');
    return actual.length === expected.length && crypto.timingSafeEqual(actual, expected);
  });
}
```

### Delivery & Retries

- Endpoints must use `https://` with a public IP address; redirects are not followed and requests time out after 10 seconds.
- Any `2xx` status marks the delivery as `delivered`.
- Failed attempts retry up to 5 times with exponential backoff (`1m`, `5m`, `15m`, `60m`), and administrators can trigger manual redelivery from `/adm/api`.
