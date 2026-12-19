import { useState } from 'react';

import { formatEpochBR, isFutureEpoch, publicApiText } from '../../../i18n/publicApi';
import { Badge, Button } from '../../ui';
import { ConfirmDialog } from './ConfirmDialog';
import { KeyBadges } from './TokensTable';
import type { EventOption, WebhookRow } from './types';
import { useSubmit } from './useSubmit';
import { WebhookEditDialog } from './WebhookEditDialog';

const t = publicApiText.webhooks;

type Pending = { kind: 'rotate' | 'remove'; webhook: WebhookRow } | null;

function usePendingAction() {
    const [pending, setPending] = useState<Pending>(null);
    const { submit, processing, errors, setErrors } = useSubmit();
    const close = () => {
        setPending(null);
        setErrors({});
    };
    const confirm = () => {
        if (!pending) return;
        const { kind, webhook } = pending;
        if (kind === 'rotate') submit('post', `/adm/api/webhooks/${webhook.id}/rotate-secret`, {}, close);
        else submit('delete', `/adm/api/webhooks/${webhook.id}`, {}, close);
    };
    const error = errors.webhook ?? Object.values(errors)[0];
    return { pending, setPending, processing, error, confirm, close };
}

/** Webhook cards (solid surfaces) with Editar, Rotacionar segredo and Excluir. */
export function WebhooksList({ webhooks, events }: { webhooks: WebhookRow[]; events: EventOption[] }) {
    const [editing, setEditing] = useState<WebhookRow | null>(null);
    const { pending, setPending, processing, error, confirm, close } = usePendingAction();
    if (webhooks.length === 0) {
        return (
            <p className="rounded-card border border-border bg-surface p-4 text-sm text-foreground-muted">{t.empty}</p>
        );
    }
    return (
        <>
            <ul className="space-y-3" aria-label={t.title}>
                {webhooks.map((webhook) => (
                    <WebhookCard key={webhook.id} webhook={webhook} onEdit={setEditing} onAction={setPending} />
                ))}
            </ul>
            {editing && (
                <WebhookEditDialog
                    key={editing.id}
                    webhook={editing}
                    events={events}
                    onClose={() => setEditing(null)}
                />
            )}
            <WebhookConfirm
                pending={pending}
                processing={processing}
                error={error}
                onConfirm={confirm}
                onClose={close}
            />
        </>
    );
}

type CardProps = { webhook: WebhookRow; onEdit: (w: WebhookRow) => void; onAction: (p: Pending) => void };

function WebhookCard({ webhook, onEdit, onAction }: CardProps) {
    return (
        <li data-webhook-id={webhook.id} className="rounded-card border border-border bg-surface p-4 shadow-elev-1">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <h3 className="min-w-0 font-medium break-words text-foreground">{webhook.name}</h3>
                <WebhookBadges webhook={webhook} />
            </div>
            <p className="mt-1 font-mono text-sm break-all text-foreground-muted">{webhook.url}</p>
            <p className="mt-3 text-sm font-medium text-foreground">{t.eventsLabel}</p>
            <div className="mt-1">
                <KeyBadges keys={webhook.events} />
            </div>
            <div className="mt-4 flex flex-wrap gap-2">
                <Button size="sm" variant="secondary" data-action="edit" onClick={() => onEdit(webhook)}>
                    {t.edit}
                    <span className="sr-only"> {webhook.name}</span>
                </Button>
                <Button
                    size="sm"
                    variant="secondary"
                    data-action="rotate-secret"
                    onClick={() => onAction({ kind: 'rotate', webhook })}
                >
                    {t.rotate}
                    <span className="sr-only"> {webhook.name}</span>
                </Button>
                <Button
                    size="sm"
                    variant="danger"
                    data-action="remove"
                    onClick={() => onAction({ kind: 'remove', webhook })}
                >
                    {t.remove}
                    <span className="sr-only"> {webhook.name}</span>
                </Button>
            </div>
        </li>
    );
}

function WebhookBadges({ webhook }: { webhook: WebhookRow }) {
    const inGrace = isFutureEpoch(webhook.previous_secret_expires_at);
    return (
        <div className="flex flex-wrap gap-1">
            <Badge
                tone={webhook.active ? 'success' : 'neutral'}
                dot
                data-status={webhook.active ? 'active' : 'inactive'}
            >
                {webhook.active ? t.statusActive : t.statusInactive}
            </Badge>
            {inGrace && (
                <Badge tone="warning" data-grace>
                    {t.grace} {formatEpochBR(webhook.previous_secret_expires_at)}
                </Badge>
            )}
        </div>
    );
}

type ConfirmProps = {
    pending: Pending;
    processing: boolean;
    error?: string;
    onConfirm: () => void;
    onClose: () => void;
};

function WebhookConfirm({ pending, ...rest }: ConfirmProps) {
    const rotate = pending?.kind === 'rotate';
    return (
        <ConfirmDialog
            open={pending !== null}
            title={rotate ? t.rotateTitle : t.removeTitle}
            body={rotate ? t.rotateBody : t.removeBody}
            confirmLabel={rotate ? t.rotate : t.remove}
            tone={rotate ? 'primary' : 'danger'}
            {...rest}
        />
    );
}
