import { useForm } from '@inertiajs/react';

import { FormField, Input } from '../../../ui';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { staying } from '../forms/staying';
import type { FinanceTitle } from '../titles-types';

export function CancelTitleDialog({ title, onClose }: { title: FinanceTitle; onClose: () => void }) {
    const form = useForm({ reason: '' });
    const submit = () => form.post(`/erp/financeiro/titulos/${title.id}/cancelamentos`, staying(onClose));
    return (
        <FormDialog
            title="Cancelar título"
            description={`${title.description}. O título sai dos valores em aberto e fica no histórico.`}
            size="sm"
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Cancelar título"
            tone="danger"
        >
            <FormField label="Motivo" error={form.errors.reason} className={WIDE}>
                <Input
                    maxLength={160}
                    value={form.data.reason}
                    onChange={(event) => form.setData('reason', event.target.value)}
                    required
                />
            </FormField>
        </FormDialog>
    );
}
