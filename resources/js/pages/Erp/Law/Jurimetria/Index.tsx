import { Head } from '@inertiajs/react';

import { JurimetriaEstimate } from '../../../../components/law/tools/jurimetria/JurimetriaEstimate';
import { JurimetriaFilterForm } from '../../../../components/law/tools/jurimetria/JurimetriaFilterForm';
import { DimensionTable, Distribution, TotalsKpis } from '../../../../components/law/tools/jurimetria/JurimetriaStats';
import type {
    Estimate,
    Group,
    JurimetriaFilters,
    OpenCase,
    Summary,
} from '../../../../components/law/tools/jurimetria/types';
import { useJurimetriaForm } from '../../../../components/law/tools/jurimetria/useJurimetriaForm';
import { jurimetriaText as t } from '../../../../i18n/jurimetria';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    filters: JurimetriaFilters;
    members: { id: number; name: string }[];
    client_polos: string[];
    overview: {
        total: Summary | null;
        distribution: { outcome: string; n: number }[];
        dimensions: { key: keyof typeof t.dimensions; groups: Group[] }[];
    };
    open_cases: OpenCase[];
    estimate: { case_id: number; estimate: Estimate | null } | null;
}

function reportHref(filters: JurimetriaFilters): string {
    const reportQuery = new URLSearchParams({ aba: 'exito', de: filters.de, ate: filters.ate });
    if (filters.responsavel !== null) {
        reportQuery.set('responsavel', String(filters.responsavel));
    }
    return `/erp/relatorios?${reportQuery.toString()}`;
}

function SummarySection({ total, filters }: { total: Summary | null; filters: JurimetriaFilters }) {
    return (
        <section aria-labelledby="juri-resumo" className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 id="juri-resumo" className="text-lg font-semibold text-foreground">
                    {t.totals.n}
                </h2>
                <a
                    href={reportHref(filters)}
                    className="ax-focus-ring rounded-control text-sm font-medium text-info-emphasis underline"
                >
                    {t.reportsLink}
                </a>
            </div>
            {total === null ? (
                <p className="rounded-card border border-border bg-surface p-4 text-sm text-foreground-muted">
                    {t.insufficientHistory}
                </p>
            ) : (
                <TotalsKpis total={total} />
            )}
        </section>
    );
}

export default function JurimetriaIndex(props: Props) {
    const { firm, filters, members, client_polos, overview, open_cases, estimate } = props;
    const state = useJurimetriaForm(filters);
    const total = overview.total;
    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />
            <div className="space-y-6">
                <header className="space-y-1">
                    <h1 className="font-serif text-2xl text-foreground">{t.title}</h1>
                    <p className="text-sm text-foreground-muted">{t.intro}</p>
                    <p className="text-sm text-foreground-muted">{t.privacy}</p>
                </header>
                <JurimetriaFilterForm state={state} members={members} clientPolos={client_polos} />
                <SummarySection total={total} filters={filters} />
                {overview.distribution.length > 0 && <Distribution rows={overview.distribution} />}
                {total !== null &&
                    overview.dimensions.map((dimension) => (
                        <DimensionTable
                            key={dimension.key}
                            id={`juri-${dimension.key}`}
                            title={t.dimensions[dimension.key]}
                            groups={dimension.groups}
                        />
                    ))}
                <JurimetriaEstimate state={state} openCases={open_cases} estimate={estimate} />
            </div>
        </ErpLayout>
    );
}
