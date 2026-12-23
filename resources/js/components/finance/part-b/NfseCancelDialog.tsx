import { useForm } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { FormDialog, WIDE } from '../../deadlines/FormDialog';
import { Button, FormField, Input, Select } from '../../ui';

const t = text.nfse;

function useCancelForm(invoiceId: number, onSent: () => void) {
    const form = useForm({ reason_code: '1', reason_text: '' });
    const broken = () => {
        form.setError('nfse' as 'reason_text', t.cancelFailed);
        return false;
    };
    const send = () =>
        form.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/cancelamento`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onSent,
            onHttpException: broken,
            onNetworkError: broken,
        });
    return { form, send };
}

function CancelDialog({ invoiceId, onClose }: { invoiceId: number; onClose: () => void }) {
    const { form, send } = useCancelForm(invoiceId, onClose);
    return (
        <FormDialog
            title={t.cancelTitle}
            description={t.cancelExplain}
            form={form}
            busy={form.processing}
            onSubmit={send}
            onClose={() => !form.processing && onClose()}
            submitLabel={t.cancelSubmit}
            tone="danger"
        >
            <FormField label={t.cancelReasonCode} error={form.errors.reason_code} className={WIDE}>
                <Select value={form.data.reason_code} onChange={(e) => form.setData('reason_code', e.target.value)}>
                    <option value="1">{t.cancelReason1}</option>
                    <option value="2">{t.cancelReason2}</option>
                    <option value="9">{t.cancelReason9}</option>
                </Select>
            </FormField>
            <FormField label={t.cancelReasonText} error={form.errors.reason_text} className={WIDE}>
                <Input
                    required
                    minLength={15}
                    maxLength={255}
                    value={form.data.reason_text}
                    onChange={(e) => form.setData('reason_text', e.target.value)}
                />
            </FormField>
        </FormDialog>
    );
}

export function NfseCancelSection({
    invoiceId,
    canCancel,
    onClosed,
}: {
    invoiceId: number;
    canCancel: boolean;
    onClosed: () => void;
}) {
    const [open, setOpen] = useState(false);
    const close = () => {
        setOpen(false);
        onClosed();
    };
    return (
        <>
            {canCancel && (
                <Button variant="danger" onClick={() => setOpen(true)}>
                    {t.cancelTitle}
                </Button>
            )}
            {open && <CancelDialog invoiceId={invoiceId} onClose={close} />}
        </>
    );
}
