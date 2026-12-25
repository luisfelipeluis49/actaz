import { router } from '@inertiajs/react';

import { whatsappText } from '../../../i18n/whatsapp';
import { Badge, type BadgeTone, Button, Facts, Notice } from '../../ui';
import { useGuardedVisit } from '../useGuardedVisit';

const text = whatsappText.check;

/** Where the page moves the focus after saving or checking, so that the answer is read. */
export const STATUS_ID = 'whatsapp-status';

export function showStatus() {
    document.getElementById(STATUS_ID)?.focus();
}

export interface ConnectionProp {
    id: number;
    waba_id: string;
    phone_number_id: string;
    display_phone_number: string | null;
    status: 'connected' | 'disconnected' | 'error';
    revision: number;
    configured_at: number | null;
    configured_by_name: string | null;
    last_webhook_at: number | null;
    last_error_code: string | null;
    number_verified_at: number | null;
    subscribed_at: number | null;
    checked_at: number | null;
    unreadable_message_at: number | null;
    verified_name: string | null;
    meta_display_phone: string | null;
    app_name: string | null;
    has_access_token: boolean;
    has_verify_token: boolean;
    /** The stored word cannot be opened, so Meta cannot verify the webhook again until somebody types another (#519). */
    verify_token_unreadable: boolean;
}

function formatTs(ts: number | null): string {
    if (!ts) return '—';
    return new Intl.DateTimeFormat('pt-BR', {
        dateStyle: 'short',
        timeStyle: 'short',
        timeZone: 'America/Sao_Paulo',
    }).format(new Date(ts * 1000));
}

const TONES: Record<ConnectionProp['status'], BadgeTone> = {
    connected: 'success',
    error: 'warning',
    disconnected: 'neutral',
};

function StatusLine({ connection }: { connection: ConnectionProp | null }) {
    const label = connection
        ? (whatsappText.connectionStatus[connection.status] ?? connection.status)
        : whatsappText.connectionStatus.notConfigured;
    return (
        <div className="flex flex-wrap items-center gap-2">
            <Badge tone={connection ? TONES[connection.status] : 'neutral'} className="whitespace-normal">
                {label}
            </Badge>
            {connection && <span className="text-xs text-foreground-muted">Revisão #{connection.revision}</span>}
        </div>
    );
}

/** Why the connection is not up, or why the last check of one that is up did not finish. */
function Reason({ connection }: { connection: ConnectionProp }) {
    const { status, last_error_code: code } = connection;
    if (!code || status === 'disconnected') return null;
    const lead = status === 'connected' ? text.keptConnected : text.savedNotConnected;
    return (
        <Notice tone="warning" className="mt-4" role="status">
            {lead} {text.reasons[code] ?? text.reasons.refused}
        </Notice>
    );
}

function numberFact(connection: ConnectionProp) {
    if (!connection.number_verified_at) return text.notYet;
    const seen = [connection.meta_display_phone, connection.verified_name].filter(Boolean).join(' · ');
    if (!seen) return formatTs(connection.number_verified_at);
    return (
        <>
            {seen}
            <span className="mt-1 block text-xs text-foreground-muted">{text.numberHint}</span>
        </>
    );
}

function parts(connection: ConnectionProp, asksMeta: boolean) {
    const subscribed = connection.subscribed_at ? text.yesSince(formatTs(connection.subscribed_at)) : text.notYet;
    const webhook = connection.last_webhook_at ? formatTs(connection.last_webhook_at) : text.noWebhookYet;
    const who = text.by(connection.configured_by_name ?? '—', formatTs(connection.configured_at));
    return [
        { label: text.saved, value: who },
        { label: text.number, value: asksMeta ? numberFact(connection) : text.simulated },
        asksMeta && connection.app_name ? { label: text.app, value: connection.app_name } : null,
        { label: text.subscribed, value: asksMeta ? subscribed : text.simulated },
        { label: whatsappText.hints.lastWebhook, value: webhook },
    ];
}

/** The state of each part of the connection. */
export function ConnectionStatus({ connection, asksMeta }: { connection: ConnectionProp | null; asksMeta: boolean }) {
    return (
        <div id={STATUS_ID} tabIndex={-1} className="ax-focus-ring rounded-control">
            <StatusLine connection={connection} />
            {connection && <Reason connection={connection} />}
            {connection && <Facts className="mt-4" items={parts(connection, asksMeta)} />}
            {connection?.unreadable_message_at && (
                <Notice tone="warning" className="mt-4">
                    {text.unreadable(formatTs(connection.unreadable_message_at))}
                </Notice>
            )}
        </div>
    );
}

export function CheckAgain({ firmId }: { firmId: number }) {
    const { submitting, run } = useGuardedVisit();
    const check = () =>
        run((done) =>
            router.post(`/adm/whatsapp/${firmId}/check`, {}, { preserveScroll: true, onSuccess: showStatus, ...done }),
        );
    return (
        <Button variant="secondary" size="sm" loading={submitting} onClick={check}>
            {text.again}
        </Button>
    );
}
