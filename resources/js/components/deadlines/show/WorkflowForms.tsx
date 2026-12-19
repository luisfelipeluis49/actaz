import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { Button, Card, FormField, Input, Select, Textarea } from '../../ui';
import { choiceClass, InlineError } from '../surface';

/** The work-step forms of a deadline (#29): assign, start, file the protocol, double-check or return. */

function FormCard({
    id,
    title,
    onSubmit,
    multipart,
    children,
}: {
    id: string;
    title: string;
    onSubmit: (event: FormEvent) => void;
    multipart?: boolean;
    children: ReactNode;
}) {
    return (
        <Card className="p-6">
            <form
                onSubmit={onSubmit}
                noValidate
                encType={multipart ? 'multipart/form-data' : undefined}
                aria-labelledby={id}
                className="space-y-4"
            >
                <h2 id={id} className="font-serif text-xl text-foreground">
                    {title}
                </h2>
                {children}
            </form>
        </Card>
    );
}

export function AssignForm({
    base,
    assigneeId,
    assignable,
}: {
    base: string;
    assigneeId: number | null;
    assignable: { id: number; name: string }[];
}) {
    const form = useForm({ assignee_id: assigneeId ? String(assigneeId) : '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${base}/atribuicao`, { preserveScroll: true });
    };
    return (
        <FormCard
            id="assign-title"
            title={assigneeId ? 'Reatribuir responsável' : 'Atribuir responsável'}
            onSubmit={submit}
        >
            <FormField
                id="assignee_id"
                label="Advogado responsável"
                error={form.errors.assignee_id}
                hint="Somente advogados ativos, com acesso a este processo."
            >
                <Select
                    value={form.data.assignee_id}
                    onChange={(e) => form.setData('assignee_id', e.target.value)}
                    placeholder="Selecione…"
                    options={assignable.map((member) => ({ value: String(member.id), label: member.name }))}
                />
            </FormField>
            <Button type="submit" disabled={form.processing}>
                Salvar responsável
            </Button>
        </FormCard>
    );
}

export function StartForm({ base }: { base: string }) {
    const form = useForm({});
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${base}/inicio`, { preserveScroll: true });
    };
    return (
        <Card className="p-6">
            <form onSubmit={submit} aria-labelledby="start-title" className="space-y-4">
                <h2 id="start-title" className="font-serif text-xl text-foreground">
                    Iniciar trabalho
                </h2>
                <p className="text-sm text-foreground-muted">Você é o responsável por este prazo.</p>
                <Button type="submit" disabled={form.processing}>
                    Iniciar trabalho
                </Button>
            </form>
        </Card>
    );
}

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
    return (
        <>
            <FormField id="protocol_number" label="Número do protocolo" error={form.errors.protocol_number}>
                <Input
                    required
                    maxLength={100}
                    value={form.data.protocol_number}
                    onChange={(e) => form.setData('protocol_number', e.target.value)}
                />
            </FormField>
            <FormField
                id="filed_at"
                label="Data e hora do protocolo"
                error={form.errors.filed_at}
                hint="Horário de Brasília. Não pode estar no futuro."
            >
                <Input
                    type="datetime-local"
                    required
                    max={nowLocalSaoPaulo()}
                    value={form.data.filed_at}
                    onChange={(e) => form.setData('filed_at', e.target.value)}
                />
            </FormField>
        </>
    );
}

export function FilingForm({ base, maxProofKilobytes }: { base: string; maxProofKilobytes: number }) {
    const form = useForm<FilingData>({ proof: null, protocol_number: '', filed_at: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${base}/protocolo`, { forceFormData: true, preserveScroll: true });
    };
    const maxMegabytes = Math.round(maxProofKilobytes / 1024);
    return (
        <FormCard id="filing-title" title="Registrar protocolo" onSubmit={submit} multipart>
            <FormField
                id="proof"
                label="Comprovante de protocolo"
                error={form.errors.proof}
                hint={`PDF, JPG ou PNG, até ${maxMegabytes} MB.`}
            >
                <Input
                    type="file"
                    accept="application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png"
                    required
                    onChange={(e) => form.setData('proof', e.target.files?.[0] ?? null)}
                    className="py-1.5"
                />
            </FormField>
            <ProtocolFields form={form} />
            <Button type="submit" disabled={form.processing}>
                Registrar protocolo
            </Button>
        </FormCard>
    );
}

function ConfirmCheckForm({ base }: { base: string }) {
    const form = useForm({ proof_matches: false });
    const error = form.errors.proof_matches;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${base}/conclusao`, { preserveScroll: true });
    };
    return (
        <form onSubmit={submit} noValidate className="space-y-3">
            <div className="flex items-start gap-2">
                <input
                    id="proof_matches"
                    type="checkbox"
                    checked={form.data.proof_matches}
                    onChange={(e) => form.setData('proof_matches', e.target.checked)}
                    aria-invalid={Boolean(error)}
                    aria-describedby={error ? 'proof_matches-error' : undefined}
                    className={`${choiceClass} mt-1`}
                />
                <label htmlFor="proof_matches" className="text-sm text-foreground">
                    Conferi o comprovante: o processo, a peça e o protocolo correspondem a este prazo.
                </label>
            </div>
            <InlineError id="proof_matches-error" error={error} />
            <Button type="submit" disabled={form.processing}>
                Confirmar e marcar como cumprido
            </Button>
        </form>
    );
}

function ReturnForm({ base }: { base: string }) {
    const form = useForm({ reason: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${base}/devolucao`, { preserveScroll: true });
    };
    return (
        <form onSubmit={submit} noValidate className="space-y-3 border-t border-border pt-4">
            <FormField id="reason" label="Motivo da devolução" error={form.errors.reason}>
                <Textarea
                    rows={3}
                    maxLength={1000}
                    value={form.data.reason}
                    onChange={(e) => form.setData('reason', e.target.value)}
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={form.processing}>
                Devolver para correção
            </Button>
        </form>
    );
}

/** Double check by someone other than the filer: confirm (completes) or return for correction. */
export function CheckSection({ base }: { base: string }) {
    return (
        <Card as="section" aria-labelledby="check-title" className="space-y-6 p-6">
            <h2 id="check-title" className="font-serif text-xl text-foreground">
                Dupla checagem
            </h2>
            <ConfirmCheckForm base={base} />
            <ReturnForm base={base} />
        </Card>
    );
}
