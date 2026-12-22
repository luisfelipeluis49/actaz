import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { vaultPtBR as t } from '../../i18n/vault';
import { useSubmitOnce } from '../law/useSubmitOnce';
import { Button, Dialog, FormField, Textarea } from '../ui';
import type { DocumentRow } from './types';

export const legalHoldUrl = (id: number) => `/erp/juridico/documentos/${id}/bloqueio-legal`;

/** The reason is required to apply a hold; the server limits it to 500 characters. */
function useLegalHold(document: DocumentRow, onClose: () => void) {
    const [reason, setReason] = useState('');
    const [error, setError] = useState('');
    const { submitting, start, finish } = useSubmitOnce();
    const close = () => {
        setReason('');
        setError('');
        onClose();
    };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!reason.trim()) return setError(t.legalHoldReasonRequired);
        if (!start()) return;
        setError('');
        router.post(
            legalHoldUrl(document.id),
            { hold: true, expected_revision: document.revision, reason: reason.trim() },
            {
                preserveState: 'errors',
                preserveScroll: true,
                onSuccess: close,
                onError: (errors) => setError(Object.values(errors)[0] ?? ''),
                onFinish: finish,
            },
        );
    };
    return { reason, setReason, error, submitting, submit, close };
}

type Hold = ReturnType<typeof useLegalHold>;

function HoldFooter({ hold, formId }: { hold: Hold; formId: string }) {
    return (
        <>
            <Button variant="secondary" onClick={hold.close}>
                {t.cancel}
            </Button>
            <Button type="submit" form={formId} loading={hold.submitting} disabled={hold.submitting}>
                {t.toggleLegalHoldOn}
            </Button>
        </>
    );
}

export function LegalHoldDialog(props: { document: DocumentRow; open: boolean; onClose: () => void }) {
    const hold = useLegalHold(props.document, props.onClose);
    const formId = `legal-hold-${props.document.id}`;
    return (
        <Dialog
            open={props.open}
            onClose={hold.close}
            title={t.toggleLegalHoldOn}
            description={props.document.title}
            footer={<HoldFooter hold={hold} formId={formId} />}
            closeOnBackdrop={false}
            size="sm"
        >
            <form id={formId} onSubmit={hold.submit} noValidate data-vault="legal-hold-form">
                <FormField id={`${formId}-reason`} label={t.legalHoldReasonPrompt} error={hold.error} required>
                    <Textarea
                        name="reason"
                        rows={3}
                        maxLength={500}
                        value={hold.reason}
                        onChange={(event) => hold.setReason(event.target.value)}
                    />
                </FormField>
            </form>
        </Dialog>
    );
}
