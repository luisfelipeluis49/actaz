import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Field, Modal, buttonClass, controlClass, describedBy } from '../agenda/ui';
import { stagnationStrings as t } from '../../i18n/stagnation';
import type { StagnationAlertRow } from './types';

interface Props {
    alert: StagnationAlertRow;
    /** Today in São Paulo (`yyyy-MM-dd`); the snooze date must be later. */
    today: string;
    onClose: () => void;
}

/** Dismiss a stagnation alert with a required reason and an optional snooze date. */
export default function DismissDialog({ alert, today, onClose }: Props) {
    const form = useForm({ reason: '', dismissed_until: '' });
    const { data, setData, errors, processing } = form;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/erp/juridico/processos-parados/${alert.id}/descarte`, {
            preserveScroll: true,
            onSuccess: onClose,
        });
    };

    return (
        <Modal open titleId="stagnation-dismiss-title" title={t.dismissTitle} onClose={onClose}>
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                <p className="text-sm text-slate-700">
                    <span className="font-medium">{alert.case_title}</span>
                    {alert.case_number && <span className="block font-mono text-xs">{alert.case_number}</span>}
                </p>
                <p className="text-sm text-slate-600">{t.dismissIntro}</p>

                <Field id="stagnation-reason" label={`${t.reason}*`} error={errors.reason} hint={t.reasonHint}>
                    <textarea
                        id="stagnation-reason"
                        className={controlClass}
                        rows={3}
                        value={data.reason}
                        onChange={(e) => setData('reason', e.target.value)}
                        required
                        maxLength={1000}
                        aria-invalid={errors.reason ? true : undefined}
                        aria-describedby={describedBy('stagnation-reason', errors.reason, t.reasonHint)}
                    />
                </Field>

                <Field id="stagnation-until" label={t.until} error={errors.dismissed_until} hint={t.untilHint}>
                    <input
                        id="stagnation-until"
                        type="date"
                        className={controlClass}
                        min={today}
                        value={data.dismissed_until}
                        onChange={(e) => setData('dismissed_until', e.target.value)}
                        aria-invalid={errors.dismissed_until ? true : undefined}
                        aria-describedby={describedBy('stagnation-until', errors.dismissed_until, t.untilHint)}
                    />
                </Field>

                <div className="flex justify-end gap-2">
                    <button type="button" className={buttonClass.secondary} onClick={onClose}>
                        {t.cancel}
                    </button>
                    <button type="submit" className={buttonClass.primary} disabled={processing}>
                        {t.confirmDismiss}
                    </button>
                </div>
            </form>
        </Modal>
    );
}
