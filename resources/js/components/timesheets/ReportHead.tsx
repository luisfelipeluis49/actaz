import { router } from '@inertiajs/react';
import { useState } from 'react';

import { shortDate } from '../finance/part-b/dates';
import { inOrder, usePeriod } from '../finance/part-b/forms/usePeriod';
import { Figure, longest } from '../finance/part-b/Figure';
import { money } from '../finance/part-b/money';
import { Button, FilterBar, FilterDate, FilterGroup, Menu, RecordPicker, Stat, useFilters } from '../ui';
import { billingAddress } from './rates';
import { chosenPeriod, type HoursReport, hoursText, REPORT_URL, type ReportPage } from './report';
import { nameOfCase, rememberCases } from './report-case';

/** "de 01/12/2026 a 22/12/2026", or what is left of it with one date. */
function periodText(page: ReportPage): string {
    const { from, until } = chosenPeriod(page);
    if (from && until) return `de ${shortDate(from)} a ${shortDate(until)}`;
    if (from) return `desde ${shortDate(from)}`;
    return until ? `até ${shortDate(until)}` : 'todo o período';
}

function totalsText({ lines, total_hours: hours }: HoursReport): string {
    if (lines.length === 0) return 'Nenhuma hora aprovada';
    return `${hoursText(hours)} em ${lines.length === 1 ? '1 atividade' : `${lines.length} atividades`}`;
}

/** What the report is about. The client gets it on paper, so the firm's name goes along there. */
export function ReportSummary({ page }: { page: ReportPage }) {
    const name = nameOfCase(page.case_id);
    return (
        <>
            <span className="hidden print:block">{page.firm.name}</span>
            {name && <span className="block font-medium text-foreground">{name}</span>}
            <span className="block">{`${totalsText(page.report)}, ${periodText(page)}`}</span>
        </>
    );
}

export function ReportActions({ page }: { page: ReportPage }) {
    const { from, until } = chosenPeriod(page);
    const query = new URLSearchParams({
        case_id: String(page.case_id),
        ...(from && { from }),
        ...(until && { until }),
    });
    return (
        <>
            <Menu
                label="Mais ações"
                trigger={<Button variant="secondary">Mais</Button>}
                items={[
                    { label: 'Exportar CSV', href: `${REPORT_URL}.csv?${query}`, download: true },
                    { label: 'Cobrança do processo', href: billingAddress(page.case_id) },
                ]}
            />
            <Button onClick={() => window.print()}>Imprimir</Button>
        </>
    );
}

/** Another case is another report; the dates narrow down the one on screen. */
export function ReportFilterBar({ page }: { page: ReportPage }) {
    const period = chosenPeriod(page);
    const [asked, setAsked] = useState(String(page.case_id));
    const kept = useFilters(REPORT_URL, period, { fixed: { case_id: String(page.case_id) } });
    const { filters, problem } = usePeriod(kept, inOrder);
    const name = nameOfCase(page.case_id);
    const change = (id: string, label?: string) => {
        setAsked(id);
        if (!id) return;
        if (label) rememberCases([{ id: Number(id), title: label }]);
        const chosen = Object.fromEntries(Object.entries(period).filter(([, date]) => date));
        const options = { preserveState: true, preserveScroll: true, replace: true };
        router.get(REPORT_URL, { ...chosen, case_id: id }, options);
    };
    return (
        <FilterBar
            label="Filtrar relatório"
            filters={filters}
            summary={problem ?? (asked ? undefined : 'Escolha um processo.')}
        >
            <FilterGroup>
                <RecordPicker
                    kind="case"
                    name="case_id"
                    label="Processo"
                    value={asked}
                    onChange={(id, record) => change(id, record?.label)}
                    initial={name ? { id: page.case_id, label: name } : null}
                />
                <FilterDate name="from" label="De" max={filters.values.until || undefined} />
                <FilterDate name="until" label="até" min={filters.values.from || undefined} />
            </FilterGroup>
        </FilterBar>
    );
}

export function ReportTiles({ report }: { report: HoursReport }) {
    const tiles = [
        { label: 'Horas totais', value: hoursText(report.total_hours) },
        { label: 'Faturáveis', value: hoursText(report.billable_hours) },
        { label: 'Não faturáveis', value: hoursText(report.non_billable_hours) },
        { label: 'Valor total', value: money(report.total_amount_cents) },
    ];
    const room = longest(tiles.map(({ value }) => value));
    return (
        <section aria-label="Totais do período" className="grid grid-cols-2 gap-4 lg:grid-cols-4 print:grid-cols-4">
            {tiles.map(({ label, value }) => (
                <Stat key={label} className="@container" label={label} value={<Figure room={room}>{value}</Figure>} />
            ))}
        </section>
    );
}
