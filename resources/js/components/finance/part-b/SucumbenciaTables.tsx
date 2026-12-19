import { Link } from '@inertiajs/react';

import { formatFinanceCents } from '../../../i18n/finance-money';
import { Badge, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../ui';

export type SucumbenciaRow = {
    event_id: number;
    legal_case_id: number;
    case_reference: string;
    event_kind: string;
    stage: string;
    owner_kind: string;
    category_code: string;
    finance_title_id: number | null;
    amount_cents: string;
    member_name: string | null;
};
export type FeeEvent = {
    id: number;
    legal_case_id: number;
    case_reference: string;
    event_kind: string;
    amount_cents: string;
    stage: string;
    recognition_on: string;
    receivable_title_id: number | null;
};

const stageLabel: Record<string, string> = {
    previsao_condicional: 'Previsão condicional',
    a_receber: 'A receber',
    receita_realizada: 'Receita realizada',
    cancelado: 'Cancelado',
};
const ptDate = (value: string) => {
    const [year, month, day] = value.slice(0, 10).split('-');
    return `${day}/${month}/${year}`;
};
const kindLabel = (kind: string) =>
    kind === 'sucumbencia' ? 'Sucumbência' : kind === 'exito' ? 'Êxito' : 'Contratual';
const linkClass = 'ax-focus-ring rounded-control text-primary underline';

function EventRow({ event }: { event: FeeEvent }) {
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left align-top font-medium">
                {event.case_reference}
            </th>
            <TableCell>{kindLabel(event.event_kind)}</TableCell>
            <TableCell>
                <Badge>{stageLabel[event.stage] ?? event.stage}</Badge>
            </TableCell>
            <TableCell className="font-medium tabular-nums">{formatFinanceCents(event.amount_cents)}</TableCell>
            <TableCell className="tabular-nums">{ptDate(event.recognition_on)}</TableCell>
            <TableCell>
                <Link href={`/erp/juridico/cases/${event.legal_case_id}/honorarios`} className={linkClass}>
                    Abrir caso
                </Link>
            </TableCell>
        </TableRow>
    );
}

export function EventsTable({ events }: { events: FeeEvent[] }) {
    return (
        <Table caption="Eventos e etapas de honorários" captionHidden className="min-w-[720px]">
            <TableHead>
                <tr>
                    <TableHeaderCell>Processo</TableHeaderCell>
                    <TableHeaderCell>Natureza</TableHeaderCell>
                    <TableHeaderCell>Etapa</TableHeaderCell>
                    <TableHeaderCell>Valor</TableHeaderCell>
                    <TableHeaderCell>Reconhecido em</TableHeaderCell>
                    <TableHeaderCell>Honorários</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {events.map((event) => (
                    <EventRow key={event.id} event={event} />
                ))}
            </TableBody>
        </Table>
    );
}

function SplitRow({ row }: { row: SucumbenciaRow }) {
    return (
        <TableRow>
            <TableCell>{row.case_reference}</TableCell>
            <TableCell>Sucumbência · evento {row.event_id}</TableCell>
            <TableCell>{row.member_name ?? 'Escritório'}</TableCell>
            <TableCell>
                <Badge>{stageLabel[row.stage] ?? row.stage}</Badge>
            </TableCell>
            <TableCell className="font-medium tabular-nums">{formatFinanceCents(row.amount_cents)}</TableCell>
            <TableCell>
                <Link href={`/erp/juridico/cases/${row.legal_case_id}/honorarios`} className={linkClass}>
                    Abrir Honorários
                </Link>
                {row.finance_title_id && (
                    <span className="ml-2">
                        ·{' '}
                        <Link href="/erp/financeiro/titulos?kind=pagar" className={linkClass}>
                            Título a pagar nº {row.finance_title_id}
                        </Link>
                    </span>
                )}
            </TableCell>
        </TableRow>
    );
}

export function SplitRows({ title, rows }: { title: string; rows: SucumbenciaRow[] }) {
    return (
        <Table caption={title} captionHidden wrapperClassName="mt-4" className="min-w-[720px]">
            <TableHead>
                <tr>
                    <TableHeaderCell>Processo</TableHeaderCell>
                    <TableHeaderCell>Evento</TableHeaderCell>
                    <TableHeaderCell>Advogado</TableHeaderCell>
                    <TableHeaderCell>Situação</TableHeaderCell>
                    <TableHeaderCell>Valor</TableHeaderCell>
                    <TableHeaderCell>Detalhes</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {rows.map((row) => (
                    <SplitRow key={`${row.event_id}-${row.category_code}`} row={row} />
                ))}
            </TableBody>
        </Table>
    );
}
