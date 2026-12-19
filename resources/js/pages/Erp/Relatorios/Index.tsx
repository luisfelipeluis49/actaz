import { Head, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { tabLabel, type Report } from '../../../components/erp/relatorios/format';
import { REPORTS_PATH, ReportFilterForm, ReportTabs } from '../../../components/erp/relatorios/ReportFilters';
import { MetricsGrid, ReportTable } from '../../../components/erp/relatorios/ReportResults';
import type { ScheduledReport, ScheduleOutboxFailure } from '../../../components/erp/relatorios/schedule-format';
import {
    hasScheduleContent,
    ScheduledReportsSection,
} from '../../../components/erp/relatorios/ScheduledReportsSection';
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
    can_manage_schedules?: boolean;
    scheduled_reports?: ScheduledReport[];
    schedule_outbox_failures?: ScheduleOutboxFailure[];
}

/** Flash message from the session (`status`), announced politely. */
function StatusBanner() {
    const { status } = usePage<{ status?: string | null }>().props;
    if (!status) return null;
    return (
        <p
            role="status"
            className="rounded-card border border-success bg-success-subtle px-4 py-3 text-sm font-medium text-success-emphasis"
        >
            {status}
        </p>
    );
}

function Schedules(props: Props) {
    const auth = usePage<{ auth?: { permissions?: string[] } }>().props.auth;
    const canManage = props.can_manage_schedules ?? false;
    const schedules = props.scheduled_reports ?? [];
    const failures = props.schedule_outbox_failures ?? [];
    if (!hasScheduleContent(canManage, schedules, failures)) return null;
    return (
        <ScheduledReportsSection
            canManage={canManage}
            schedules={schedules}
            failures={failures}
            tabs={props.tabs}
            members={props.members}
            permissions={auth?.permissions ?? []}
        />
    );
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

export default function RelatoriosIndex(props: Props) {
    const { firm, tabs, tab, filters, members, report } = props;
    const { form, fieldErrors, submit } = useReportFilters(filters, tab);
    const usesResponsible = tab === 'kpis' || tab === 'tarefas' || tab === 'exito';
    const suffix = filterSuffix(filters, usesResponsible);

    return (
        <ErpLayout firmName={firm.name} title={reportsText.title}>
            <Head title={reportsText.title} />
            <div className="space-y-6">
                <StatusBanner />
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
                <Schedules {...props} />
            </div>
        </ErpLayout>
    );
}
