import { Link, usePage } from '@inertiajs/react';
import { useEffect, useRef } from 'react';

import { formatTimestampBR } from '../../../i18n/cases';
import { contactSources, contactTypes } from '../../../i18n/crm';
import { inboxText as text } from '../../../i18n/crm-inbox';
import { Avatar, Badge, Button, Facts, FormField, Notice, Select } from '../../ui';
import { Beside } from '../Beside';
import { isoOf } from '../dates';
import { CrmIcon, type CrmIconName } from '../icons';
import { SplitDetail } from '../SplitView';
import type { InboxEntry, MemberOption } from './types';
import type { InboxActions } from './useInboxActions';

type PaneProps = { entry: InboxEntry; members: MemberOption[]; canManage: boolean; actions: InboxActions };

function Heading({ entry }: { entry: InboxEntry }) {
    const arrived = `${text.arrived.toLowerCase()} ${formatTimestampBR(isoOf(entry.captured_at))}`;
    return (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
            <Avatar name={entry.contact_name} size="md" />
            <div className="min-w-0 flex-1 basis-48">
                <h2 className="text-[1.0625rem] leading-snug font-semibold [overflow-wrap:anywhere]">
                    {entry.contact_name}
                </h2>
                <p className="mt-0.5 text-sm text-foreground-muted">
                    {contactTypes[entry.contact_type] ?? entry.contact_type}, {arrived}
                </p>
            </div>
            <div className="flex flex-wrap gap-2 empty:hidden">
                {entry.needs_human_reply && <Badge tone="warning">{text.replies}</Badge>}
                {entry.potential_duplicate && <Badge tone="info">{text.duplicates}</Badge>}
            </div>
        </div>
    );
}

function Assignee({ entry, members, actions }: Omit<PaneProps, 'canManage'>) {
    const { auth } = usePage<{ auth: { user: { id: number } } }>().props;
    const me = members.find(({ user_id }) => user_id === auth.user.id);
    const chosen = entry.assigned_user_id;
    const settled = useRef(false);
    useEffect(() => {
        settled.current = true;
    }, []);
    return (
        <div className="flex max-w-md items-end gap-2">
            <FormField id={`entry-${entry.id}-assignee`} label={text.responsible} className="min-w-0 flex-1">
                <Select
                    value={chosen ? String(chosen) : ''}
                    aria-busy={actions.busy === 'atribuir' || undefined}
                    onChange={(event) =>
                        actions.assign(entry, members.find((m) => String(m.user_id) === event.target.value) ?? null)
                    }
                >
                    <option value="">{text.unassigned}</option>
                    {members.map(({ user_id, name }) => (
                        <option key={user_id} value={String(user_id)}>
                            {name}
                        </option>
                    ))}
                </Select>
            </FormField>
            {me && chosen !== me.user_id && (
                <Beside settled={settled}>
                    <Button
                        variant="secondary"
                        loading={actions.busy === 'atribuir'}
                        onClick={() => actions.assign(entry, me)}
                    >
                        {text.take}
                    </Button>
                </Beside>
            )}
        </div>
    );
}

type Destination = { href: string; icon: CrmIconName; label: string; hint: string };

function destinationsOf(entry: InboxEntry): Destination[] {
    const { contact_id, whatsapp_thread_id, portal_case_id } = entry;
    const all = [
        { href: `/erp/crm/contacts/${contact_id}`, icon: 'people', label: text.contact, hint: text.contactHint },
        whatsapp_thread_id && {
            href: `/erp/crm/whatsapp/${whatsapp_thread_id}`,
            icon: 'whatsapp',
            label: text.conversation,
            hint: text.conversationHint,
        },
        portal_case_id && {
            href: `/erp/juridico/cases/${portal_case_id}`,
            icon: 'documentos',
            label: text.request,
            hint: text.requestHint,
        },
    ];
    return all.filter(Boolean) as Destination[];
}

/** Where the work on an entry happens. */
function Destinations({ entry }: { entry: InboxEntry }) {
    return (
        <nav aria-label={text.open} className="divide-y divide-border rounded-card border border-border">
            {destinationsOf(entry).map(({ href, icon, label, hint }) => (
                <Link
                    key={label}
                    href={href}
                    className="group ax-focus-ring flex items-center gap-3 px-4 py-3 first:rounded-t-card last:rounded-b-card hover:bg-surface-subtle"
                >
                    <CrmIcon name={icon} className="size-5 shrink-0 text-foreground-muted" />
                    <span className="min-w-0 flex-1">
                        <span className="block text-sm font-medium text-foreground">{label}</span>
                        <span className="block text-xs text-foreground-muted">{hint}</span>
                    </span>
                    <CrmIcon
                        name="go"
                        className="size-4 shrink-0 text-foreground-muted transition-transform group-hover:translate-x-0.5"
                    />
                </Link>
            ))}
        </nav>
    );
}

function factsOf(entry: InboxEntry, canManage: boolean) {
    const { channel, handled_at, handled_by_user_name } = entry;
    const handled = handled_at !== null && {
        label: text.handledBy,
        value: text.handledAt(handled_by_user_name, formatTimestampBR(isoOf(handled_at))),
    };
    const responsible = !canManage && {
        label: text.responsible,
        value: entry.assigned_user_name ?? text.unassigned,
    };
    const from = text.entryPoint(entry.entry_point);
    const facts = [
        { label: text.channel, value: contactSources[channel] ?? channel },
        from !== null && { label: text.from, value: from },
        responsible,
        handled,
    ];
    return facts.filter((fact) => fact !== false);
}

/** One entry: how it came in, who has it, where to work on it and the button that settles it. */
export function InboxEntryPane({ entry, members, canManage, actions }: PaneProps) {
    const pending = entry.status === 'pending';
    const settle = canManage && (
        <div className="flex justify-end">
            <Button
                variant={pending ? 'primary' : 'secondary'}
                loading={actions.busy === 'status'}
                onClick={() => actions.toggle(entry)}
            >
                {pending ? text.handle : text.reopen}
            </Button>
        </div>
    );
    return (
        <SplitDetail
            id={entry.id}
            label={text.details(entry.contact_name)}
            header={<Heading entry={entry} />}
            footer={settle}
        >
            <div className="space-y-6">
                {entry.potential_duplicate && <Notice tone="info">{text.duplicateNotice}</Notice>}
                <Facts columns={2} items={factsOf(entry, canManage)} />
                {canManage && <Assignee entry={entry} members={members} actions={actions} />}
                <Destinations entry={entry} />
            </div>
        </SplitDetail>
    );
}
