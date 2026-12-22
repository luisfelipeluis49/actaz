import { useForm } from '@inertiajs/react';

import { FormField, Input } from '../../../ui';
import { bind } from '../../part-b/forms/bind';
import { FormDialog, WIDE } from '../../part-b/forms/FormDialog';
import { staying } from '../../part-b/forms/staying';
import { money } from '../../part-b/money';
import { type Expense, EXPENSES_URL } from './types';

type CancelProps = { expense: Expense; onClose: () => void; onSaved: () => void };

export function CancelExpenseDialog({ expense, onClose, onSaved }: CancelProps) {
    const form = useForm({ reason: '' });
    const submit = () => form.post(`${EXPENSES_URL}/${expense.id}/cancelamentos`, staying(onSaved));
    return (
        <FormDialog
            title="Cancelar despesa"
            description={`${expense.description} · ${money(expense.amount_cents)}`}
            size="sm"
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Cancelar despesa"
            tone="danger"
        >
            <p className={`${WIDE} text-sm text-foreground-muted`}>
                A despesa continua na lista como cancelada. Se saiu dinheiro do caixa, o lançamento é estornado hoje.
            </p>
            <FormField label="Motivo" error={form.errors.reason} className={WIDE}>
                <Input maxLength={160} {...bind(form, 'reason')} required />
            </FormField>
        </FormDialog>
    );
}
