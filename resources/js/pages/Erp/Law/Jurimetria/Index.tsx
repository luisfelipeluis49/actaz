import { Head } from '@inertiajs/react';

import { AskAssistant } from '../../../../components/assistant/AskAssistant';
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
import { EmptyState, Section, SectionLink } from '../../../../components/ui';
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

/** Static text only: nothing about the cases on screen ever leaves with it. */
const EXPLAIN =
    'Explique como interpretar as métricas de jurimetria (taxa de êxito, intervalo de confiança e taxa de acordo) e quais são as suas limitações.';

function SummarySection({ total, filters }: { total: Summary | null; filters: JurimetriaFilters }) {
    return (
        <Section
            variant="plain"
            title={t.totals.n}
            actions={<SectionLink href={reportHref(filters)}>{t.reportsLink}</SectionLink>}
        >
            {total === null ? <EmptyState title={t.insufficientHistory} /> : <TotalsKpis total={total} />}
        </Section>
    );
}

function Intro() {
    return (
        <>
            <p>{t.intro}</p>
            <p className="mt-1">{t.privacy}</p>
        </>
    );
}

export default function JurimetriaIndex(props: Props) {
    const { firm, filters, members, client_polos, overview, open_cases, estimate } = props;
    const state = useJurimetriaForm(filters);
    const total = overview.total;
    return (
        <ErpLayout
            firmName={firm.name}
            title={t.title}
            description={<Intro />}
            actions={
                <AskAssistant prompt={EXPLAIN} context={null} size="md">
                    Explicar métricas
                </AskAssistant>
            }
        >
            <Head title={`${t.title} — ActaZ`} />
            <div className="space-y-6">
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
