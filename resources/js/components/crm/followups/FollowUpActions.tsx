import { router } from '@inertiajs/react';
import { useState } from 'react';

import { formatTimestampBR } from '../../../i18n/cases';
import { followUpCancelReasons, followUpStatuses, followUpText as text } from '../../../i18n/crm';
import { Badge, type BadgeTone, Button, Menu, useConfirm } from '../../ui';
import type { FollowUp } from './types';

const TONES: Record<FollowUp['status'], BadgeTone> = {
    due: 'warning',
    pending: 'neutral',
    done: 'success',
    cancelled: 'neutral',
};

/** Why it stopped, once it has stopped. */
export function endOf({ status, cancel_reason, done_at, done_by_name }: FollowUp): string {
    if (status === 'cancelled') return cancel_reason ? text.cancelledFor(followUpCancelReasons[cancel_reason]) : '';
    if (status !== 'done' || !done_at) return '';
    return text.doneBy(done_by_name ?? '—', formatTimestampBR(done_at));
}

export function FollowUpBadge({ status }: Pick<FollowUp, 'status'>) {
    return <Badge tone={TONES[status]}>{followUpStatuses[status]}</Badge>;
}

export const firstActionId = (id: number) => `follow-up-${id}-first-action`;

type ActionProps = {
    followUp: FollowUp;
    /** Names the follow-up for screen readers, e.g. "1º de 3, Maria". */
    label: string;
    /** It is done or cancelled and has left the list of what is open. */
    onEnded: (message: string) => void;
    onRefused: (message: string) => void;
    /** The page holds the interaction form itself, so it opens there. */
    onInteraction?: () => void;
    /** Not the next step on the page: "Concluir" waits in the menu too. */
    quiet?: boolean;
};

function useFollowUpSend({ followUp, label, onEnded, onRefused, onInteraction }: ActionProps) {
    const [busy, setBusy] = useState(false);
    function send(action: 'completion' | 'cancellation', data: Record<string, boolean> = {}) {
        if (busy) return;
        router.post(`/erp/crm/follow-ups/${followUp.id}/${action}`, data, {
            preserveScroll: true,
            // The interaction form is on another page, which arrives as any page does.
            preserveState: data.open_interaction && !onInteraction ? 'errors' : true,
            onStart: () => setBusy(true),
            onFinish: () => setBusy(false),
            onSuccess: () => {
                onEnded(action === 'completion' ? text.completedNotice(label) : text.cancelledNotice(label));
                if (data.open_interaction) onInteraction?.();
            },
            onError: (errors) => onRefused(errors.follow_up ?? Object.values(errors)[0] ?? ''),
        });
    }
    return { busy, send };
}

function DoneButton({ followUp, label, busy, onClick }: Pick<ActionProps, 'followUp' | 'label'> & ButtonState) {
    return (
        <Button
            id={firstActionId(followUp.id)}
            size="sm"
            variant="secondary"
            loading={busy}
            aria-label={`${text.done}: ${label}`}
            onClick={onClick}
        >
            {text.done}
        </Button>
    );
}

type ButtonState = { busy: boolean; onClick: () => void };

/** "Concluir" in sight, the rest in a menu. The server checks again who may act (rule 6). */
export function FollowUpActions(props: ActionProps) {
    const { followUp, label, quiet = false } = props;
    const { busy, send } = useFollowUpSend(props);
    const confirm = useConfirm();
    if (!followUp.can_handle) return null;
    const cancel = async () => {
        const sure = await confirm({
            title: text.cancelTitle,
            description: text.cancelHint,
            confirmLabel: text.cancel,
            cancelLabel: text.keep,
            tone: 'danger',
        });
        if (sure) send('cancellation');
    };
    return (
        <span className="flex shrink-0 items-center gap-1">
            {!quiet && <DoneButton followUp={followUp} label={label} busy={busy} onClick={() => send('completion')} />}
            <Menu
                label={`${text.moreActions}: ${label}`}
                items={[
                    quiet && { label: text.done, onSelect: () => send('completion') },
                    { label: text.doneAndLog, onSelect: () => send('completion', { open_interaction: true }) },
                    { label: text.cancel, tone: 'danger', separated: true, onSelect: cancel },
                ]}
            />
        </span>
    );
}
