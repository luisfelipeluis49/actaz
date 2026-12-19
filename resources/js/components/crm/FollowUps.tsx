import { router } from '@inertiajs/react';
import { useState } from 'react';
import { formatIsoDateBR, formatTimestampBR } from '../../i18n/cases';
import { followUpCancelReasons, followUpStatuses, followUpText as text } from '../../i18n/crm';
import { Badge, type BadgeTone, buttonClasses } from '../ui';
import { crmButton } from './Fields';
import { usePendingFocus } from './focus';

export interface FollowUp {
    id: number;
    opportunity_id: number;
    contact_id: number;
    contact_name: string;
    opportunity_title: string;
    sequence: number;
    due_on: string;
    status: keyof typeof followUpStatuses;
    cancel_reason: keyof typeof followUpCancelReasons | null;
    responsible_member_id: number | null;
    responsible_name: string | null;
    done_at: string | null;
    done_by_name: string | null;
    can_handle: boolean;
}

export const crmSecondaryButton = buttonClasses('secondary', 'md', 'aria-disabled:opacity-55');

const statusTones: Record<FollowUp['status'], BadgeTone> = {
    due: 'warning',
    pending: 'info',
    done: 'success',
    cancelled: 'neutral',
};

export const firstActionId = (id: number) => `follow-up-${id}-first-action`;

const statusFocusId = (id: number) => `follow-up-${id}-status`;

/** The follow-up's situation in words: due date, status and, when it stopped, why. */
export function FollowUpStatus({ followUp }: { followUp: FollowUp }) {
    let detail = '';
    if (followUp.status === 'cancelled' && followUp.cancel_reason) {
        detail = ` — ${followUpCancelReasons[followUp.cancel_reason]}`;
    } else if (followUp.status === 'done' && followUp.done_at) {
        detail = ` — ${text.doneBy(followUp.done_by_name ?? '—', formatTimestampBR(followUp.done_at))}`;
    }
    return (
        <span id={statusFocusId(followUp.id)} tabIndex={-1} className="ax-focus-ring rounded-sm">
            <Badge tone={statusTones[followUp.status]}>{followUpStatuses[followUp.status]}</Badge>
            {detail && <span className="text-foreground-muted">{detail}</span>}
        </span>
    );
}

type ActionProps = {
    followUp: FollowUp;
    label: string;
    onDone: (message: string, error?: boolean) => void;
    onRemoved?: (message: string) => void;
};

function useFollowUpSend({ followUp, label, onDone, onRemoved }: ActionProps) {
    const [busy, setBusy] = useState(false);
    const focusAfterRender = usePendingFocus();

    function succeeded(action: 'completion' | 'cancellation') {
        const message = action === 'completion' ? text.completedNotice(label) : text.cancelledNotice(label);
        if (onRemoved) return onRemoved(message);
        onDone(message);
        focusAfterRender([statusFocusId(followUp.id)]);
    }

    function send(action: 'completion' | 'cancellation', data: Record<string, boolean> = {}) {
        if (busy) return;
        router.post(`/erp/crm/follow-ups/${followUp.id}/${action}`, data, {
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: () => {
                if (!data.open_interaction) succeeded(action);
            },
            onError: (errors) => onDone(errors.follow_up ?? Object.values(errors)[0] ?? '', true),
        });
    }

    return { busy, send };
}

/**
 * Done and manual-cancel actions (rule 6: the server checks again). Shows nothing when the viewer may not act.
 * `label` names the follow-up for screen readers, e.g. "1º de 3, Maria".
 */
export function FollowUpActions(props: ActionProps) {
    const { followUp, label } = props;
    const { busy, send } = useFollowUpSend(props);
    if (!followUp.can_handle) return null;
    const actions = [
        [text.done, crmButton, () => send('completion')],
        [text.doneAndLog, crmSecondaryButton, () => send('completion', { open_interaction: true })],
        [text.cancel, crmSecondaryButton, () => window.confirm(text.cancelConfirm) && send('cancellation')],
    ] as const;
    return (
        <div className="flex flex-wrap gap-2">
            {actions.map(([name, className, onClick], index) => (
                <button
                    key={name}
                    type="button"
                    id={index === 0 ? firstActionId(followUp.id) : undefined}
                    className={className}
                    aria-disabled={busy || undefined}
                    aria-label={`${name}: ${label}`}
                    onClick={onClick}
                >
                    {name}
                </button>
            ))}
        </div>
    );
}

