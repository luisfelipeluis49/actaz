import { useForm } from '@inertiajs/react';

import { FormField, Input } from '../../../ui';
import { shortDate, today } from '../dates';
import { bind } from '../forms/bind';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { money } from '../money';
import { LEDGER_URL, type LedgerEntry } from '../ledger-types';

/** An entry is never erased: the opposite one is added, and says why. */
export function ReverseDialog({ entry, onClose }: { entry: LedgerEntry; onClose: () => void }) {
    const form = useForm({ reason: '', occurred_on: today() });
    const submit = () =>
        form.post(`${LEDGER_URL}/lancamentos/${entry.id}/estornos`, { preserveScroll: true, onSuccess: onClose });
    return (
        <FormDialog
            title="Estornar lançamento"
            description={`${entry.description} · ${money(entry.amount_cents)} em ${shortDate(entry.occurred_on)}`}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Estornar"
            tone="danger"
        >
            <p className={`${WIDE} text-sm text-foreground-muted`}>
                O lançamento continua na lista e recebe outro, de sentido contrário.
            </p>
            <FormField label="Motivo" error={form.errors.reason} className={WIDE}>
                <Input maxLength={160} {...bind(form, 'reason')} required />
            </FormField>
            <FormField label="Data do estorno" error={form.errors.occurred_on}>
                <Input type="date" {...bind(form, 'occurred_on')} required />
            </FormField>
        </FormDialog>
    );
}
