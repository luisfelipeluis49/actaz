import { Head } from '@inertiajs/react';
import { Notice, PageTitle } from '../../../components/finance/part-b/Notice';
import {
    LinesTable,
    PeriodFilter,
    PeriodTotals,
    SubtotalsTable,
    type TimesheetReport,
} from '../../../components/timesheets/ReportTables';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = {
    firm: { name: string };
    case_id: number;
    report_title: string;
    report: TimesheetReport;
    from: string;
    until: string;
};

export default function Report({ firm, case_id, report_title, report, from, until }: Props) {
    return (
        <ErpLayout firmName={firm.name} title="Relatório de horas" compact>
            <Head title="Relatório de horas" />
            <main className="mx-auto w-full max-w-6xl space-y-5 p-4 sm:p-6 print:p-0">
                <header className="flex flex-wrap items-end justify-between gap-4">
                    <div>
                        <PageTitle>{report_title}</PageTitle>
                    </div>
                    <PeriodFilter caseId={case_id} from={from} until={until} />
                </header>
                {report.warning && (
                    <Notice role="status" tone="warning" className="print:hidden">
                        Atenção: o contrato prevê tarifas diferentes por faixa. O relatório apresenta subtotais por
                        faixa, sem expor a remuneração interna.
                    </Notice>
                )}
                <LinesTable report={report} />
                {report.warning && <SubtotalsTable subtotals={report.subtotals} />}
                <PeriodTotals report={report} />
            </main>
        </ErpLayout>
    );
}
