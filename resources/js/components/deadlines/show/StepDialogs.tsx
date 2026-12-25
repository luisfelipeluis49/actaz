import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { formatTimestampBR } from '../../../i18n/cases';
import { useUploadCheck } from '../../../lib/useUploadCheck';
import { FormField, Input, Textarea } from '../../ui';
import { FormDialog, WIDE } from '../FormDialog';
import { choiceClass, InlineError } from '../surface';
import { ChangeHistory } from './ChangeHistory';
import type { ChangeRow } from './changes';
import { ProofDownload } from './ProofList';
import type { ProofRow } from './types';

/** The forms of the steps (#29): file the protocol, double-check it, or return it for correction. */

type StepDialogProps = { base: string; onClose: () => void };

/** Current São Paulo time as a `datetime-local` value, used as the input's maximum. */
function nowLocalSaoPaulo(): string {
    const parts = new Intl.DateTimeFormat('en-CA', {
        timeZone: 'America/Sao_Paulo',
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        hourCycle: 'h23',
    }).formatToParts(new Date());
    const get = (type: string) => parts.find((p) => p.type === type)?.value ?? '00';
    return `${get('year')}-${get('month')}-${get('day')}T${get('hour')}:${get('minute')}`;
}

type FilingData = { proof: File | null; protocol_number: string; filed_at: string };

function ProtocolFields({ form }: { form: InertiaFormProps<FilingData> }) {
    const { data, setData, errors } = form;
    return (
        <>
            <FormField id="protocol_number" label="Número do protocolo" error={errors.protocol_number} required>
                <Input
                    maxLength={100}
                    value={data.protocol_number}
                    onChange={(e) => setData('protocol_number', e.target.value)}
                />
            </FormField>
            <FormField
                id="filed_at"
                label="Data e hora do protocolo"
                error={errors.filed_at}
                hint="Horário de Brasília. Não pode estar no futuro."
                required
            >
                <Input
                    type="datetime-local"
                    max={nowLocalSaoPaulo()}
                    value={data.filed_at}
                    onChange={(e) => setData('filed_at', e.target.value)}
                />
            </FormField>
        </>
    );
}

export function FilingDialog({ base, maxProofKilobytes, onClose }: StepDialogProps & { maxProofKilobytes: number }) {
    const form = useForm<FilingData>({ proof: null, protocol_number: '', filed_at: '' });
    const check = useUploadCheck('proof');
    const options = {
        forceFormData: true,
        preserveScroll: true,
        onSuccess: onClose,
        onHttpException: check.onHttpException,
    };
    return (
        <FormDialog
            title="Registrar protocolo"
            form={form}
            onSubmit={() => form.post(`${base}/protocolo`, options)}
            onClose={onClose}
            submitLabel="Registrar protocolo"
        >
            <FormField
                id="proof"
                label="Comprovante de protocolo"
                error={check.problem ?? form.errors.proof}
                hint={`PDF, JPG ou PNG, até ${Math.round(maxProofKilobytes / 1024)} MB.`}
                required
                className={WIDE}
            >
                <Input
                    type="file"
                    accept="application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png"
                    onChange={(e) => form.setData('proof', check.take(e.target))}
                    className="py-1.5"
                />
            </FormField>
            <ProtocolFields form={form} />
        </FormDialog>
    );
}

/** What there is to compare the deadline with. */
function Receipt({ proof }: { proof: ProofRow }) {
    return (
        <div className={`${WIDE} flex flex-wrap items-center justify-between gap-3`}>
            <div className="min-w-0 text-sm">
                <p className="font-semibold [overflow-wrap:anywhere]">Protocolo {proof.protocol_number}</p>
                <p className="mt-0.5 text-[0.8125rem] text-foreground-muted">
                    {formatTimestampBR(proof.filed_at)}
                    {proof.uploaded_by_name && `, registrado por ${proof.uploaded_by_name}`}
                </p>
            </div>
            <ProofDownload proof={proof} />
        </div>
    );
}

/** Whoever checks sees that the date is not the first one, and why. */
function DateChanges({ changes }: { changes: ChangeRow[] }) {
    if (changes.length === 0) return null;
    return (
        <fieldset className={`${WIDE} min-w-0 border-t border-border pt-4`}>
            <legend className="float-left mb-3 text-sm font-semibold">A data deste prazo foi alterada</legend>
            <div className="clear-both">
                <ChangeHistory changes={changes} />
            </div>
        </fieldset>
    );
}

/**
 * The proof when the dialog opened: a refusal brings the page as it is now, and a newer proof needs a look of its own
 * (#519).
 */
const useOpenedProof = (proof?: ProofRow) => useState(proof)[0];

type ReviewDialogProps = StepDialogProps & { proof?: ProofRow };

type CheckDialogProps = ReviewDialogProps & {
    changes: ChangeRow[];
    /** What is still open about the date. */
    notice?: ReactNode;
};

/** The double check, by someone other than who filed. */
export function CheckDialog({ base, changes, notice, onClose, ...props }: CheckDialogProps) {
    const proof = useOpenedProof(props.proof);
    const form = useForm({ proof_matches: false, proof_id: proof?.id ?? null });
    const error = form.errors.proof_matches;
    return (
        <FormDialog
            title="Conferir protocolo"
            description="Dupla checagem: quem confere não é quem registrou o protocolo."
            form={form}
            onSubmit={() => form.post(`${base}/conclusao`, { preserveScroll: true, onSuccess: onClose })}
            onClose={onClose}
            submitLabel="Marcar como cumprido"
        >
            {notice}
            {proof && <Receipt proof={proof} />}
            <DateChanges changes={changes} />
            <div className={WIDE}>
                <label className="flex cursor-pointer items-start gap-2.5 text-sm">
                    <input
                        id="proof_matches"
                        type="checkbox"
                        data-autofocus
                        checked={form.data.proof_matches}
                        onChange={(e) => form.setData('proof_matches', e.target.checked)}
                        aria-invalid={Boolean(error)}
                        aria-describedby={error ? 'proof_matches-error' : undefined}
                        className={`${choiceClass} mt-0.5`}
                    />
                    Conferi o comprovante: o processo, a peça e o protocolo correspondem a este prazo.
                </label>
                <InlineError id="proof_matches-error" error={error} role="alert" />
            </div>
        </FormDialog>
    );
}

export function ReturnDialog({ base, onClose, ...props }: ReviewDialogProps) {
    const proof = useOpenedProof(props.proof);
    const form = useForm({ reason: '', proof_id: proof?.id ?? null });
    return (
        <FormDialog
            title="Devolver para correção"
            description="O prazo volta para “Em andamento” e o motivo fica no comprovante."
            form={form}
            onSubmit={() => form.post(`${base}/devolucao`, { preserveScroll: true, onSuccess: onClose })}
            onClose={onClose}
            submitLabel="Devolver protocolo"
        >
            <FormField id="reason" label="Motivo da devolução" error={form.errors.reason} required className={WIDE}>
                <Textarea
                    rows={3}
                    maxLength={1000}
                    value={form.data.reason}
                    onChange={(e) => form.setData('reason', e.target.value)}
                />
            </FormField>
        </FormDialog>
    );
}
