import { Head, Link } from '@inertiajs/react';
import { useEffect } from 'react';

import { ClockIcon } from '../../../components/finance/part-b/icons';
import { HOURS_URL } from '../../../components/timesheets/hours';
import { HoursNav } from '../../../components/timesheets/HoursNav';
import type { ReportPage } from '../../../components/timesheets/report';
import { rememberReport } from '../../../components/timesheets/report-case';
import { ReportActions, ReportFilterBar, ReportSummary, ReportTiles } from '../../../components/timesheets/ReportHead';
import { LinesTable, SubtotalsTable } from '../../../components/timesheets/ReportTables';
import { buttonClasses, EmptyState, Notice, Section } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

const NO_CASES: [] = [];

function NoLines() {
    return (
        <EmptyState
            icon={<ClockIcon />}
            title="Nenhuma hora aprovada neste período"
            action={
                <Link href={`${HOURS_URL}/aprovacoes`} className={buttonClasses('secondary')}>
                    Ver aprovações
                </Link>
            }
        >
            O relatório reúne as horas aprovadas e as já faturadas.
        </EmptyState>
    );
}

function Lines({ report }: Pick<ReportPage, 'report'>) {
    return (
        <>
            <ReportTiles report={report} />
            {report.warning && (
                <Notice role="status" tone="warning" className="print:hidden">
                    O contrato prevê tarifas diferentes por faixa. O relatório apresenta subtotais por faixa, sem expor
                    a remuneração interna.
                </Notice>
            )}
            <LinesTable report={report} />
            {report.warning && (
                <Section variant="plain" title="Subtotais por faixa">
                    <SubtotalsTable subtotals={report.subtotals} />
                </Section>
            )}
            {!report.masked && (
                <p className="text-xs text-foreground-muted print:hidden">
                    Impresso, o relatório mostra a faixa de quem trabalhou, sem o nome.
                </p>
            )}
        </>
    );
}

export default function TimesheetsReport(page: ReportPage) {
    const { firm, case_id: caseId, report_title: title, report } = page;
    useEffect(() => rememberReport(caseId), [caseId]);
    return (
        <ErpLayout
            firmName={firm.name}
            title={title}
            description={<ReportSummary page={page} />}
            actions={<ReportActions page={page} />}
        >
            <Head title={`${title} · ActaZ`} />
            <div className="space-y-6">
                <HoursNav current="report" cases={NO_CASES} caseId={caseId} />
                <ReportFilterBar page={page} />
                {report.lines.length === 0 ? <NoLines /> : <Lines report={report} />}
            </div>
        </ErpLayout>
    );
}
