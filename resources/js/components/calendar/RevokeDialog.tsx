import { router } from '@inertiajs/react';
import { useState } from 'react';

import { Button, Dialog, FormField, Textarea } from '../ui';
import type { CalendarEntryRow } from './types';

function useRevoke(entry: CalendarEntryRow | null, onDone: () => void) {
    const [reason, setReason] = useState('');
    const [reasonError, setReasonError] = useState<string | null>(null);
    const [submitting, setSubmitting] = useState(false);
    const revoke = () => {
        if (!entry || submitting) {
            return;
        }
        if (reason.trim() === '') {
            setReasonError('Informe o motivo da revogação.');
            return;
        }
        setSubmitting(true);
        router.post(
            `/erp/juridico/calendario/${entry.id}/revogacao`,
            { reason },
            {
                /* The redirect drops the filters, so the page starts over and the filter bar matches the table. */
                preserveState: 'errors',
                onFinish: () => setSubmitting(false),
                onSuccess: () => {
                    onDone();
                    setReason('');
                    setReasonError(null);
                },
                onError: (errors) => setReasonError(errors.reason ?? 'Não foi possível revogar.'),
            },
        );
    };
    return { reason, setReason, reasonError, submitting, revoke };
}

/** Confirms revoking a firm calendar entry; the reason is required. */
export function RevokeDialog({ entry, onClose }: { entry: CalendarEntryRow | null; onClose: () => void }) {
    const { reason, setReason, reasonError, submitting, revoke } = useRevoke(entry, onClose);
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose} disabled={submitting}>
                Cancelar
            </Button>
            <Button variant="danger" onClick={revoke} loading={submitting}>
                Revogar entrada
            </Button>
        </>
    );
    return (
        <Dialog
            open={entry !== null}
            onClose={onClose}
            title={`Revogar “${entry?.title ?? ''}”`}
            description="Os prazos abertos afetados não mudam sozinhos: cada novo prazo fatal aparece em Prazos para ser aceito ou descartado."
            footer={footer}
            closeOnBackdrop={false}
        >
            <FormField id="revoke-reason" label="Motivo" error={reasonError ?? undefined}>
                <Textarea
                    data-autofocus
                    value={reason}
                    onChange={(e) => setReason(e.target.value)}
                    rows={3}
                    maxLength={1000}
                />
            </FormField>
        </Dialog>
    );
}