/** Live region for the outcome of an action, plus the error when the server refused it. */
export function useFollowUpNotice() {
    const [notice, setNotice] = useState<{ message: string; error: boolean }>({
        message: '',
        error: false,
    });
    const region = (
        <>
            <p role="status" className="sr-only">
                {notice.error ? '' : notice.message}
            </p>
            {notice.error && notice.message && (
                <p
                    role="alert"
                    className="rounded-card border border-danger bg-danger-subtle p-3 text-sm text-danger-emphasis"
                >
                    {notice.message}
                </p>
            )}
        </>
    );
    return {
        region,
        notify: (message: string, error = false) => setNotice({ message, error }),
    };
}

type Notify = (message: string, error?: boolean) => void;

function FollowUpRow({ followUp, notify }: { followUp: FollowUp; notify: Notify }) {
    return (
        <li className="flex flex-wrap items-center justify-between gap-3 py-3 text-sm">
            <div className="space-y-1">
                <p className="font-medium text-foreground">
                    {text.sequence(followUp.sequence)} · {formatIsoDateBR(followUp.due_on)}
                </p>
                <p>
                    <FollowUpStatus followUp={followUp} />
                </p>
                <p className="text-foreground-muted">
                    {text.responsible}: {followUp.responsible_name ?? text.administrators}
                </p>
            </div>
            <FollowUpActions
                followUp={followUp}
                label={`${text.sequence(followUp.sequence)}, ${followUp.opportunity_title}`}
                onDone={notify}
            />
        </li>
    );
}

function groupByOpportunity(followUps: FollowUp[]) {
    const groups = new Map<number, FollowUp[]>();
    for (const followUp of followUps) {
        groups.set(followUp.opportunity_id, [...(groups.get(followUp.opportunity_id) ?? []), followUp]);
    }
    return [...groups.values()];
}

function FollowUpGroups({ followUps, notify }: { followUps: FollowUp[]; notify: Notify }) {
    return groupByOpportunity(followUps).map((items) => (
        <div key={items[0].opportunity_id} className="space-y-2">
            <h3 className="text-sm font-semibold text-foreground">
                {text.opportunity}: {items[0].opportunity_title}
            </h3>
            <ol className="divide-y divide-border">
                {items.map((followUp) => (
                    <FollowUpRow key={followUp.id} followUp={followUp} notify={notify} />
                ))}
            </ol>
        </div>
    ));
}

/** Contact detail: the follow-ups of each opportunity of the contact. */
export default function ContactFollowUps({ followUps }: { followUps: FollowUp[] }) {
    const { region, notify } = useFollowUpNotice();
    const anyHandled = followUps.some((followUp) => followUp.can_handle);
    const anyOpen = followUps.some((followUp) => followUp.status === 'pending' || followUp.status === 'due');

    return (
        <section
            className="space-y-3 rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1"
            aria-labelledby="contact-follow-ups"
        >
            <h2 id="contact-follow-ups" className="font-serif text-xl leading-tight text-foreground">
                {text.section}
            </h2>
            {followUps.length === 0 ? (
                <p className="text-sm text-foreground-muted">{text.none}</p>
            ) : (
                <>
                    <p className="text-sm text-foreground-muted">{text.intro}</p>
                    {anyHandled && <p className="text-sm text-foreground-muted">{text.guidance}</p>}
                    {!anyHandled && anyOpen && <p className="text-sm text-foreground-muted">{text.viewOnly}</p>}
                    {region}
                    <FollowUpGroups followUps={followUps} notify={notify} />
                </>
            )}
        </section>
    );
}
