import { useForm } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { FormDialog, WIDE } from '../../deadlines/FormDialog';
import { Button, Facts, FormField, Input, Notice } from '../../ui';
import { CheckField } from './CheckField';
import type { NfseDocumentSummary } from './invoicing-types';
import { formFailure } from './request-failure';

const t = text.nfse;

type EntryProps = { doc: NfseDocumentSummary; onClosed?: () => void };
type DialogProps = { doc: NfseDocumentSummary; onClose: () => void };

function useDialog(onClosed?: () => void) {
    const [open, setOpen] = useState(false);
    const close = () => {
        setOpen(false);
        onClosed?.();
    };
    return { open, show: () => setOpen(true), close };
}

function DiscardDialog({ doc, onClose }: DialogProps) {
    const form = useForm({ document_id: doc.id });
    const send = () =>
        form.post(`/erp/financeiro/faturamento/${doc.invoice_id}/nfse/descarte`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onClose,
            ...formFailure(form, t.discardFailed),
        });
    return (
        <FormDialog
            title={t.discardOpen}
            form={form}
            busy={form.processing}
            onSubmit={send}
            onClose={() => !form.processing && onClose()}
            submitLabel={t.discardOpen}
            dismissLabel={text.back}
            tone="danger"
        >
            <p className={`text-sm text-foreground ${WIDE}`}>{t.discardExplain}</p>
        </FormDialog>
    );
}

/** An attempt that stopped before anything was sent. Whoever may issue may discard it. */
export function DiscardAttempt({ doc, onClosed }: EntryProps) {
    const { open, show, close } = useDialog(onClosed);
    return (
        <>
            <Button variant="secondary" onClick={show}>
                {t.discardOpen}
            </Button>
            {open && <DiscardDialog doc={doc} onClose={close} />}
        </>
    );
}

function useCloseForm(doc: NfseDocumentSummary, needsCheck: boolean, onSent: () => void) {
    const form = useForm({ document_id: doc.id, reason_text: '', confirm_no_note: false });
    function send() {
        if (needsCheck && !form.data.confirm_no_note) return;
        form.post(`/erp/financeiro/faturamento/${doc.invoice_id}/nfse/encerramento`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onSent,
            ...formFailure(form, t.conflictFailed),
        });
    }
    return { form, send };
}

type CloseForm = ReturnType<typeof useCloseForm>['form'];

/** The request was sent, so a note may exist: what may be true, what to look at, and what closing does. */
function PossibleNote({ doc, form }: { doc: NfseDocumentSummary; form: CloseForm }) {
    return (
        <>
            <Notice tone="warning" className={WIDE}>
                <p className="font-semibold">{t.closeNoteMayExist}</p>
                <p className="mt-1">{t.closeWhatToCheck}</p>
                <p className="mt-1">{t.closeIfFound}</p>
            </Notice>
            <Facts className={WIDE} columns={1} items={[{ label: t.closeRequestId, value: doc.dps_id }]} />
            <p className={`text-sm text-foreground ${WIDE}`}>{t.closeConsequence}</p>
            <CheckField
                label={t.closeConfirm}
                hint={t.conflictCheckRequired}
                checked={form.data.confirm_no_note}
                error={form.errors.confirm_no_note}
                onChange={(checked) => form.setData('confirm_no_note', checked)}
            />
        </>
    );
}

function CloseDialog({ doc, onClose }: DialogProps) {
    const mayExist = doc.environment === 'producao' && !doc.nothing_sent;
    const { form, send } = useCloseForm(doc, mayExist, onClose);
    const harmless = doc.nothing_sent ? t.closeNothingSent : t.closeTest;
    return (
        <FormDialog
            title={t.conflictSubmit}
            form={form}
            busy={form.processing}
            onSubmit={send}
            onClose={() => !form.processing && onClose()}
            submitLabel={t.conflictSubmit}
            submitDisabled={mayExist && !form.data.confirm_no_note}
            dismissLabel={text.back}
            tone="danger"
        >
            {mayExist ? (
                <PossibleNote doc={doc} form={form} />
            ) : (
                <p className={`text-sm text-foreground ${WIDE}`}>{harmless}</p>
            )}
            <FormField label={t.conflictReason} error={form.errors.reason_text} className={WIDE}>
                <Input
                    maxLength={255}
                    value={form.data.reason_text}
                    onChange={(e) => form.setData('reason_text', e.target.value)}
                />
            </FormField>
        </FormDialog>
    );
}

/** Administrators only: the server refuses everybody else. */
export function CloseAttempt({ doc, onClosed }: EntryProps) {
    const { open, show, close } = useDialog(onClosed);
    return (
        <>
            <Button variant="secondary" onClick={show}>
                {t.conflictSubmit}
            </Button>
            {open && <CloseDialog doc={doc} onClose={close} />}
        </>
    );
}
