import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Notice, SectionCard, textLink } from '../../../components/adm/AdmUi';
import { Button, FormField, Input, Select, Textarea } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

interface Incident {
    id: number;
    title: string;
    incident_type: string;
    detected_at: string;
    systems_affected: string;
    data_categories_affected: string;
    estimated_subjects_count: number | null;
    severity: string;
    relevant_risk: boolean;
    containment_measures: string;
    status: string;
    anpd_deadline_at: string | null;
    anpd_overdue: boolean;
    revision: number;
}

interface EventRow {
    id: number;
    actor_name: string | null;
    event_type: string;
    summary: string | null;
    created_at: string;
}

const STATUS_OPTIONS = [
    { value: 'aberto', label: 'Aberto' },
    { value: 'em_contencao', label: 'Em contenção' },
    { value: 'comunicado_anpd', label: 'Comunicado à ANPD' },
    { value: 'encerrado', label: 'Encerrado' },
];

function UpdateForm({ incident }: { incident: Incident }) {
    const form = useForm({
        expected_revision: incident.revision,
        status: incident.status,
        relevant_risk: incident.relevant_risk,
        containment_measures: incident.containment_measures,
        event_note: '',
    });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.patch(`/adm/incidentes/${incident.id}`);
    };
    return (
        <SectionCard title={incident.title}>
            <form onSubmit={submit} className="space-y-4">
                <FormField label="Status">
                    <Select
                        value={form.data.status}
                        onChange={(e) => form.setData('status', e.target.value)}
                        options={STATUS_OPTIONS}
                    />
                </FormField>
                <FormField label="Medidas de contenção">
                    <Textarea
                        rows={3}
                        value={form.data.containment_measures}
                        onChange={(e) => form.setData('containment_measures', e.target.value)}
                    />
                </FormField>
                <FormField label="Nota de atualização (histórico imutável)">
                    <Input value={form.data.event_note} onChange={(e) => form.setData('event_note', e.target.value)} />
                </FormField>
                <Button type="submit" loading={form.processing}>
                    Atualizar incidente
                </Button>
            </form>
        </SectionCard>
    );
}

function EventLog({ events }: { events: EventRow[] }) {
    return (
        <section className="rounded-card border border-border bg-surface p-5 shadow-elev-1">
            <h3 className="font-serif text-lg text-foreground">Histórico imutável</h3>
            <ul className="mt-3 space-y-2 text-sm text-foreground">
                {events.map((ev) => (
                    <li key={ev.id} className="border-b border-border pb-2">
                        <span className="font-medium">{ev.actor_name ?? 'Usuário removido'}</span> · {ev.event_type} ·{' '}
                        <span className="text-foreground-muted tabular-nums">{ev.created_at}</span>
                        {ev.summary && <p className="text-foreground-muted">{ev.summary}</p>}
                    </li>
                ))}
            </ul>
        </section>
    );
}

export default function IncidentShow({
    incident,
    events,
    anpd_deadline_text,
}: {
    incident: Incident;
    events: EventRow[];
    anpd_deadline_text: string;
}) {
    return (
        <ErpLayout title={incident.title}>
            <Head title={incident.title} />
            <div className="space-y-6">
                <Link href="/adm/incidentes" className={`${textLink} text-sm`}>
                    ← Voltar para Incidentes de segurança
                </Link>
                <Notice tone="warning">
                    <strong>Prazo referencial ANPD:</strong> {anpd_deadline_text}
                    {incident.anpd_deadline_at && ` · Vencimento estimado: ${incident.anpd_deadline_at}`}
                </Notice>
                <UpdateForm incident={incident} />
                <EventLog events={events} />
            </div>
        </ErpLayout>
    );
}
