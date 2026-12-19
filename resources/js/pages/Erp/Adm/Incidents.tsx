import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { checkClass, Notice, SectionCard } from '../../../components/adm/AdmUi';
import { Badge, Button, FormField, Input, Select, Textarea } from '../../../components/ui';
import { securityText } from '../../../i18n/security';
import ErpLayout from '../../../layouts/ErpLayout';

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

function useIncidentForm() {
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
        form.post('/adm/incidentes');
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

function NewIncidentForm() {
    const { form, submit } = useIncidentForm();
    return (
        <SectionCard title="Registrar incidente de segurança">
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
                <Button type="submit" loading={form.processing}>
                    Registrar incidente
                </Button>
            </form>
        </SectionCard>
    );
}

function IncidentHistory({ incidents }: { incidents: Incident[] }) {
    return (
        <SectionCard title="Histórico de incidentes">
            <ul className="divide-y divide-border">
                {incidents.map((inc) => (
                    <li key={inc.id} className="flex flex-wrap items-center justify-between gap-2 py-3">
                        <div>
                            <Link
                                href={`/adm/incidentes/${inc.id}`}
                                className="ax-focus-ring rounded-control font-medium text-foreground hover:underline"
                            >
                                {inc.title}
                            </Link>
                            <p className="text-xs text-foreground-muted">
                                {inc.severity} · {inc.status} · Detectado em {inc.detected_at}
                            </p>
                        </div>
                        {inc.anpd_overdue && <Badge tone="danger">Prazo ANPD vencido</Badge>}
                    </li>
                ))}
            </ul>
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
        <ErpLayout title={securityText.incidentsTitle}>
            <Head title={securityText.incidentsTitle} />
            <div className="space-y-6">
                <Notice tone="warning">
                    <strong>Art. 48 LGPD:</strong> {anpd_deadline_text} Este sistema não envia comunicações
                    automaticamente à ANPD.
                </Notice>
                <NewIncidentForm />
                <IncidentHistory incidents={incidents} />
            </div>
        </ErpLayout>
    );
}
