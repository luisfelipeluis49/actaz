import { Form, Head } from '@inertiajs/react';
import { PageTitle } from '../../../components/finance/part-b/Notice';
import {
    Button,
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatIsoDateBR } from '../../../i18n/cases';

type Entry = { id: number; case_title: string; worked_on: string; minutes: number; description: string };

function EntryRow({ entry }: { entry: Entry }) {
    return (
        <TableRow>
            <TableCell className="tabular-nums">{formatIsoDateBR(entry.worked_on)}</TableCell>
            <TableCell>{entry.case_title}</TableCell>
            <TableCell>{entry.description}</TableCell>
            <TableCell className="tabular-nums">
                {Math.floor(entry.minutes / 60)}h{String(entry.minutes % 60).padStart(2, '0')}
            </TableCell>
            <TableCell>
                <Form
                    action={`/erp/horas/${entry.id}/aprovacao`}
                    method="post"
                    aria-label={`Aprovar atividade ${entry.id}`}
                >
                    <Button type="submit" size="lg">
                        Aprovar
                    </Button>
                </Form>
            </TableCell>
        </TableRow>
    );
}

export default function Approvals({ firm, entries }: { firm: { name: string }; entries: Entry[] }) {
    return (
        <ErpLayout firmName={firm.name} title="Aprovação de horas" compact>
            <Head title="Aprovação de horas" />
            <main className="mx-auto w-full max-w-5xl space-y-5 p-4 sm:p-6">
                <PageTitle>Fila de aprovação</PageTitle>
                <Table caption="Horas enviadas para aprovação" captionHidden className="min-w-[680px]">
                    <TableHead>
                        <tr>
                            <TableHeaderCell>Data</TableHeaderCell>
                            <TableHeaderCell>Processo</TableHeaderCell>
                            <TableHeaderCell>Atividade</TableHeaderCell>
                            <TableHeaderCell>Duração</TableHeaderCell>
                            <TableHeaderCell>Ação</TableHeaderCell>
                        </tr>
                    </TableHead>
                    <TableBody>
                        {entries.map((entry) => (
                            <EntryRow key={entry.id} entry={entry} />
                        ))}
                        {entries.length === 0 && <TableEmpty colSpan={5}>Não há horas pendentes.</TableEmpty>}
                    </TableBody>
                </Table>
            </main>
        </ErpLayout>
    );
}
