import { Head } from '@inertiajs/react';
import { Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../../components/ui';
import { formatIsoDateBR } from '../../../i18n/cases';
import { retentionText } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

type ConflictRecord = {
    id: number;
    kind: 'ex_lead' | 'ex_cliente';
    name: string;
    opponents: string[];
    triage_date: string;
    erased_on: string;
};

interface Props {
    firm: { name: string };
    records: ConflictRecord[];
}

const headings = [
    retentionText.kind,
    retentionText.name,
    retentionText.opponents,
    retentionText.triagedOn,
    retentionText.erasedOn,
];

function RecordRow({ record }: { record: ConflictRecord }) {
    return (
        <TableRow>
            <TableCell>
                {record.kind === 'ex_cliente' ? retentionText.formerClient : retentionText.formerLead}
            </TableCell>
            <TableCell className="font-medium [overflow-wrap:anywhere]">{record.name}</TableCell>
            <TableCell className="[overflow-wrap:anywhere]">{record.opponents.join(', ') || '—'}</TableCell>
            <TableCell className="tabular-nums">{formatIsoDateBR(record.triage_date)}</TableCell>
            <TableCell className="tabular-nums">{formatIsoDateBR(record.erased_on)}</TableCell>
        </TableRow>
    );
}

export default function ConflictRecords({ firm, records }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={retentionText.records} compact>
            <Head title={retentionText.records} />
            {records.length === 0 ? (
                <p className="text-foreground-muted">{retentionText.empty}</p>
            ) : (
                <Table caption={retentionText.records} captionHidden>
                    <TableHead>
                        <tr>
                            {headings.map((heading) => (
                                <TableHeaderCell key={heading}>{heading}</TableHeaderCell>
                            ))}
                        </tr>
                    </TableHead>
                    <TableBody>
                        {records.map((record) => (
                            <RecordRow key={record.id} record={record} />
                        ))}
                    </TableBody>
                </Table>
            )}
        </ErpLayout>
    );
}
