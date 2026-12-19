import { Link } from '@inertiajs/react';

import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import type { StagnationAlertRow } from '../stagnation/types';
import { stagnationStrings } from '../../i18n/stagnation';
import { Card, CardTitle, cn } from '../ui';
import { dashboardLink } from './styles';

const t = stagnationStrings.widget;

export interface StagnationSummary {
    open_count: number;
    top: StagnationAlertRow[];
}

function AlertRow({ alert }: { alert: StagnationAlertRow }) {
    return (
        <li className="flex items-center justify-between gap-4 py-2 text-sm">
            <span className="min-w-0">
                <Link
                    href={`/erp/juridico/cases/${alert.legal_case_id}`}
                    className={cn(dashboardLink, 'block truncate')}
                >
                    {alert.case_title}
                </Link>
                {alert.kind !== 'threshold' && (
                    <span className="block truncate text-xs text-foreground-muted">
                        {stagnationStrings.kinds[alert.kind] ?? alert.kind}
                    </span>
                )}
            </span>
            <span className="shrink-0 text-foreground-muted tabular-nums">
                <span className="font-semibold text-warning">
                    {stagnationStrings.daysValue(alert.days_without_movement)}
                </span>{' '}
                · {formatPlainDateBR(alert.last_movement_on)}
            </span>
        </li>
    );
}

/** Dashboard widget (#31): the user's open stagnation alerts and the five longest without movement. A list: solid. */
export default function StagnationAlertsWidget({ summary }: { summary: StagnationSummary | null }) {
    if (!summary) {
        return null;
    }

    return (
        <Card as="section" aria-labelledby="dashboard-stagnation-title" className="mt-6 max-w-3xl p-6">
            <div className="flex items-baseline justify-between gap-4">
                <CardTitle as="h2" id="dashboard-stagnation-title">
                    {t.title}
                </CardTitle>
                <Link href="/erp/juridico/processos-parados" className={cn(dashboardLink, 'text-sm')}>
                    {t.seeAll}
                </Link>
            </div>
            <p className="mt-1 text-sm text-foreground-muted">
                {summary.open_count === 0 ? t.empty : t.count(summary.open_count)}
            </p>
            {summary.top.length > 0 && (
                <ul className="mt-4 divide-y divide-border">
                    {summary.top.map((alert) => (
                        <AlertRow key={alert.id} alert={alert} />
                    ))}
                </ul>
            )}
        </Card>
    );
}
