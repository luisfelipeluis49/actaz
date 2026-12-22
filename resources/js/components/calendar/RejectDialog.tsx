import { router } from '@inertiajs/react';
import { useState } from 'react';

import { Button, Dialog, FormField, Textarea } from '../ui';
import type { CalendarEntryRow } from './types';

function useReject(suggestion: CalendarEntryRow, onDone: () => void) {
    const [reason, setReason] = useState('');
    const [error, setError] = useState<string | undefined>(undefined);
    const [submitting, setSubmitting] = useState(false);
    const reject = () => {
        if (submitting) return;
        setSubmitting(true);
        router.post(
            `/erp/juridico/calendario/sugestoes/${suggestion.id}/rejeicao`,
            { reason: reason.trim() === '' ? null : reason },
            {
                onSuccess: onDone,
                onError: (errors) => setError(errors.reason ?? 'Não foi possível rejeitar.'),
                onFinish: () => setSubmitting(false),
            },
        );
    };
    return { reason, setReason, error, submitting, reject };
}

/** Confirms rejecting a calendar suggestion; the reason is optional. */
export function RejectDialog({ suggestion, onClose }: { suggestion: CalendarEntryRow; onClose: () => void }) {
    const { reason, setReason, error, submitting, reject } = useReject(suggestion, onClose);
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose} disabled={submitting}>
                Cancelar
            </Button>
            <Button variant="danger" onClick={reject} loading={submitting}>
                Rejeitar sugestão
            </Button>
        </>
    );
    return (
        <Dialog open onClose={onClose} title={`Rejeitar “${suggestion.title}”`} footer={footer} closeOnBackdrop={false}>
            <FormField id="reject-reason" label="Motivo (opcional)" error={error}>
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
