import { Link, router } from '@inertiajs/react';
import { captureText } from '../../i18n/capture';
import { Badge, type BadgeTone, Button } from '../ui';
import type { MemberOption } from './CaptureFilters';
import { crmField } from './Fields';

export interface InboxEntry {
    id: number;
    contact_id: number;
    contact_name: string;
    contact_type: string;
    interaction_id: number | null;
    channel: keyof typeof captureText.channels;
    entry_point: string | null;
    whatsapp_thread_id: number | null;
    portal_requirement_id: number | null;
    portal_case_id: number | null;
    status: 'pending' | 'handled';
    assigned_user_id: number | null;
    assigned_user_name: string | null;
    assigned_at: number | null;
    handled_by_user_id: number | null;
    handled_by_user_name: string | null;
    handled_at: number | null;
    potential_duplicate: boolean;
    duplicate_candidate_ids: number[];
    needs_human_reply: boolean;
    matched_by: string | null;
    revision: number;
    captured_at: number;
}

function formatTs(ts: number): string {
    return new Intl.DateTimeFormat('pt-BR', {
        dateStyle: 'short',
        timeStyle: 'short',
        timeZone: 'America/Sao_Paulo',
    }).format(new Date(ts * 1000));
}

const channelTones: Record<string, BadgeTone> = {
    whatsapp: 'success',
    website_form: 'info',
    website_chatbot: 'info',
    client_portal: 'gold',
};

const linkClass = 'ax-focus-ring rounded-sm text-foreground underline-offset-2 hover:underline';

function EntryBadges({ entry }: { entry: InboxEntry }) {
    const handled = entry.status === 'handled';
    return (
        <div className="flex flex-wrap items-center gap-2">
            <Badge tone={channelTones[entry.channel] ?? 'neutral'}>
                {captureText.channels[entry.channel] ?? entry.channel}
            </Badge>
            <Badge tone={handled ? 'neutral' : 'warning'}>
                {handled ? captureText.statuses.handled : captureText.statuses.pending}
            </Badge>
            {entry.potential_duplicate && <Badge tone="danger">{captureText.markers.potentialDuplicate}</Badge>}
            {entry.needs_human_reply && <Badge tone="warning">{captureText.markers.needsHumanReply}</Badge>}
        </div>
    );
}

function EntryLinks({ entry }: { entry: InboxEntry }) {
    return (
        <div className="flex flex-wrap gap-3 text-xs font-medium">
            <Link href={`/erp/crm/contacts/${entry.contact_id}`} className={linkClass}>
                {captureText.actions.openContact}
            </Link>
            {entry.whatsapp_thread_id && (
                <Link href={`/erp/crm/whatsapp/${entry.whatsapp_thread_id}`} className={linkClass}>
                    {captureText.actions.openWhatsapp}
                </Link>
            )}
            {entry.portal_case_id && (
                <Link href={`/erp/juridico/cases/${entry.portal_case_id}`} className={linkClass}>
                    {captureText.actions.openPortalRequest}
                </Link>
            )}
        </div>
    );
}

function assignEntry(entry: InboxEntry, nextUserId: string) {
    router.post(
        `/erp/crm/captura/${entry.id}/atribuir`,
        { assigned_user_id: nextUserId ? Number(nextUserId) : null, expected_revision: entry.revision },
        { preserveScroll: true },
    );
}

function toggleStatus(entry: InboxEntry) {
    const nextStatus = entry.status === 'pending' ? 'handled' : 'pending';
    router.post(
        `/erp/crm/captura/${entry.id}/status`,
        { status: nextStatus, expected_revision: entry.revision },
        { preserveScroll: true },
    );
}

function EntryActions({ entry, members }: { entry: InboxEntry; members: MemberOption[] }) {
    return (
        <div className="flex flex-wrap items-center gap-2">
            <select
                aria-label={captureText.filters.assigned}
                value={entry.assigned_user_id ? String(entry.assigned_user_id) : ''}
                onChange={(e) => assignEntry(entry, e.target.value)}
                className={`${crmField} w-auto py-1.5 text-xs`}
            >
                <option value="">{captureText.actions.assignPlaceholder}</option>
                {members.map((m) => (
                    <option key={m.user_id} value={String(m.user_id)}>
                        {m.name}
                    </option>
                ))}
            </select>
            <Button variant="secondary" size="sm" onClick={() => toggleStatus(entry)}>
                {entry.status === 'pending' ? captureText.actions.markHandled : captureText.actions.reopen}
            </Button>
        </div>
    );
}

/** One captured lead in the inbox list (solid row). */
export function CaptureEntry({
    entry,
    members,
    canManage,
}: {
    entry: InboxEntry;
    members: MemberOption[];
    canManage: boolean;
}) {
    return (
        <li className="flex flex-col gap-3 p-4 md:flex-row md:items-center md:justify-between">
            <div className="space-y-1">
                <EntryBadges entry={entry} />
                <div className="flex flex-wrap items-center gap-2 text-sm">
                    <Link href={`/erp/crm/contacts/${entry.contact_id}`} className={`${linkClass} font-semibold`}>
                        {entry.contact_name}
                    </Link>
                    {entry.entry_point && <span className="text-xs text-foreground-muted">({entry.entry_point})</span>}
                    <span className="text-xs text-foreground-muted tabular-nums">{formatTs(entry.captured_at)}</span>
                </div>
                <EntryLinks entry={entry} />
            </div>
            {canManage && <EntryActions entry={entry} members={members} />}
        </li>
    );
}
