import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { securityText } from '../../../i18n/security';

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

export default function Incidents({
    incidents,
    anpd_deadline_text,
}: {
    incidents: Incident[];
    anpd_deadline_text: string;
}) {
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

    function submit(e: FormEvent) {
        e.preventDefault();
        form.transform((d) => ({
            ...d,
            estimated_subjects_count: d.estimated_subjects_count === '' ? null : Number(d.estimated_subjects_count),
        }));
        form.post('/adm/incidentes');
    }

    return (
        <ErpLayout title={securityText.incidentsTitle}>
            <Head title={securityText.incidentsTitle} />
            <div className="space-y-6">
                <div className="rounded-lg border border-amber-200 bg-amber-50 p-4 text-sm text-amber-900">
                    <strong>Art. 48 LGPD:</strong> {anpd_deadline_text} Este sistema não envia comunicações
                    automaticamente à ANPD.
                </div>

                <form onSubmit={submit} className="space-y-4 rounded-xl border border-slate-200 bg-white p-6">
                    <h2 className="text-lg font-semibold text-slate-900">Registrar incidente de segurança</h2>
                    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                        <label className="block text-sm font-medium text-slate-700">
                            Título
                            <input
                                type="text"
                                required
                                value={form.data.title}
                                onChange={(e) => form.setData('title', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Tipo
                            <select
                                value={form.data.incident_type}
                                onChange={(e) => form.setData('incident_type', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            >
                                <option value="acesso_indevido">Acesso indevido</option>
                                <option value="vazamento">Vazamento</option>
                                <option value="indisponibilidade">Indisponibilidade</option>
                                <option value="perda_dispositivo">Perda de dispositivo</option>
                                <option value="outro">Outro</option>
                            </select>
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Sistemas afetados
                            <input
                                type="text"
                                required
                                value={form.data.systems_affected}
                                onChange={(e) => form.setData('systems_affected', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Categorias de dados afetadas
                            <input
                                type="text"
                                required
                                value={form.data.data_categories_affected}
                                onChange={(e) => form.setData('data_categories_affected', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Severidade
                            <select
                                value={form.data.severity}
                                onChange={(e) => form.setData('severity', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            >
                                <option value="baixo">Baixo</option>
                                <option value="medio">Médio</option>
                                <option value="alto">Alto</option>
                                <option value="critico">Crítico</option>
                            </select>
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Estimativa de titulares afetados
                            <input
                                type="number"
                                min={0}
                                value={form.data.estimated_subjects_count}
                                onChange={(e) => form.setData('estimated_subjects_count', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                    </div>
                    <label className="flex items-center gap-2 text-sm text-slate-700">
                        <input
                            type="checkbox"
                            checked={form.data.relevant_risk}
                            onChange={(e) => form.setData('relevant_risk', e.target.checked)}
                        />
                        Pode acarretar risco ou dano relevante aos titulares (ativa prazo ANPD)
                    </label>
                    <label className="block text-sm font-medium text-slate-700">
                        Medidas de contenção adotadas
                        <textarea
                            required
                            rows={3}
                            value={form.data.containment_measures}
                            onChange={(e) => form.setData('containment_measures', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        />
                    </label>
                    <button
                        type="submit"
                        disabled={form.processing}
                        className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white"
                    >
                        Registrar incidente
                    </button>
                </form>

                <section className="rounded-xl border border-slate-200 bg-white p-6">
                    <h2 className="text-lg font-semibold text-slate-900">Histórico de incidentes</h2>
                    <ul className="mt-4 divide-y divide-slate-100">
                        {incidents.map((inc) => (
                            <li key={inc.id} className="flex items-center justify-between py-3">
                                <div>
                                    <Link
                                        href={`/adm/incidentes/${inc.id}`}
                                        className="font-medium text-slate-900 hover:underline"
                                    >
                                        {inc.title}
                                    </Link>
                                    <p className="text-xs text-slate-600">
                                        {inc.severity} · {inc.status} · Detectado em {inc.detected_at}
                                    </p>
                                </div>
                                {inc.anpd_overdue && (
                                    <span className="rounded-full bg-red-100 px-2.5 py-0.5 text-xs font-medium text-red-800">
                                        Prazo ANPD vencido
                                    </span>
                                )}
                            </li>
                        ))}
                    </ul>
                </section>
            </div>
        </ErpLayout>
    );
}
