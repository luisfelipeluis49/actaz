import { router } from '@inertiajs/react';
import { useState } from 'react';

import { Button, Dialog, FormField, Textarea } from '../ui';
import type { CalendarEntryRow } from './types';

function useRevoke(entry: CalendarEntryRow | null, onDone: () => void) {
    const [reason, setReason] = useState('');
    const [reasonError, setReasonError] = useState<string | null>(null);
    const revoke = () => {
        if (!entry) {
            return;
        }
        if (reason.trim() === '') {
            setReasonError('Informe o motivo da revogação.');
            return;
        }
        router.post(
            `/erp/juridico/calendario/${entry.id}/revogacao`,
            { reason },
            {
                onSuccess: () => {
                    onDone();
                    setReason('');
                    setReasonError(null);
                },
                onError: (errors) => setReasonError(errors.reason ?? 'Não foi possível revogar.'),
            },
        );
    };
    return { reason, setReason, reasonError, revoke };
}

/** Confirms revoking a firm calendar entry; the reason is required. */
export function RevokeDialog({ entry, onClose }: { entry: CalendarEntryRow | null; onClose: () => void }) {
    const { reason, setReason, reasonError, revoke } = useRevoke(entry, onClose);
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose}>
                Cancelar
            </Button>
            <Button variant="danger" onClick={revoke}>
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
