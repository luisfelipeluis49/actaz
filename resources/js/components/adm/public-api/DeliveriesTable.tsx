import { formatEpochBR, publicApiText, sanitizeError, shortId } from '../../../i18n/publicApi';
import {
    Badge,
    type BadgeTone,
    Button,
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import type { DeliveryRow, WebhookRow } from './types';
import { useSubmit } from './useSubmit';

const t = publicApiText.deliveries;

const STATUS_TONE: Record<string, BadgeTone> = { pending: 'info', delivered: 'success', failed: 'danger' };

/** The redeliver route takes the numeric row id, not the `delivery_id` UUID. */
export function redeliverUrl(delivery: DeliveryRow): string {
    return `/adm/api/webhooks/${delivery.webhook_id}/deliveries/${delivery.id}/redeliver`;
}

type Props = { deliveries: DeliveryRow[]; webhooks: WebhookRow[] };

/** Recent deliveries log: always a solid table. */
export function DeliveriesTable({ deliveries, webhooks }: Props) {
    const names = new Map(webhooks.map((w) => [w.id, w.name]));
    const { submit, processing } = useSubmit();
    return (
        <Table caption={t.caption} captionHidden>
            <TableHead>
                <tr>
                    {t.columns.map((label) => (
                        <TableHeaderCell key={label}>{label}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {deliveries.length === 0 && <TableEmpty colSpan={t.columns.length}>{t.empty}</TableEmpty>}
                {deliveries.map((delivery) => (
                    <DeliveryTableRow
                        key={delivery.id}
                        delivery={delivery}
                        webhookName={names.get(delivery.webhook_id) ?? t.unknownWebhook}
                        disabled={processing}
                        onRedeliver={() => submit('post', redeliverUrl(delivery))}
                    />
                ))}
            </TableBody>
        </Table>
    );
}

type RowProps = { delivery: DeliveryRow; webhookName: string; disabled: boolean; onRedeliver: () => void };

function DeliveryTableRow({ delivery: d, webhookName, disabled, onRedeliver }: RowProps) {
    const error = sanitizeError(d.last_error);
    return (
        <TableRow data-delivery-id={d.id}>
            <TableCell className="font-mono text-sm">{d.event_name}</TableCell>
            <TableCell className="font-mono text-sm" title={d.delivery_id}>
                {shortId(d.delivery_id)}
            </TableCell>
            <TableCell className="min-w-32">{webhookName}</TableCell>
            <TableCell>
                <Badge tone={STATUS_TONE[d.status] ?? 'neutral'} dot data-status={d.status}>
                    {publicApiText.deliveryStatus[d.status] ?? d.status}
                </Badge>
            </TableCell>
            <TableCell className="tabular-nums">
                {d.attempts}/{d.max_attempts}
            </TableCell>
            <TableCell className="tabular-nums">{d.last_http_status ?? '—'}</TableCell>
            <TableCell
                className="max-w-64 min-w-40 text-sm break-words text-foreground-muted"
                title={d.last_error ?? undefined}
            >
                {error}
            </TableCell>
            <TableCell className="tabular-nums">{formatEpochBR(d.delivered_at ?? d.created_at)}</TableCell>
            <TableCell>
                {d.status !== 'pending' && (
                    <RedeliverButton event={d.event_name} disabled={disabled} onClick={onRedeliver} />
                )}
            </TableCell>
        </TableRow>
    );
}

function RedeliverButton({ event, disabled, onClick }: { event: string; disabled: boolean; onClick: () => void }) {
    return (
        <Button
            size="sm"
            variant="secondary"
            data-action="redeliver"
            disabled={disabled}
            onClick={onClick}
            aria-label={t.redeliverLabel(event)}
        >
            {t.redeliver}
        </Button>
    );
}
