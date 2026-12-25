import { useForm } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { useUploadCheck } from '../../../lib/useUploadCheck';
import { FormDialog, WIDE } from '../../deadlines/FormDialog';
import { Button, buttonClasses, FormField, Input, Notice } from '../../ui';
import type { Invoice } from './invoicing-types';
import { formFailure } from './request-failure';

type DialogProps = { invoice: Invoice; onClose: () => void };
/** The number the authority named for this invoice, when it did. */
type SeenNumber = { seenNumber?: string | null };

function useNsfeForm({ invoice, seenNumber, onClose }: DialogProps & SeenNumber) {
    const form = useForm({
        nsfe_number: invoice.nsfe_number ?? seenNumber ?? '',
        nsfe_issued_on: invoice.nsfe_issued_on ?? '',
        nsfe_xml: null as File | null,
    });
    const check = useUploadCheck('invoice_xml');
    function send() {
        const failure = formFailure(form, text.recordFailed);
        form.transform((data) => ({
            nsfe_number: data.nsfe_number || null,
            nsfe_issued_on: data.nsfe_issued_on || null,
            nsfe_xml: data.nsfe_xml,
        }));
        form.patch(`/erp/financeiro/faturamento/${invoice.id}/nsfe`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onClose,
            ...failure,
            onHttpException: (response) => check.onHttpException(response) ?? failure.onHttpException(),
        });
    }
    return { form, check, send };
}

type NsfeFormState = ReturnType<typeof useNsfeForm>['form'];

function NsfeFields({ form, check }: { form: NsfeFormState; check: ReturnType<typeof useUploadCheck> }) {
    return (
        <>
            <FormField label={text.nsfeNumber} error={form.errors.nsfe_number}>
                <Input value={form.data.nsfe_number} onChange={(e) => form.setData('nsfe_number', e.target.value)} />
            </FormField>
            <FormField label={text.nsfeDate} error={form.errors.nsfe_issued_on}>
                <Input
                    type="date"
                    value={form.data.nsfe_issued_on}
                    onChange={(e) => form.setData('nsfe_issued_on', e.target.value)}
                />
            </FormField>
            <FormField label={text.nsfeXml} error={check.problem ?? form.errors.nsfe_xml} className={WIDE}>
                <Input
                    className="py-1.5"
                    type="file"
                    accept=".xml,application/xml,text/xml"
                    onChange={(e) => form.setData('nsfe_xml', check.take(e.target))}
                />
            </FormField>
        </>
    );
}

function NsfeDialog({ invoice, seenNumber, onClose }: DialogProps & SeenNumber) {
    const { form, check, send } = useNsfeForm({ invoice, seenNumber, onClose });
    return (
        <FormDialog
            title={text.recordNsfe}
            description={text.invoiceReference(invoice.invoice_number ?? String(invoice.id), invoice.client_name)}
            form={form}
            busy={form.processing}
            onSubmit={send}
            onClose={() => !form.processing && onClose()}
            submitLabel={text.recordNsfe}
        >
            <NsfeFields form={form} check={check} />
        </FormDialog>
    );
}

function CancelInvoiceDialog({ invoice, warning, onClose }: DialogProps & { warning: string | null }) {
    const form = useForm({ reason: '' });
    const send = () =>
        form.post(`/erp/financeiro/faturamento/${invoice.id}/cancelamentos`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onClose,
            ...formFailure(form, text.cancelInvoiceFailed),
        });
    return (
        <FormDialog
            title={text.cancelInvoice}
            description={text.invoiceReference(invoice.invoice_number ?? String(invoice.id), invoice.client_name)}
            form={form}
            busy={form.processing}
            onSubmit={send}
            onClose={() => !form.processing && onClose()}
            submitLabel={text.cancelInvoice}
            dismissLabel={text.back}
            tone="danger"
        >
            {warning && (
                <Notice tone="warning" className={WIDE}>
                    {warning}
                </Notice>
            )}
            <FormField label={text.cancellationReason} error={form.errors.reason} className={WIDE}>
                <Input
                    maxLength={160}
                    value={form.data.reason}
                    onChange={(e) => form.setData('reason', e.target.value)}
                />
            </FormField>
        </FormDialog>
    );
}

/** The manual NFS-e record of a society: what is recorded stays, otherwise the button to record it. */
export function NsfeRecordSection({
    invoice,
    seenNumber,
    hasActiveAutomated,
    onClosed,
}: SeenNumber & {
    invoice: Invoice;
    hasActiveAutomated: boolean;
    onClosed: () => void;
}) {
    const [open, setOpen] = useState(false);
    const close = () => {
        setOpen(false);
        onClosed();
    };
    const recorded = Boolean(invoice.nsfe_number || invoice.nsfe_issued_on || invoice.has_nsfe_xml);
    return (
        <>
            {recorded && (
                <p role="status" className="text-sm text-foreground-muted">
                    {text.nsfeImmutable}
                </p>
            )}
            {!recorded && !hasActiveAutomated && (
                <Button variant="secondary" onClick={() => setOpen(true)}>
                    {text.recordNsfe}
                </Button>
            )}
            {invoice.has_nsfe_xml && (
                <a className={buttonClasses('secondary')} href={`/erp/financeiro/faturamento/${invoice.id}/nsfe.xml`}>
                    {text.downloadNsfeXml}
                </a>
            )}
            {open && <NsfeDialog invoice={invoice} seenNumber={seenNumber} onClose={close} />}
        </>
    );
}

export function CancelInvoiceSection({
    invoice,
    warning,
    onClosed,
}: {
    invoice: Invoice;
    warning: string | null;
    onClosed: () => void;
}) {
    const [open, setOpen] = useState(false);
    const close = () => {
        setOpen(false);
        onClosed();
    };
    return (
        <>
            <Button variant="danger" onClick={() => setOpen(true)}>
                {text.cancelInvoice}
            </Button>
            {open && <CancelInvoiceDialog invoice={invoice} warning={warning} onClose={close} />}
        </>
    );
}
