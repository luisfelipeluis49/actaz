import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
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

export default function IncidentShow({
    incident,
    events,
    anpd_deadline_text,
}: {
    incident: Incident;
    events: EventRow[];
    anpd_deadline_text: string;
}) {
    const form = useForm({
        expected_revision: incident.revision,
        status: incident.status,
        relevant_risk: incident.relevant_risk,
        containment_measures: incident.containment_measures,
        event_note: '',
    });

    function submit(e: FormEvent) {
        e.preventDefault();
        form.patch(`/adm/incidentes/${incident.id}`);
    }

    return (
        <ErpLayout title={incident.title}>
            <Head title={incident.title} />
            <div className="space-y-6">
                <Link href="/adm/incidentes" className="text-sm font-medium text-slate-700 hover:underline">
                    ← Voltar para Incidentes de segurança
                </Link>

                <div className="rounded-lg border border-amber-200 bg-amber-50 p-4 text-sm text-amber-900">
                    <strong>Prazo referencial ANPD:</strong> {anpd_deadline_text}
                    {incident.anpd_deadline_at && ` · Vencimento estimado: ${incident.anpd_deadline_at}`}
                </div>

                <form onSubmit={submit} className="space-y-4 rounded-xl border border-slate-200 bg-white p-6">
                    <h2 className="text-lg font-semibold text-slate-900">{incident.title}</h2>
                    <label className="block text-sm font-medium text-slate-700">
                        Status
                        <select
                            value={form.data.status}
                            onChange={(e) => form.setData('status', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        >
                            <option value="aberto">Aberto</option>
                            <option value="em_contencao">Em contenção</option>
                            <option value="comunicado_anpd">Comunicado à ANPD</option>
                            <option value="encerrado">Encerrado</option>
                        </select>
                    </label>
                    <label className="block text-sm font-medium text-slate-700">
                        Medidas de contenção
                        <textarea
                            rows={3}
                            value={form.data.containment_measures}
                            onChange={(e) => form.setData('containment_measures', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        />
                    </label>
                    <label className="block text-sm font-medium text-slate-700">
                        Nota de atualização (histórico imutável)
                        <input
                            type="text"
                            value={form.data.event_note}
                            onChange={(e) => form.setData('event_note', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        />
                    </label>
                    <button
                        type="submit"
                        disabled={form.processing}
                        className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white"
                    >
                        Atualizar incidente
                    </button>
                </form>

                <section className="rounded-xl border border-slate-200 bg-white p-6">
                    <h3 className="text-base font-semibold text-slate-900">Histórico imutável</h3>
                    <ul className="mt-3 space-y-2 text-sm">
                        {events.map((ev) => (
                            <li key={ev.id} className="border-b border-slate-100 pb-2">
                                <span className="font-medium">{ev.actor_name ?? 'Usuário removido'}</span> ·{' '}
                                {ev.event_type} · <span className="text-slate-500">{ev.created_at}</span>
                                {ev.summary && <p className="text-slate-700">{ev.summary}</p>}
                            </li>
                        ))}
                    </ul>
                </section>
            </div>
        </ErpLayout>
    );
}
