import { useForm } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { FormDialog, WIDE } from '../../deadlines/FormDialog';
import { Button, Facts, FormField, Input, Notice } from '../../ui';
import { CheckField } from './CheckField';
import type { NfseDocumentSummary } from './invoicing-types';
import { formFailure } from './request-failure';

const t = text.nfse;

function useConflictForm(invoiceId: number, onSent: () => void) {
    const form = useForm({ reason_text: '', confirm_not_ours: false });
    function send() {
        if (!form.data.confirm_not_ours) return;
        form.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/conflito`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onSent,
            ...formFailure(form, t.conflictFailed),
        });
    }
    return { form, send };
}

type ConflictForm = ReturnType<typeof useConflictForm>['form'];

function ConflictFields({ form, doc }: { form: ConflictForm; doc: NfseDocumentSummary }) {
    return (
        <>
            <Facts
                className={WIDE}
                columns={1}
                items={[
                    { label: t.foundNumber, value: doc.nfse_number },
                    { label: t.foundAccessKey, value: doc.access_key },
                ]}
            />
            <Notice tone="warning" className={WIDE}>
                <p>{doc.reopened_late ? t.conflictLateAdvice : t.conflictCheckAdvice}</p>
                {!doc.reopened_late && <p className="mt-1">{t.conflictSeriesAdvice}</p>}
            </Notice>
            <CheckField
                label={doc.reopened_late ? t.conflictLateConfirm : t.conflictConfirm}
                hint={t.conflictCheckRequired}
                checked={form.data.confirm_not_ours}
                error={form.errors.confirm_not_ours}
                onChange={(checked) => form.setData('confirm_not_ours', checked)}
            />
            <FormField label={t.conflictReason} error={form.errors.reason_text} className={WIDE}>
                <Input
                    maxLength={255}
                    value={form.data.reason_text}
                    onChange={(e) => form.setData('reason_text', e.target.value)}
                />
            </FormField>
        </>
    );
}

function ConflictDialog({ doc, onClose }: { doc: NfseDocumentSummary; onClose: () => void }) {
    const { form, send } = useConflictForm(doc.invoice_id, onClose);
    return (
        <FormDialog
            title={t.conflictTitle}
            description={doc.reopened_late ? t.conflictLateExplain : t.conflictExplain}
            form={form}
            busy={form.processing}
            onSubmit={send}
            onClose={() => !form.processing && onClose()}
            submitLabel={t.conflictSubmit}
            submitDisabled={!form.data.confirm_not_ours}
            dismissLabel={text.back}
            tone="danger"
        >
            <ConflictFields form={form} doc={doc} />
        </FormDialog>
    );
}

/** Administrators only: the server refuses everybody else. */
export function ConflictResolve({ doc, onClosed }: { doc: NfseDocumentSummary; onClosed?: () => void }) {
    const [open, setOpen] = useState(false);
    const close = () => {
        setOpen(false);
        onClosed?.();
    };
    return (
        <>
            <Button variant="secondary" onClick={() => setOpen(true)}>
                {t.conflictOpen}
            </Button>
            {open && <ConflictDialog doc={doc} onClose={close} />}
        </>
    );
}
