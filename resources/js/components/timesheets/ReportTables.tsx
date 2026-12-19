import { Form } from '@inertiajs/react';

import { formatIsoDateBR } from '../../i18n/cases';
import { formatMoneyCents } from '../../i18n/money';
import {
    Button,
    buttonClasses,
    Card,
    CardTitle,
    FormField,
    Input,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../ui';
import { tallControl } from './EntryForms';

export type ReportLine = {
    date: string;
    description: string;
    minutes: number;
    billable: boolean;
    hours: string;
    band: string;
    member_name: string | null;
    rate_cents: string | null;
    amount_cents: string | null;
};
export type Subtotal = { band: string; hours: string; rate_cents: string; amount_cents: string };
export type TimesheetReport = {
    lines: ReportLine[];
    subtotals: Subtotal[];
    total_minutes: number;
    total_hours: string;
    billable_hours: string;
    non_billable_hours: string;
    total_amount_cents: string;
    masked: boolean;
    warning: boolean;
};

const money = (cents: string | null) => (cents ? formatMoneyCents(cents) : '—');

export function PeriodFilter({ caseId, from, until }: { caseId: number; from: string; until: string }) {
    return (
        <Form
            action="/erp/horas/relatorio"
            method="get"
            aria-label="Filtrar período do relatório"
            className="flex flex-wrap items-end gap-3 print:hidden"
        >
            <input type="hidden" name="case_id" value={caseId} />
            <FormField label="De">
                <Input className={tallControl} type="date" name="from" defaultValue={from} />
            </FormField>
            <FormField label="Até">
                <Input className={tallControl} type="date" name="until" defaultValue={until} />
            </FormField>
            <Button type="submit" size="lg">
                Filtrar
            </Button>
            <a
                className={buttonClasses('secondary', 'lg')}
                href={`/erp/horas/relatorio.csv?case_id=${caseId}&from=${from}&until=${until}`}
            >
                Baixar CSV
            </a>
            <Button variant="secondary" size="lg" onClick={() => window.print()}>
                Imprimir
            </Button>
        </Form>
    );
}

function LineRow({ line, masked }: { line: ReportLine; masked: boolean }) {
    return (
        <TableRow>
            <TableCell className="tabular-nums">{formatIsoDateBR(line.date)}</TableCell>
            <TableCell>{line.description}</TableCell>
            <TableCell>{line.billable ? 'Faturável' : 'Não faturável'}</TableCell>
            {!masked && (
                <>
                    <TableCell>{line.band}</TableCell>
                    <TableCell className="print:hidden">{line.member_name}</TableCell>
                    <TableCell className="tabular-nums">{money(line.rate_cents)}</TableCell>
                    <TableCell className="tabular-nums">{money(line.amount_cents)}</TableCell>
                </>
            )}
            <TableCell className="tabular-nums">{line.hours}</TableCell>
        </TableRow>
    );
}

export function LinesTable({ report }: { report: TimesheetReport }) {
    return (
        <Table caption="Atividades realizadas no período" captionHidden className="min-w-[700px]">
            <TableHead>
                <tr>
                    <TableHeaderCell>Data</TableHeaderCell>
                    <TableHeaderCell>Atividade</TableHeaderCell>
                    <TableHeaderCell>Tipo de hora</TableHeaderCell>
                    {!report.masked && (
                        <>
                            <TableHeaderCell>Faixa</TableHeaderCell>
                            <TableHeaderCell className="print:hidden">Integrante</TableHeaderCell>
                            <TableHeaderCell>Tarifa/hora</TableHeaderCell>
                            <TableHeaderCell>Valor</TableHeaderCell>
                        </>
                    )}
                    <TableHeaderCell>Horas</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {report.lines.map((line, index) => (
                    <LineRow key={`${line.date}-${index}`} line={line} masked={report.masked} />
                ))}
            </TableBody>
        </Table>
    );
}

export function SubtotalsTable({ subtotals }: { subtotals: Subtotal[] }) {
    return (
        <Table caption="Subtotais por faixa" className="min-w-[500px]">
            <TableHead>
                <tr>
                    <TableHeaderCell>Faixa</TableHeaderCell>
                    <TableHeaderCell>Horas</TableHeaderCell>
                    <TableHeaderCell>Tarifa contratada</TableHeaderCell>
                    <TableHeaderCell>Subtotal</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {subtotals.map((item) => (
                    <TableRow key={item.band}>
                        <TableCell>{item.band}</TableCell>
                        <TableCell className="tabular-nums">{item.hours}</TableCell>
                        <TableCell className="tabular-nums">{formatMoneyCents(item.rate_cents)}</TableCell>
                        <TableCell className="tabular-nums">{formatMoneyCents(item.amount_cents)}</TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

function Total({ label, value }: { label: string; value: string }) {
    return (
        <div>
            <dt className="text-sm text-foreground-muted">{label}</dt>
            <dd className="font-serif text-2xl text-foreground tabular-nums">{value}</dd>
        </div>
    );
}

export function PeriodTotals({ report }: { report: TimesheetReport }) {
    return (
        <Card as="section" className="p-5">
            <CardTitle as="h2">Totais do período</CardTitle>
            <dl className="mt-3 grid gap-3 sm:grid-cols-2">
                <Total label="Horas totais" value={report.total_hours} />
                <Total label="Horas faturáveis" value={report.billable_hours} />
                <Total label="Horas não faturáveis" value={report.non_billable_hours} />
                <Total label="Valor total" value={formatMoneyCents(report.total_amount_cents)} />
            </dl>
        </Card>
    );
}
