import { Head, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { type ReportFilterData, ReportFilters } from '../../../components/crm/ReportFilters';
import { conversion, type CrmReport, ReportTables } from '../../../components/crm/ReportTables';
import { Card } from '../../../components/ui';
import { reportText } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

const PATH = '/erp/crm/relatorios';

interface Props {
    firm: { name: string };
    filters: { de: string; ate: string; area: string | null; canal: string | null };
    report: CrmReport;
}

function Totals({ totals }: { totals: CrmReport['totals'] }) {
    const items = [
        [reportText.created, totals.created],
        [reportText.won, totals.won],
        [reportText.lost, totals.lost],
        [reportText.open, totals.open],
        [reportText.conversion, conversion(totals.conversion_bp)],
    ] as const;
    return (
        <section aria-labelledby="report-totals-heading" className="space-y-2">
            <h2 id="report-totals-heading" className="font-serif text-2xl leading-tight text-foreground">
                {reportText.totals}
            </h2>
            <dl className="grid grid-cols-2 gap-3 md:grid-cols-5">
                {items.map(([label, value]) => (
                    <Card key={label} className="p-3">
                        <dt className="text-sm text-foreground-muted">{label}</dt>
                        <dd className="font-serif text-3xl text-foreground tabular-nums">{value}</dd>
                    </Card>
                ))}
            </dl>
        </section>
    );
}

export default function Reports({ firm, filters, report }: Props) {
    const errors = usePage().props.errors as Record<string, string> | undefined;
    const form = useForm<ReportFilterData>({
        de: filters.de,
        ate: filters.ate,
        area: filters.area ?? '',
        canal: filters.canal ?? '',
    });
    const fieldErrors = { ...errors, ...form.errors } as Record<string, string | undefined>;

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.get(PATH, { preserveScroll: true, preserveState: true });
    }

    return (
        <ErpLayout firmName={firm.name} title={reportText.title}>
            <Head title={reportText.title} />
            <div className="space-y-6">
                <div className="space-y-1">
                    <p className="text-sm text-foreground-muted">{reportText.intro}</p>
                    <p className="text-sm text-foreground-muted">{reportText.adminOnly}</p>
                </div>
                <ReportFilters form={form} errors={fieldErrors} onSubmit={submit} />
                <Totals totals={report.totals} />
                {report.totals.created === 0 ? (
                    <p className="rounded-card border border-dashed border-border-strong bg-surface p-6 text-sm text-foreground-muted">
                        {reportText.empty}
                    </p>
                ) : (
                    <ReportTables report={report} />
                )}
            </div>
        </ErpLayout>
    );
}
