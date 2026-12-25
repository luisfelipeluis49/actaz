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

type ClosedInvoice = Pick<Invoice, 'competence_month' | 'issued_on'>;

/**
 * The invoice cannot be cancelled while the month of its fee or of its issue is closed: said before the note is gone.
 */
function useClosedMonthNotice({ competence_month: fee, issued_on: issued }: ClosedInvoice) {
    const { closed_months: closed = [] } = usePage<{ closed_months?: string[] }>().props;
    const month = [fee, issued && `${issued.slice(0, 7)}-01`].find((day) => day && closed.includes(day));
    return month ? closingText.cancelNoteOfClosedMonth(month) : undefined;
}

export function NfseCancelSection({
    invoice,
    canCancel,
    onClosed,
}: {
    invoice: Pick<Invoice, 'id'> & ClosedInvoice;
    canCancel: boolean;
    onClosed: () => void;
}) {
    const [open, setOpen] = useState(false);
    const notice = useClosedMonthNotice(invoice);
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
