import { Link } from '@inertiajs/react';

import { cn } from '../ui';
import type { PublicationOpsProp } from './PublicationOpsWidget';
import type { StagnationSummary } from './StagnationAlertsWidget';

interface Kpi {
    key: string;
    label: string;
    value: number;
    hint: string;
    href: string;
    /** The tile needs attention when the value is above zero. */
    alert: boolean;
}

export function buildKpis(stagnation: StagnationSummary | null, ops: PublicationOpsProp | null): Kpi[] {
    const kpis: Kpi[] = [];
    if (ops) {
        kpis.push({
            key: 'reviews',
            label: 'Prazos para revisar',
            value: ops.my_pending_reviews,
            hint: 'Publicação de origem alterada ou cancelada',
            href: '/erp/juridico/prazos',
            alert: ops.my_pending_reviews > 0,
        });
        kpis.push({
            key: 'tribunals',
            label: 'Tribunais sem lote no DJEN',
            value: ops.stale_tribunals.length,
            hint: 'Intimações podem estar faltando',
            href: '/erp/juridico/publicacoes',
            alert: ops.stale_tribunals.length > 0,
        });
    }
    if (stagnation) {
        kpis.push({
            key: 'stagnation',
            label: 'Processos parados',
            value: stagnation.open_count,
            hint: 'Sem movimentação além do limite',
            href: '/erp/juridico/processos-parados',
            alert: stagnation.open_count > 0,
        });
    }
    return kpis;
}

function KpiTile({ kpi }: { kpi: Kpi }) {
    return (
        <li>
            <Link
                href={kpi.href}
                className="ax-focus-ring block h-full rounded-card border border-border bg-surface p-4 shadow-elev-1 hover:border-border-strong"
            >
                <span className="block text-sm text-foreground-muted">{kpi.label}</span>
                <span
                    className={cn(
                        'mt-1 block text-4xl font-semibold tabular-nums',
                        kpi.alert ? 'text-danger-emphasis' : 'text-foreground',
                    )}
                >
                    {kpi.value}
                </span>
                <span className="mt-1 block text-xs text-foreground-muted">{kpi.hint}</span>
            </Link>
        </li>
    );
}

/** Headline numbers the page already receives; each tile links to the screen that explains it. */
export default function KpiTiles({ kpis }: { kpis: Kpi[] }) {
    if (kpis.length === 0) {
        return null;
    }

    return (
        <section aria-labelledby="dashboard-kpis-title" className="mb-6">
            <h2 id="dashboard-kpis-title" className="sr-only">
                Indicadores
            </h2>
            <ul className="grid grid-cols-1 gap-4 min-[480px]:grid-cols-2 xl:grid-cols-4">
                {kpis.map((kpi) => (
                    <KpiTile key={kpi.key} kpi={kpi} />
                ))}
            </ul>
        </section>
    );
}
