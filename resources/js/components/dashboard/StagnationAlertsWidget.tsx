import { Link } from '@inertiajs/react';

import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import type { StagnationAlertRow } from '../stagnation/types';
import { stagnationStrings } from '../../i18n/stagnation';

const t = stagnationStrings.widget;

export interface StagnationSummary {
    open_count: number;
    top: StagnationAlertRow[];
}

/** Dashboard widget (#31): the user's open stagnation alerts and the five longest without movement. */
export default function StagnationAlertsWidget({ summary }: { summary: StagnationSummary | null }) {
    if (!summary) {
        return null;
    }

    return (
        <section
            aria-labelledby="dashboard-stagnation-title"
            className="mt-6 max-w-3xl rounded-xl border border-slate-200 bg-white p-6"
        >
            <div className="flex items-baseline justify-between gap-4">
                <h2 id="dashboard-stagnation-title" className="text-base font-semibold text-slate-900">
                    {t.title}
                </h2>
                <Link
                    href="/erp/juridico/processos-parados"
                    className="text-sm text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                >
                    {t.seeAll}
                </Link>
            </div>
            <p className="mt-1 text-sm text-slate-600">
                {summary.open_count === 0 ? t.empty : t.count(summary.open_count)}
            </p>
            {summary.top.length > 0 && (
                <ul className="mt-4 divide-y divide-slate-200">
                    {summary.top.map((alert) => (
                        <li key={alert.id} className="flex items-center justify-between gap-4 py-2 text-sm">
                            <span className="min-w-0">
                                <Link
                                    href={`/erp/juridico/cases/${alert.legal_case_id}`}
                                    className="block truncate text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                >
                                    {alert.case_title}
                                </Link>
                                {alert.kind !== 'threshold' && (
                                    <span className="block truncate text-xs text-slate-500">
                                        {stagnationStrings.kinds[alert.kind] ?? alert.kind}
                                    </span>
                                )}
                            </span>
                            <span className="shrink-0 text-slate-600">
                                <span className="font-semibold text-amber-800">
                                    {stagnationStrings.daysValue(alert.days_without_movement)}
                                </span>{' '}
                                · {formatPlainDateBR(alert.last_movement_on)}
                            </span>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
