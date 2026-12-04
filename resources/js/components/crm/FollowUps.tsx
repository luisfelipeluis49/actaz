import { router } from '@inertiajs/react';
import { useState } from 'react';
import { formatIsoDateBR, formatTimestampBR } from '../../i18n/cases';
import { followUpCancelReasons, followUpStatuses, followUpText as text } from '../../i18n/crm';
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

export const crmSecondaryButton =
    'inline-flex items-center justify-center rounded-lg border border-slate-500 bg-white px-3 py-1.5 text-sm font-medium text-slate-900 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 aria-disabled:opacity-60';

const statusStyles: Record<FollowUp['status'], string> = {
    due: 'bg-amber-100 text-amber-950',
    pending: 'bg-slate-100 text-slate-900',
    done: 'bg-emerald-100 text-emerald-950',
    cancelled: 'bg-slate-100 text-slate-700',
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
        <span id={statusFocusId(followUp.id)} tabIndex={-1} className="focus-visible:outline-2">
            <span className={`rounded px-2 py-0.5 text-xs font-medium ${statusStyles[followUp.status]}`}>
                {followUpStatuses[followUp.status]}
            </span>
            {detail && <span className="text-slate-700">{detail}</span>}
        </span>
    );
}

/**
 * Done and manual-cancel actions (rule 6: the server checks again). Shows nothing when the viewer may not act.
 * `label` names the follow-up for screen readers, e.g. "1º de 3, Maria".
 */
export function FollowUpActions({
    followUp,
    label,
    onDone,
    onRemoved,
}: {
    followUp: FollowUp;
    label: string;
    onDone: (message: string, error?: boolean) => void;
    onRemoved?: (message: string) => void;
}) {
    const [busy, setBusy] = useState(false);
    const focusAfterRender = usePendingFocus();
    if (!followUp.can_handle) {
        return null;
    }

    function send(action: 'completion' | 'cancellation', data: Record<string, boolean> = {}) {
        if (busy) return;
        router.post(`/erp/crm/follow-ups/${followUp.id}/${action}`, data, {
            preserveScroll: true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: () => {
                if (!data.open_interaction) {
                    const message = action === 'completion' ? text.completedNotice(label) : text.cancelledNotice(label);
                    if (onRemoved) {
                        onRemoved(message);
                    } else {
                        onDone(message);
                        focusAfterRender([statusFocusId(followUp.id)]);
                    }
                }
            },
            onError: (errors) => onDone(errors.follow_up ?? Object.values(errors)[0] ?? '', true),
        });
    }

    return (
        <div className="flex flex-wrap gap-2">
            <button
                type="button"
                id={firstActionId(followUp.id)}
                className={crmButton}
                aria-disabled={busy || undefined}
                aria-label={`${text.done}: ${label}`}
                onClick={() => send('completion')}
            >
                {text.done}
            </button>
            <button
                type="button"
                className={crmSecondaryButton}
                aria-disabled={busy || undefined}
                aria-label={`${text.doneAndLog}: ${label}`}
                onClick={() => send('completion', { open_interaction: true })}
            >
                {text.doneAndLog}
            </button>
            <button
                type="button"
                className={crmSecondaryButton}
                aria-disabled={busy || undefined}
                aria-label={`${text.cancel}: ${label}`}
                onClick={() => {
                    if (window.confirm(text.cancelConfirm)) send('cancellation');
                }}
            >
                {text.cancel}
            </button>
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
                <p role="alert" className="rounded-lg border border-red-300 bg-red-50 p-3 text-sm text-red-800">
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

/** Contact detail: the follow-ups of each opportunity of the contact. */
export default function ContactFollowUps({ followUps }: { followUps: FollowUp[] }) {
    const { region, notify } = useFollowUpNotice();
    const groups = new Map<number, FollowUp[]>();
    for (const followUp of followUps) {
        groups.set(followUp.opportunity_id, [...(groups.get(followUp.opportunity_id) ?? []), followUp]);
    }
    const anyHandled = followUps.some((followUp) => followUp.can_handle);
    const anyOpen = followUps.some((followUp) => followUp.status === 'pending' || followUp.status === 'due');

    return (
        <section
            className="space-y-3 rounded-lg border border-slate-200 bg-white p-5"
            aria-labelledby="contact-follow-ups"
        >
            <h2 id="contact-follow-ups" className="font-semibold">
                {text.section}
            </h2>
            {followUps.length === 0 ? (
                <p className="text-sm text-slate-700">{text.none}</p>
            ) : (
                <>
                    <p className="text-sm text-slate-700">{text.intro}</p>
                    {anyHandled && <p className="text-sm text-slate-700">{text.guidance}</p>}
                    {!anyHandled && anyOpen && <p className="text-sm text-slate-700">{text.viewOnly}</p>}
                    {region}
                    {[...groups.values()].map((items) => (
                        <div key={items[0].opportunity_id} className="space-y-2">
                            <h3 className="text-sm font-semibold">
                                {text.opportunity}: {items[0].opportunity_title}
                            </h3>
                            <ol className="divide-y divide-slate-200">
                                {items.map((followUp) => (
                                    <li
                                        key={followUp.id}
                                        className="flex flex-wrap items-center justify-between gap-3 py-3 text-sm"
                                    >
                                        <div className="space-y-1">
                                            <p className="font-medium">
                                                {text.sequence(followUp.sequence)} · {formatIsoDateBR(followUp.due_on)}
                                            </p>
                                            <p>
                                                <FollowUpStatus followUp={followUp} />
                                            </p>
                                            <p className="text-slate-700">
                                                {text.responsible}: {followUp.responsible_name ?? text.administrators}
                                            </p>
                                        </div>
                                        <FollowUpActions
                                            followUp={followUp}
                                            label={`${text.sequence(followUp.sequence)}, ${followUp.opportunity_title}`}
                                            onDone={notify}
                                        />
                                    </li>
                                ))}
                            </ol>
                        </div>
                    ))}
                </>
            )}
        </section>
    );
}
