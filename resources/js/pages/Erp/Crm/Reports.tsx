import { Head, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { type ReportFilterData, ReportFilters } from '../../../components/crm/ReportFilters';
import { conversion, type CrmReport, ReportTables } from '../../../components/crm/ReportTables';
import { EmptyState, Section, Stat } from '../../../components/ui';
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
        <Section title={reportText.totals} variant="plain">
            <div className="grid grid-cols-2 gap-4 md:grid-cols-5">
                {items.map(([label, value]) => (
                    <Stat key={label} label={label} value={value} />
                ))}
            </div>
        </Section>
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
        <ErpLayout
            firmName={firm.name}
            title={reportText.title}
            description={
                <>
                    <p>{reportText.intro}</p>
                    <p>{reportText.adminOnly}</p>
                </>
            }
        >
            <Head title={reportText.title} />
            <div className="space-y-6">
                <ReportFilters form={form} errors={fieldErrors} onSubmit={submit} />
                <Totals totals={report.totals} />
                {report.totals.created === 0 ? (
                    <EmptyState>{reportText.empty}</EmptyState>
                ) : (
                    <ReportTables report={report} />
                )}
            </div>
        </ErpLayout>
    );
}
