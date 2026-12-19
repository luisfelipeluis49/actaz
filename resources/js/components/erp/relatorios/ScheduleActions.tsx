import { router } from '@inertiajs/react';
import { useState } from 'react';

import { scheduleText } from '../../../i18n/relatorios';
import { Button, Dialog } from '../../ui';
import { type ScheduledReport, scheduleUrl } from './schedule-format';

const post = (url: string) => router.post(url, {}, { preserveScroll: true });

function DeleteDialog({ schedule, onClose }: { schedule: ScheduledReport; onClose: () => void }) {
    const confirm = () => router.delete(scheduleUrl(schedule.id), { preserveScroll: true, onSuccess: onClose });
    return (
        <Dialog
            open
            size="sm"
            onClose={onClose}
            title={scheduleText.deleteTitle}
            footer={
                <>
                    <Button type="button" variant="secondary" onClick={onClose}>
                        {scheduleText.cancel}
                    </Button>
                    <Button type="button" variant="danger" onClick={confirm}>
                        {scheduleText.deleteConfirm}
                    </Button>
                </>
            }
        >
            <p className="text-sm text-foreground">{scheduleText.deleteBody(schedule.name)}</p>
        </Dialog>
    );
}

interface ManagerActionsProps {
    schedule: ScheduledReport;
    /** Id of the card heading, so each repeated button is announced with its schedule name. */
    describedBy: string;
    onEdit: () => void;
}

/** Edit / pause or resume / delete, for members who manage schedules. */
export function ManagerActions({ schedule, describedBy, onEdit }: ManagerActionsProps) {
    const [confirming, setConfirming] = useState(false);
    const paused = schedule.paused_at !== null;
    return (
        <>
            <Button type="button" size="sm" variant="secondary" aria-describedby={describedBy} onClick={onEdit}>
                {scheduleText.edit}
            </Button>
            <Button
                type="button"
                size="sm"
                variant="secondary"
                aria-describedby={describedBy}
                onClick={() => post(scheduleUrl(schedule.id, paused ? 'retomar' : 'pausar'))}
            >
                {paused ? scheduleText.resume : scheduleText.pause}
            </Button>
            <Button
                type="button"
                size="sm"
                variant="danger"
                aria-describedby={describedBy}
                onClick={() => setConfirming(true)}
            >
                {scheduleText.remove}
            </Button>
            {confirming && <DeleteDialog schedule={schedule} onClose={() => setConfirming(false)} />}
        </>
    );
}

/** Self-service for a recipient: unsubscribe while subscribed, resubscribe after opting out. */
export function RecipientActions({ schedule, describedBy }: { schedule: ScheduledReport; describedBy: string }) {
    if (!schedule.is_current_user_recipient) return null;
    const unsubscribed = schedule.current_user_unsubscribed;
    return (
        <Button
            type="button"
            size="sm"
            variant={unsubscribed ? 'primary' : 'secondary'}
            aria-describedby={describedBy}
            onClick={() => post(scheduleUrl(schedule.id, unsubscribed ? 'reinscrever' : 'cancelar-inscricao'))}
        >
            {unsubscribed ? scheduleText.resubscribe : scheduleText.unsubscribe}
        </Button>
    );
}
