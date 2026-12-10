import { Link, router, usePage } from '@inertiajs/react';

import { buttonClass } from '../agenda/ui';
import { movementStatusLabel, processMonitoringPtBR as t } from '../../i18n/process-monitoring';

export interface MovementView {
    id: number;
    occurred_at: string;
    code: string | null;
    description: string;
    status: string;
    revision: number;
}

export interface MonitorView {
    id: number;
    legal_case_id: number;
    tribunal: string;
    provider: string;
    active: boolean;
    last_checked_at: string | null;
    last_error: string | null;
    consecutive_failures: number;
    revision: number;
    new_count: number;
}

/** The `process_monitoring` prop built by `law::process_monitoring::dossier_section` (#70). */
export interface ProcessMonitoringSection {
    configured: boolean;
    monitor: MonitorView | null;
    movements: MovementView[];
    can_handle: boolean;
    can_manage: boolean;
}

/**
 * Court movements on the case dossier (#70, ADR 0073). Reads the `process_monitoring` page prop itself, so
 * `Cases/Show.tsx` only needs one import and one render line. The page has no tabs; this is its "Andamentos" section.
 */
export default function CaseMovements({ caseId }: { caseId: number }) {
    const section = usePage<{ process_monitoring?: ProcessMonitoringSection }>().props.process_monitoring;
    if (!section) {
        return null;
    }
    const { monitor, movements, can_handle, can_manage, configured } = section;

    const act = (movement: MovementView, action: 'leitura' | 'triagem') => {
        router.post(
            `/erp/juridico/cases/${caseId}/andamentos/${movement.id}/${action}`,
            { revision: String(movement.revision) },
            { preserveScroll: true },
        );
    };

    return (
        <section
            id={t.section.anchor}
            aria-labelledby="case-movements-title"
            className="rounded-xl border border-slate-200 bg-white p-6"
        >
            <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
                <h2 id="case-movements-title" className="text-base font-semibold text-slate-900">
                    {t.section.title}
                    {monitor && monitor.new_count > 0 && (
                        <span className="ml-2 rounded-full bg-indigo-100 px-2 py-0.5 text-xs font-medium text-indigo-800">
                            {monitor.new_count} {monitor.new_count === 1 ? 'nova' : 'novas'}
                        </span>
                    )}
                </h2>
                {can_manage && (
                    <Link href="/erp/juridico/monitoramento" className={buttonClass.secondary}>
                        {t.section.manage}
                    </Link>
                )}
            </div>

            {!configured && <p className="text-sm text-amber-900">{t.section.notConfigured}</p>}
            {configured && !monitor && <p className="text-sm text-slate-600">{t.section.notEnabled}</p>}

            {monitor && (
                <div className="mb-4 space-y-1 text-xs text-slate-500">
                    <p>
                        {t.section.lastChecked}: {monitor.last_checked_at ?? t.list.never}
                        {!monitor.active && ` · ${t.section.inactive}`}
                    </p>
                    {monitor.last_error && (
                        <p role="alert" className="text-rose-700">
                            {monitor.last_error}
                        </p>
                    )}
                </div>
            )}

            {monitor && movements.length === 0 && <p className="text-sm text-slate-600">{t.section.empty}</p>}

            {movements.length > 0 && (
                <>
                    <ul className="divide-y divide-slate-100">
                        {movements.map((movement) => (
                            <li key={movement.id} className="py-3">
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <span className="text-sm font-medium text-slate-900">
                                        {movement.occurred_at}
                                        {movement.code && (
                                            <span className="ml-2 font-normal text-slate-500">{movement.code}</span>
                                        )}
                                    </span>
                                    <span
                                        className={`rounded-full px-2 py-0.5 text-xs ${
                                            movement.status === 'nova'
                                                ? 'bg-indigo-100 text-indigo-800'
                                                : 'bg-slate-100 text-slate-700'
                                        }`}
                                    >
                                        {movementStatusLabel(movement.status)}
                                    </span>
                                </div>
                                <p className="mt-1 whitespace-pre-line text-sm text-slate-700">
                                    {movement.description}
                                </p>
                                {can_handle && movement.status !== 'triada' && (
                                    <div className="mt-2 flex flex-wrap items-center gap-2">
                                        {movement.status === 'nova' && (
                                            <button
                                                type="button"
                                                className={buttonClass.small}
                                                onClick={() => act(movement, 'leitura')}
                                            >
                                                {t.section.markRead}
                                            </button>
                                        )}
                                        <button
                                            type="button"
                                            className={buttonClass.small}
                                            onClick={() => act(movement, 'triagem')}
                                        >
                                            {t.section.triage}
                                        </button>
                                        <Link href="/erp/juridico/prazos/novo" className={buttonClass.small}>
                                            {t.section.registerDeadline}
                                        </Link>
                                    </div>
                                )}
                            </li>
                        ))}
                    </ul>
                    <p className="mt-3 text-xs text-slate-500">
                        {t.section.triageHint} {t.section.baseline}
                    </p>
                </>
            )}
        </section>
    );
}
