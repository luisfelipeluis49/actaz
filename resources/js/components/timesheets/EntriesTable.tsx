import { Form } from '@inertiajs/react';

import { formatIsoDateBR } from '../../i18n/cases';
import { formatMoneyCents } from '../../i18n/money';
import { timeEntryStatusLabels } from '../../i18n/timesheets';
import {
    Badge,
    Button,
    Card,
    CardTitle,
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../ui';
import { EditEntryForm, formatMinutes, type TimeEntry } from './EntryForms';

const editable = (status: string) => ['rascunho', 'enviado'].includes(status);

function EntryActions({ entry }: { entry: TimeEntry }) {
    return (
        <TableCell className="space-y-2">
            {editable(entry.status) && <EditEntryForm entry={entry} />}
            {entry.status === 'rascunho' && (
                <Form
                    action={`/erp/horas/${entry.id}/enviar`}
                    method="post"
                    aria-label={`Enviar atividade ${entry.id} para aprovação`}
                >
                    <Button type="submit" variant="ghost" size="lg" className="px-2 text-primary underline">
                        Enviar
                    </Button>
                </Form>
            )}
            {editable(entry.status) && (
                <Form action={`/erp/horas/${entry.id}`} method="delete" aria-label={`Excluir atividade ${entry.id}`}>
                    <Button type="submit" variant="ghost" size="lg" className="px-2 text-danger underline">
                        Excluir
                    </Button>
                </Form>
            )}
        </TableCell>
    );
}

function EntryRow({ entry, isAdmin }: { entry: TimeEntry; isAdmin: boolean }) {
    return (
        <TableRow>
            <TableCell className="tabular-nums">{formatIsoDateBR(entry.worked_on)}</TableCell>
            <TableCell>{entry.case_title}</TableCell>
            <TableCell className="max-w-sm">{entry.description}</TableCell>
            <TableCell className="tabular-nums">{formatMinutes(entry.minutes)}</TableCell>
            <TableCell>{entry.billable ? 'Faturável' : 'Não faturável'}</TableCell>
            <TableCell>
                <Badge>{timeEntryStatusLabels[entry.status] ?? entry.status}</Badge>
            </TableCell>
            {isAdmin && (
                <TableCell className="tabular-nums">
                    {entry.amount_cents ? formatMoneyCents(entry.amount_cents) : '—'}
                </TableCell>
            )}
            <EntryActions entry={entry} />
        </TableRow>
    );
}

export function EntriesTable({ entries, isAdmin }: { entries: TimeEntry[]; isAdmin: boolean }) {
    return (
        <Card as="section" aria-labelledby="week-heading" className="p-5">
            <CardTitle as="h2" id="week-heading">
                Atividades recentes
            </CardTitle>
            <Table caption="Atividades da semana" captionHidden wrapperClassName="mt-4" className="min-w-[720px]">
                <TableHead>
                    <tr>
                        <TableHeaderCell>Data</TableHeaderCell>
                        <TableHeaderCell>Processo</TableHeaderCell>
                        <TableHeaderCell>Atividade</TableHeaderCell>
                        <TableHeaderCell>Duração</TableHeaderCell>
                        <TableHeaderCell>Tipo de hora</TableHeaderCell>
                        <TableHeaderCell>Estado</TableHeaderCell>
                        {isAdmin && <TableHeaderCell>Valor</TableHeaderCell>}
                        <TableHeaderCell>Ações</TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {entries.map((entry) => (
                        <EntryRow key={entry.id} entry={entry} isAdmin={isAdmin} />
                    ))}
                    {entries.length === 0 && (
                        <TableEmpty colSpan={isAdmin ? 8 : 7}>Nenhuma atividade nesta semana.</TableEmpty>
                    )}
                </TableBody>
            </Table>
        </Card>
    );
}
