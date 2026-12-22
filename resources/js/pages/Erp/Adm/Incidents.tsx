import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { checkClass, Notice, SectionCard } from '../../../components/adm/AdmUi';
import FormFromButton, { FormEnd } from '../../../components/law/cases/FormFromButton';
import { Lively } from '../../../components/motion';
import { Badge, Button, EmptyState, FormField, Input, Select, Textarea } from '../../../components/ui';
import { formatTimestampBR } from '../../../i18n/cases';
import { securityText } from '../../../i18n/security';
import ErpLayout from '../../../layouts/ErpLayout';

const severityLabel = (value: string) => (securityText.incidentSeverities as Record<string, string>)[value] ?? value;
const statusLabel = (value: string) => (securityText.incidentStatuses as Record<string, string>)[value] ?? value;

interface Incident {
    id: number;
    title: string;
    incident_type: string;
    detected_at: string;
    severity: string;
    relevant_risk: boolean;
    status: string;
    anpd_deadline_at: string | null;
    anpd_overdue: boolean;
}

const TYPE_OPTIONS = [
    { value: 'acesso_indevido', label: 'Acesso indevido' },
    { value: 'vazamento', label: 'Vazamento' },
    { value: 'indisponibilidade', label: 'Indisponibilidade' },
    { value: 'perda_dispositivo', label: 'Perda de dispositivo' },
    { value: 'outro', label: 'Outro' },
];

const SEVERITY_OPTIONS = [
    { value: 'baixo', label: 'Baixo' },
    { value: 'medio', label: 'Médio' },
    { value: 'alto', label: 'Alto' },
    { value: 'critico', label: 'Crítico' },
];

function useIncidentForm(close: () => void) {
    const form = useForm({
        title: '',
        incident_type: 'acesso_indevido',
        detected_at: new Date().toISOString().slice(0, 16) + ':00Z',
        systems_affected: '',
        data_categories_affected: '',
        estimated_subjects_count: '',
        severity: 'medio',
        relevant_risk: false,
        containment_measures: '',
    });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.transform((d) => ({
            ...d,
            estimated_subjects_count: d.estimated_subjects_count === '' ? null : Number(d.estimated_subjects_count),
        }));
        form.post('/adm/incidentes', { onSuccess: close });
    };
    return { form, submit };
}

type IncidentForm = ReturnType<typeof useIncidentForm>['form'];
type TextKey = 'title' | 'systems_affected' | 'data_categories_affected';

function TextInput({ form, name, label }: { form: IncidentForm; name: TextKey; label: string }) {
    return (
        <FormField label={label} required error={form.errors[name]}>
            <Input value={form.data[name]} onChange={(e) => form.setData(name, e.target.value)} />
        </FormField>
    );
}

function IncidentFields({ form }: { form: IncidentForm }) {
    return (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <TextInput form={form} name="title" label="Título" />
            <FormField label="Tipo">
                <Select
                    value={form.data.incident_type}
                    onChange={(e) => form.setData('incident_type', e.target.value)}
                    options={TYPE_OPTIONS}
                />
            </FormField>
            <TextInput form={form} name="systems_affected" label="Sistemas afetados" />
            <TextInput form={form} name="data_categories_affected" label="Categorias de dados afetadas" />
            <FormField label="Severidade">
                <Select
                    value={form.data.severity}
                    onChange={(e) => form.setData('severity', e.target.value)}
                    options={SEVERITY_OPTIONS}
                />
            </FormField>
            <FormField label="Estimativa de titulares afetados">
                <Input
                    type="number"
                    min={0}
                    value={form.data.estimated_subjects_count}
                    onChange={(e) => form.setData('estimated_subjects_count', e.target.value)}
                />
            </FormField>
        </div>
    );
}

function IncidentFormBody({ close }: { close: () => void }) {
    const { form, submit } = useIncidentForm(close);
    return (
        <form onSubmit={submit} className="space-y-4">
            <IncidentFields form={form} />
            <label className="flex items-center gap-2 text-sm text-foreground">
                <input
                    type="checkbox"
                    className={checkClass}
                    checked={form.data.relevant_risk}
                    onChange={(e) => form.setData('relevant_risk', e.target.checked)}
                />
                Pode acarretar risco ou dano relevante aos titulares (ativa prazo ANPD)
            </label>
            <FormField label="Medidas de contenção adotadas" required error={form.errors.containment_measures}>
                <Textarea
                    rows={3}
                    value={form.data.containment_measures}
                    onChange={(e) => form.setData('containment_measures', e.target.value)}
                />
            </FormField>
            <FormEnd onCancel={close}>
                <Button type="submit" size="sm" loading={form.processing}>
                    Registrar incidente
                </Button>
            </FormEnd>
        </form>
    );
}

function IncidentItem({ incident: inc }: { incident: Incident }) {
    return (
        <li className="flex flex-wrap items-center justify-between gap-2 py-3">
            <div>
                <Link
                    href={`/adm/incidentes/${inc.id}`}
                    className="ax-focus-ring rounded-control font-medium text-foreground hover:underline"
                >
                    {inc.title}
                </Link>
                <p className="text-xs text-foreground-muted">
                    {severityLabel(inc.severity)} · {statusLabel(inc.status)} · Detectado em{' '}
                    {formatTimestampBR(inc.detected_at)}
                </p>
            </div>
            {inc.anpd_overdue && <Badge tone="danger">Prazo ANPD vencido</Badge>}
        </li>
    );
}

function IncidentHistory({ incidents }: { incidents: Incident[] }) {
    if (incidents.length === 0) {
        return (
            <SectionCard variant="plain" title="Histórico de incidentes">
                <EmptyState title="Nenhum incidente registrado." />
            </SectionCard>
        );
    }
    return (
        <SectionCard title="Histórico de incidentes">
            <Lively as="ul" className="divide-y divide-border">
                {incidents.map((inc) => (
                    <IncidentItem key={inc.id} incident={inc} />
                ))}
            </Lively>
        </SectionCard>
    );
}

export default function Incidents({
    incidents,
    anpd_deadline_text,
}: {
    incidents: Incident[];
    anpd_deadline_text: string;
}) {
    return (
        <ErpLayout
            title={securityText.incidentsTitle}
            description="Registro interno de incidentes com dados pessoais e do prazo de comunicação."
        >
            <Head title={securityText.incidentsTitle} />
            <div className="space-y-6">
                <Notice tone="warning">
                    <strong>Art. 48 LGPD:</strong> {anpd_deadline_text} Este sistema não envia comunicações
                    automaticamente à ANPD.
                </Notice>
                <FormFromButton
                    button="Novo incidente"
                    label="Registrar incidente de segurança"
                    variant="primary"
                    form={(close) => <IncidentFormBody close={close} />}
                />
                <IncidentHistory incidents={incidents} />
            </div>
        </ErpLayout>
    );
}
