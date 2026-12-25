import { Link, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { linkClass, SectionCard } from '../deadlines/surface';
import { Button, FormField, Select, Textarea } from '../ui';
import type { CaseSummary, PublicationView } from './PublicationDetails';

export interface GeneratedDeadline {
    id: number;
    title: string;
    fatal_deadline: string;
    completed: boolean;
    cancelled: boolean;
}

function LinkForm({ action, cases, current }: { action: string; cases: CaseSummary[]; current: CaseSummary | null }) {
    const form = useForm({ legal_case_id: current ? String(current.id) : '' });

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => ({
            legal_case_id: values.legal_case_id === '' ? null : Number(values.legal_case_id),
        }));
        form.post(action, { preserveScroll: true });
    };

    return (
        <form onSubmit={submit} noValidate className="mt-4 space-y-3">
            <FormField
                id="legal_case_id"
                label={current ? 'Alterar processo' : 'Vincular a um processo'}
                error={form.errors.legal_case_id}
            >
                <Select
                    value={form.data.legal_case_id}
                    onChange={(e) => form.setData('legal_case_id', e.target.value)}
                    placeholder="Selecione…"
                    options={cases.map((c) => ({
                        value: String(c.id),
                        label: c.case_number ? `${c.case_number} — ${c.title}` : c.title,
                    }))}
                />
            </FormField>
            <Button type="submit" disabled={form.processing}>
                Vincular
            </Button>
        </form>
    );
}

export function CaseCard({
    base,
    linkedCase,
    cases,
    suggestedUser,
    canManage,
}: {
    base: string;
    linkedCase: CaseSummary | null;
    cases: CaseSummary[];
    suggestedUser: { id: number; name: string } | null;
    canManage: boolean;
}) {
    return (
        <SectionCard id="case-title" title="Processo">
            {linkedCase ? (
                <p className="text-sm">
                    <Link href={`/erp/juridico/cases/${linkedCase.id}`} className={linkClass}>
                        {linkedCase.title}
                    </Link>
                    {linkedCase.case_number && (
                        <span className="block font-mono text-xs text-foreground-muted">{linkedCase.case_number}</span>
                    )}
                </p>
            ) : (
                <p className="text-sm text-foreground-muted">
                    Nenhum processo do escritório tem este número CNJ.
                    {suggestedUser && <> Advogado(a) intimado(a): {suggestedUser.name}.</>}
                </p>
            )}
            {canManage && <LinkForm action={`${base}/processo`} cases={cases} current={linkedCase} />}
        </SectionCard>
    );
}

export function DeadlinesCard({ deadlines, askToLink }: { deadlines: GeneratedDeadline[]; askToLink: boolean }) {
    return (
        <SectionCard id="deadlines-title" title="Prazos gerados">
            {deadlines.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhum prazo gerado a partir desta publicação.</p>
            ) : (
                <ul className="space-y-2 text-sm text-foreground">
                    {deadlines.map((deadline) => (
                        <li key={deadline.id}>
                            <span className="font-medium">{deadline.title}</span> — vence em{' '}
                            <span className="tabular-nums">{formatPlainDateBR(deadline.fatal_deadline)}</span>
                            {deadline.completed && ' (concluído)'}
                            {deadline.cancelled && ' (cancelado)'}
                        </li>
                    ))}
                </ul>
            )}
            {deadlines.length > 0 && deadlines.every(({ cancelled }) => cancelled) && (
                <p className="mt-3 text-sm font-medium">Não há prazo em aberto para esta publicação.</p>
            )}
            {askToLink && (
                <p className="mt-3 text-sm text-foreground-muted">
                    Vincule a publicação a um processo para gerar um prazo.
                </p>
            )}
        </SectionCard>
    );
}

function DismissForm({ action }: { action: string }) {
    const form = useForm({ reason: '' });

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(action, { preserveScroll: true });
    };

    return (
        <form onSubmit={submit} noValidate className="space-y-3">
            <FormField id="reason" label="Motivo do descarte" error={form.errors.reason}>
                <Textarea
                    rows={3}
                    maxLength={1000}
                    value={form.data.reason}
                    onChange={(e) => form.setData('reason', e.target.value)}
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={form.processing}>
                Descartar publicação
            </Button>
        </form>
    );
}

export function TriageCard({ base, publication }: { base: string; publication: PublicationView }) {
    const pending = publication.status === 'matched' || publication.status === 'unmatched';
    return (
        <SectionCard id="triage-title" title="Triagem">
            {pending && <DismissForm action={`${base}/descarte`} />}
            {publication.status === 'dismissed' && (
                <div className="space-y-3 text-sm">
                    <p>
                        Descartada: <span className="text-foreground-muted">{publication.dismissed_reason}</span>
                    </p>
                    <Button onClick={() => router.delete(`${base}/descarte`)}>Devolver à caixa de entrada</Button>
                </div>
            )}
            {publication.status === 'processed' && (
                <p className="text-sm text-foreground-muted">Publicação processada: prazo gerado.</p>
            )}
        </SectionCard>
    );
}
