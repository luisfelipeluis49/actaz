import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { buttonClass, controlClass } from '../../../../components/agenda/ui';
import type { MonitorView } from '../../../../components/law/CaseMovements';
import { processMonitoringPtBR as t } from '../../../../i18n/process-monitoring';
import ErpLayout from '../../../../layouts/ErpLayout';

interface MonitorRow extends MonitorView {
    case_label: string;
}

interface Props {
    firm: { id: number; name: string };
    monitors: MonitorRow[];
    candidates: { id: number; label: string }[];
    configured: boolean;
}

export default function MonitoramentoIndex({ firm, monitors, candidates, configured }: Props) {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const toast = typeof status === 'string' ? status : null;
    const form = useForm({ legal_case_id: '' });

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/monitoramento', { preserveScroll: true, onSuccess: () => form.reset() });
    };

    const disable = (monitor: MonitorRow) => {
        if (!window.confirm(t.list.confirmDisable)) {
            return;
        }
        router.post(
            `/erp/juridico/monitoramento/${monitor.id}/desativar`,
            { revision: String(monitor.revision) },
            { preserveScroll: true },
        );
    };

    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}
            {errors && Object.keys(errors).length > 0 && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-800"
                >
                    {Object.values(errors).join(' ')}
                </div>
            )}

            <p className="mb-4 max-w-3xl text-sm text-slate-600">{t.intro}</p>
            {!configured && (
                <p className="mb-4 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-900">
                    {t.notConfigured}
                </p>
            )}

            {configured && (
                <section
                    aria-labelledby="monitor-enable-title"
                    className="mb-6 rounded-xl border border-slate-200 bg-white p-4"
                >
                    <h2 id="monitor-enable-title" className="mb-3 text-base font-semibold text-slate-900">
                        {t.enable.title}
                    </h2>
                    {candidates.length === 0 ? (
                        <p className="text-sm text-slate-600">{t.enable.none}</p>
                    ) : (
                        <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
                            <div className="min-w-64 flex-1">
                                <label htmlFor="monitor-case" className="mb-1 block text-sm font-medium text-slate-700">
                                    {t.enable.case}
                                </label>
                                <select
                                    id="monitor-case"
                                    className={controlClass}
                                    value={form.data.legal_case_id}
                                    onChange={(event) => form.setData('legal_case_id', event.target.value)}
                                    aria-invalid={form.errors.legal_case_id ? true : undefined}
                                    required
                                >
                                    <option value="">{t.enable.choose}</option>
                                    {candidates.map((option) => (
                                        <option key={option.id} value={option.id}>
                                            {option.label}
                                        </option>
                                    ))}
                                </select>
                                {form.errors.legal_case_id && (
                                    <p className="mt-1 text-sm text-red-700">{form.errors.legal_case_id}</p>
                                )}
                            </div>
                            <button type="submit" className={buttonClass.primary} disabled={form.processing}>
                                {t.enable.submit}
                            </button>
                        </form>
                    )}
                </section>
            )}

            <section aria-labelledby="monitor-list-title" className="rounded-xl border border-slate-200 bg-white">
                <h2 id="monitor-list-title" className="border-b border-slate-200 px-4 py-3 text-base font-semibold">
                    {t.list.title}
                </h2>
                {monitors.length === 0 ? (
                    <p className="px-4 py-6 text-sm text-slate-600">{t.list.empty}</p>
                ) : (
                    <ul className="divide-y divide-slate-100">
                        {monitors.map((monitor) => (
                            <li key={monitor.id} className="flex flex-wrap items-start justify-between gap-3 px-4 py-3">
                                <div className="min-w-0 flex-1">
                                    <div className="flex flex-wrap items-center gap-2">
                                        <span className="font-medium text-slate-900">{monitor.case_label}</span>
                                        <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs text-slate-700">
                                            {monitor.active ? t.list.active : t.list.inactive}
                                        </span>
                                        {monitor.new_count > 0 && (
                                            <span className="rounded-full bg-indigo-100 px-2 py-0.5 text-xs text-indigo-800">
                                                {t.list.newMovements}: {monitor.new_count}
                                            </span>
                                        )}
                                    </div>
                                    <div className="mt-1 text-xs text-slate-500">
                                        {t.list.court} {monitor.tribunal} · {t.list.lastChecked}:{' '}
                                        {monitor.last_checked_at ?? t.list.never}
                                    </div>
                                    {monitor.last_error && (
                                        <p role="alert" className="mt-1 text-xs text-rose-700">
                                            {monitor.last_error}
                                            {monitor.consecutive_failures > 1 &&
                                                ` (${monitor.consecutive_failures} ${t.list.failures})`}
                                        </p>
                                    )}
                                </div>
                                <div className="flex gap-2">
                                    <Link
                                        href={`/erp/juridico/cases/${monitor.legal_case_id}#andamentos`}
                                        className={buttonClass.secondary}
                                    >
                                        {t.list.open}
                                    </Link>
                                    {monitor.active && (
                                        <button
                                            type="button"
                                            className={buttonClass.danger}
                                            onClick={() => disable(monitor)}
                                        >
                                            {t.list.disable}
                                        </button>
                                    )}
                                </div>
                            </li>
                        ))}
                    </ul>
                )}
                <p className="border-t border-slate-100 px-4 py-2 text-xs text-slate-500">{t.list.hidden}</p>
            </section>
        </ErpLayout>
    );
}
