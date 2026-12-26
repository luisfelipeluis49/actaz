import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Notice, SectionCard, textLink } from '../../../components/adm/AdmUi';
import { PageFlash } from '../../../components/PageFlash';
import { Lively } from '../../../components/motion';
import { Button, FormField, Input, Select, Textarea } from '../../../components/ui';
import { formatTimestampBR } from '../../../i18n/cases';
import { securityText } from '../../../i18n/security';
import { hintFor } from '../../../i18n/unreadable';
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
    containment_unreadable: boolean;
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

type ContainmentProps = { value: string; onChange: (value: string) => void; error?: string; lost: boolean };

function ContainmentField({ value, onChange, error, lost }: ContainmentProps) {
    return (
        <FormField label="Medidas de contenção" hint={hintFor(lost)} error={error}>
            <Textarea rows={3} value={value} onChange={(e) => onChange(e.target.value)} />
        </FormField>
    );
}

function UpdateForm({ incident }: { incident: Incident }) {
    const form = useForm({
        expected_revision: incident.revision,
        status: incident.status,
        relevant_risk: incident.relevant_risk,
        containment_measures: incident.containment_unreadable ? '' : incident.containment_measures,
        event_note: '',
    });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.patch(`/adm/incidentes/${incident.id}`);
    };
    return (
        <SectionCard title="Atualizar incidente">
            <form onSubmit={submit} className="space-y-4">
                <FormField label="Status">
                    <Select
                        value={form.data.status}
                        onChange={(e) => form.setData('status', e.target.value)}
                        options={STATUS_OPTIONS}
                    />
                </FormField>
                <ContainmentField
                    value={form.data.containment_measures}
                    onChange={(value) => form.setData('containment_measures', value)}
                    error={form.errors.containment_measures}
                    lost={incident.containment_unreadable}
                />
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
        <SectionCard title="Histórico imutável">
            <Lively as="ul" className="space-y-2 text-sm text-foreground">
                {events.map((ev) => (
                    <li key={ev.id} className="border-b border-border pb-2">
                        <span className="font-medium">{ev.actor_name ?? 'Usuário removido'}</span> · {ev.event_type} ·{' '}
                        <span className="text-foreground-muted tabular-nums">{formatTimestampBR(ev.created_at)}</span>
                        {ev.summary && <p className="text-foreground-muted">{ev.summary}</p>}
                    </li>
                ))}
            </Lively>
        </SectionCard>
    );
}

function BackToIncidents() {
    return (
        <Link href="/adm/incidentes" className={textLink}>
            ← Voltar para Incidentes de segurança
        </Link>
    );
}

function Summary({ incident }: { incident: Incident }) {
    const severity = (securityText.incidentSeverities as Record<string, string>)[incident.severity];
    const status = (securityText.incidentStatuses as Record<string, string>)[incident.status];
    return (
        <p>
            Severidade: {severity ?? incident.severity} · Status: {status ?? incident.status} · Detectado em{' '}
            {formatTimestampBR(incident.detected_at)}
        </p>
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
        <ErpLayout title={incident.title} lead={<BackToIncidents />} description={<Summary incident={incident} />}>
            <Head title={incident.title} />
            <div className="space-y-6">
                <PageFlash errors="none" className="" />
                <Notice tone="warning">
                    <strong>Prazo referencial ANPD:</strong> {anpd_deadline_text}
                    {incident.anpd_deadline_at &&
                        ` · Vencimento estimado: ${formatTimestampBR(incident.anpd_deadline_at)}`}
                </Notice>
                <UpdateForm incident={incident} />
                <EventLog events={events} />
            </div>
        </ErpLayout>
    );
}
