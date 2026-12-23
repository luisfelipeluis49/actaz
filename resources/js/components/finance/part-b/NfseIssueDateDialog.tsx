import { useForm } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { FormDialog, WIDE } from '../../deadlines/FormDialog';
import { Button, FormField, Input } from '../../ui';
import type { NfseDocumentSummary } from './invoicing-types';
import { formFailure } from './request-failure';

const t = text.nfse;

function IssueDateDialog({ doc, onClose }: { doc: NfseDocumentSummary; onClose: () => void }) {
    const form = useForm({ document_id: doc.id, issued_on: '' });
    const send = () =>
        form.post(`/erp/financeiro/faturamento/${doc.invoice_id}/nfse/data-emissao`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onClose,
            ...formFailure(form, t.issueDateFailed),
        });
    return (
        <FormDialog
            title={t.issueDateOpen}
            description={t.issueDateExplain}
            form={form}
            busy={form.processing}
            onSubmit={send}
            onClose={() => !form.processing && onClose()}
            submitLabel={t.issueDateSubmit}
            dismissLabel={text.back}
        >
            <FormField label={t.issueDateLabel} error={form.errors.issued_on} className={WIDE}>
                <Input
                    type="date"
                    value={form.data.issued_on}
                    onChange={(e) => form.setData('issued_on', e.target.value)}
                />
            </FormField>
        </FormDialog>
    );
}

/** Administrators only: the server refuses everybody else, and any date that differs from the XML. */
export function IssueDateEntry({ doc, onClosed }: { doc: NfseDocumentSummary; onClosed?: () => void }) {
    const [open, setOpen] = useState(false);
    const close = () => {
        setOpen(false);
        onClosed?.();
    };
    return (
        <>
            <Button variant="secondary" onClick={() => setOpen(true)}>
                {t.issueDateOpen}
            </Button>
            {open && <IssueDateDialog doc={doc} onClose={close} />}
        </>
    );
}
