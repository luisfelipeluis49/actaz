import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, Dialog, FormField, Input, Textarea } from '@/components/ui';

import { stagnationStrings as t } from '../../i18n/stagnation';
import type { StagnationAlertRow } from './types';

interface Props {
    alert: StagnationAlertRow;
    /** Today in São Paulo (`yyyy-MM-dd`); the snooze date must be later. */
    today: string;
    onClose: () => void;
}

const FORM_ID = 'stagnation-dismiss-form';

function CaseHeading({ alert }: { alert: StagnationAlertRow }) {
    return (
        <p className="text-sm text-foreground">
            <span className="font-medium">{alert.case_title}</span>
            {alert.case_number && <span className="block font-mono text-xs tabular-nums">{alert.case_number}</span>}
        </p>
    );
}

function DismissFooter({ processing, onClose }: { processing: boolean; onClose: () => void }) {
    return (
        <>
            <Button variant="secondary" onClick={onClose}>
                {t.cancel}
            </Button>
            <Button type="submit" form={FORM_ID} disabled={processing}>
                {t.confirmDismiss}
            </Button>
        </>
    );
}

function useDismiss(alert: StagnationAlertRow, onClose: () => void) {
    const form = useForm({ reason: '', dismissed_until: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/erp/juridico/processos-parados/${alert.id}/descarte`, { preserveScroll: true, onSuccess: onClose });
    };
    return { form, submit };
}

/** Dismiss a stagnation alert with a required reason and an optional snooze date. */
export default function DismissDialog({ alert, today, onClose }: Props) {
    const { form, submit } = useDismiss(alert, onClose);
    const { data, setData, errors, processing } = form;

    return (
        <Dialog
            open
            title={t.dismissTitle}
            onClose={onClose}
            closeOnBackdrop={false}
            footer={<DismissFooter processing={processing} onClose={onClose} />}
        >
            <form id={FORM_ID} onSubmit={submit} noValidate className="flex flex-col gap-4">
                <CaseHeading alert={alert} />
                <p className="text-sm text-foreground-muted">{t.dismissIntro}</p>
                <FormField id="stagnation-reason" label={`${t.reason}*`} error={errors.reason} hint={t.reasonHint}>
                    <Textarea
                        rows={3}
                        value={data.reason}
                        onChange={(e) => setData('reason', e.target.value)}
                        required
                        maxLength={1000}
                        data-autofocus
                    />
                </FormField>
                <FormField id="stagnation-until" label={t.until} error={errors.dismissed_until} hint={t.untilHint}>
                    <Input
                        type="date"
                        min={today}
                        value={data.dismissed_until}
                        onChange={(e) => setData('dismissed_until', e.target.value)}
                    />
                </FormField>
            </form>
        </Dialog>
    );
}
