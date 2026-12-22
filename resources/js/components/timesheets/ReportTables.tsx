import { money } from '../finance/part-b/money';
import { NameCell } from '../finance/part-b/NameCell';
import { DateBlock, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../ui';
import { duration } from './hours';
import { type HoursReport, hoursText, type ReportLine, type Subtotal } from './report';

const NUMBER = 'text-right whitespace-nowrap tabular-nums';

/** On screen the firm sees who worked; on paper, which goes to the client, only what for. */
function Name({ line }: { line: ReportLine }) {
    const { description, member_name: member, band } = line;
    return (
        <NameCell>
            {member && <p className="truncate font-medium print:hidden">{member}</p>}
            <p className={member ? 'hidden font-medium print:block' : 'font-medium'}>{description}</p>
            {band && <p className="mt-0.5 truncate text-xs text-foreground-muted">{band}</p>}
        </NameCell>
    );
}

function LineRow({ line, masked }: { line: ReportLine; masked: boolean }) {
    return (
        <TableRow className="break-inside-avoid">
            <TableCell className="pr-0">
                <DateBlock date={line.date} />
            </TableCell>
            <Name line={line} />
            {!masked && (
                <>
                    <TableCell className={NUMBER}>{line.rate_cents && money(line.rate_cents)}</TableCell>
                    <TableCell className={NUMBER}>{line.amount_cents && money(line.amount_cents)}</TableCell>
                </>
            )}
            <TableCell className={NUMBER}>
                <p className="font-medium">{duration(line.minutes)}</p>
                {!line.billable && <p className="mt-0.5 text-xs text-foreground-muted">Não faturável</p>}
            </TableCell>
        </TableRow>
    );
}

export function LinesTable({ report }: { report: HoursReport }) {
    const { lines, masked } = report;
    return (
        <Table caption="Horas aprovadas no período" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell className="pr-0">Data</TableHeaderCell>
                    <TableHeaderCell>
                        {!masked && <span className="print:hidden">Pessoa</span>}
                        <span className={masked ? undefined : 'hidden print:inline'}>Atividade</span>
                    </TableHeaderCell>
                    {!masked && (
                        <>
                            <TableHeaderCell className="text-right">Tarifa por hora</TableHeaderCell>
                            <TableHeaderCell className="text-right">Valor</TableHeaderCell>
                        </>
                    )}
                    <TableHeaderCell className="text-right">Duração</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {/* The server sends no ids: two lines can be equal in everything. */}
                {lines.map((line, index) => (
                    <LineRow key={`${line.date}-${index}`} line={line} masked={masked} />
                ))}
            </TableBody>
        </Table>
    );
}

export function SubtotalsTable({ subtotals }: { subtotals: Subtotal[] }) {
    return (
        <Table caption="Subtotais por faixa" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Faixa</TableHeaderCell>
                    <TableHeaderCell className="text-right">Tarifa contratada</TableHeaderCell>
                    <TableHeaderCell className="text-right">Subtotal</TableHeaderCell>
                    <TableHeaderCell className="text-right">Horas</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {subtotals.map(({ band, hours, rate_cents: rate, amount_cents: amount }) => (
                    <TableRow key={`${band} ${rate}`}>
                        <th scope="row" className="px-4 py-3 text-left font-medium">
                            {band}
                        </th>
                        <TableCell className={NUMBER}>{money(rate)}</TableCell>
                        <TableCell className={NUMBER}>{money(amount)}</TableCell>
                        <TableCell className={`${NUMBER} font-medium`}>{hoursText(hours)}</TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}
