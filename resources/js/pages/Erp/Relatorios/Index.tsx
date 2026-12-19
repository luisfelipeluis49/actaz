import { Head, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { tabLabel, type Report } from '../../../components/erp/relatorios/format';
import { REPORTS_PATH, ReportFilterForm, ReportTabs } from '../../../components/erp/relatorios/ReportFilters';
import { MetricsGrid, ReportTable } from '../../../components/erp/relatorios/ReportResults';
import { buttonClasses } from '../../../components/ui';
import { reportsText } from '../../../i18n/relatorios';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    tabs: string[];
    tab: string;
    filters: { de: string; ate: string; responsavel: number | null };
    members: { id: number; name: string }[];
    report: Report;
}

/** Query string shared by the tab links and the CSV export. */
function filterSuffix(filters: Props['filters'], usesResponsible: boolean): string {
    const query = new URLSearchParams({ de: filters.de, ate: filters.ate });
    if (usesResponsible && filters.responsavel !== null) {
        query.set('responsavel', String(filters.responsavel));
    }
    return query.toString();
}

function useReportFilters(filters: Props['filters'], tab: string) {
    const errors = usePage().props.errors as Record<string, string> | undefined;
    const form = useForm({
        de: filters.de,
        ate: filters.ate,
        responsavel: filters.responsavel === null ? '' : String(filters.responsavel),
    });
    const fieldErrors = { ...errors, ...form.errors } as Record<string, string | undefined>;

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.get(`${REPORTS_PATH}?aba=${encodeURIComponent(tab)}`, {
            preserveScroll: true,
            preserveState: true,
        });
    }

    return { form, fieldErrors, submit };
}

function ReportSection({ report, tab, suffix }: { report: Report; tab: string; suffix: string }) {
    return (
        <section aria-labelledby="relatorio-resumo" className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 id="relatorio-resumo" className="font-serif text-xl leading-tight text-foreground">
                    {tabLabel(tab)}
                </h2>
                <a href={`${REPORTS_PATH}/${tab}/csv?${suffix}`} className={buttonClasses('secondary', 'sm')}>
                    {reportsText.exportCsv}
                </a>
            </div>
            {tab === 'exito' && <p className="text-sm text-foreground-muted">{reportsText.successNote}</p>}
            <MetricsGrid metrics={report.metrics} />
            <ReportTable report={report} tab={tab} />
        </section>
    );
}

export default function RelatoriosIndex({ firm, tabs, tab, filters, members, report }: Props) {
    const { form, fieldErrors, submit } = useReportFilters(filters, tab);
    const usesResponsible = tab === 'kpis' || tab === 'tarefas' || tab === 'exito';
    const suffix = filterSuffix(filters, usesResponsible);

    return (
        <ErpLayout firmName={firm.name} title={reportsText.title}>
            <Head title={reportsText.title} />
            <div className="space-y-6">
                <header className="space-y-1">
                    <h1 className="font-serif text-2xl leading-tight text-foreground">{reportsText.title}</h1>
                    <p className="text-sm text-foreground-muted">{reportsText.intro}</p>
                </header>
                <ReportTabs tabs={tabs} tab={tab} suffix={suffix} />
                <ReportFilterForm
                    data={form.data}
                    setData={form.setData}
                    errors={fieldErrors}
                    usesResponsible={usesResponsible}
                    members={members}
                    onSubmit={submit}
                />
                <ReportSection report={report} tab={tab} suffix={suffix} />
            </div>
        </ErpLayout>
    );
}
