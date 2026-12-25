import { useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { closingText } from '../../../i18n/month-closing';
import { FormDialog, WIDE } from '../../deadlines/FormDialog';
import { Button, FormField, Input, Notice, Select } from '../../ui';
import type { Invoice } from './invoicing-types';
import { formFailure } from './request-failure';

const t = text.nfse;

function useCancelForm(invoiceId: number, onSent: () => void) {
    const form = useForm({ reason_code: '1', reason_text: '' });
    const send = () =>
        form.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/cancelamento`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onSent,
            ...formFailure(form, t.cancelFailed),
        });
    return { form, send };
}

type CancelDialogProps = { invoiceId: number; onClose: () => void; notice?: string };

export function CancelDialog({ invoiceId, onClose, notice }: CancelDialogProps) {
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
            dismissLabel={text.back}
            tone="danger"
        >
            {notice && (
                <Notice tone="info" className={WIDE}>
                    {notice}
                </Notice>
            )}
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

/** The note of a closed month can be cancelled, but its invoice cannot: said before the note is gone. */
function useClosedMonthNotice(month: string) {
    const { closed_months: closed = [] } = usePage<{ closed_months?: string[] }>().props;
    return closed.includes(month) ? closingText.cancelNoteOfClosedMonth(month) : undefined;
}

export function NfseCancelSection({
    invoice,
    canCancel,
    onClosed,
}: {
    invoice: Pick<Invoice, 'id' | 'competence_month'>;
    canCancel: boolean;
    onClosed: () => void;
}) {
    const [open, setOpen] = useState(false);
    const notice = useClosedMonthNotice(invoice.competence_month);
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
            {open && <CancelDialog invoiceId={invoice.id} notice={notice} onClose={close} />}
        </>
    );
}

/** A cancellation whose answer never came: the same dialog and route, after the server looks first. */
export function CancelRetry({ invoiceId, onClosed }: { invoiceId: number; onClosed?: () => void }) {
    const [open, setOpen] = useState(false);
    const close = () => {
        setOpen(false);
        onClosed?.();
    };
    return (
        <>
            <Button variant="danger" onClick={() => setOpen(true)}>
                {t.retryCancel}
            </Button>
            {open && <CancelDialog invoiceId={invoiceId} notice={t.retryCancelNotice} onClose={close} />}
        </>
    );
}
