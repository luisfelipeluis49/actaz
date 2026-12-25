import { cn, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../../ui';
import { shortDate } from '../dates';
import { isZero, money } from '../money';
import { type FlowLine, type FlowPage, linesOf } from './flow';

const NUMBER = 'text-right whitespace-nowrap tabular-nums';
const NAME = 'px-4 py-3 text-left font-normal whitespace-nowrap';

function Amount({ cents }: { cents: string }) {
    if (!isZero(cents)) return <TableCell className={NUMBER}>{money(cents)}</TableCell>;
    return (
        <TableCell className={cn(NUMBER, 'text-foreground-muted')}>
            <span aria-hidden="true">–</span>
            <span className="sr-only">nada</span>
        </TableCell>
    );
}

function Balance({ cents }: { cents: string | null }) {
    const look = cents?.startsWith('-') ? 'text-danger' : 'text-foreground';
    return <TableCell className={cn(NUMBER, 'font-medium', look)}>{cents !== null && money(cents)}</TableCell>;
}

function Line({ line, personal }: { line: FlowLine; personal: boolean }) {
    return (
        <TableRow>
            <th scope="row" className={NAME}>
                <span className="tabular-nums">{line.name}</span>
                {line.name === 'Vencidos' && (
                    <span className="block text-xs whitespace-normal text-foreground-muted sm:ml-2 sm:inline">
                        contados como se fossem pagos hoje
                    </span>
                )}
            </th>
            <Amount cents={line.income} />
            <Amount cents={line.expense} />
            {personal && <Amount cents={line.personal} />}
            <Balance cents={line.balance} />
        </TableRow>
    );
}

type LinesProps = { title: string; lines: FlowLine[]; personal: boolean };

function Lines({ title, lines, personal }: LinesProps) {
    if (lines.length === 0) return null;
    return (
        <TableBody>
            <tr>
                <th
                    scope="rowgroup"
                    colSpan={personal ? 5 : 4}
                    className="px-4 pt-5 pb-2 text-left text-xs font-semibold text-foreground-muted"
                >
                    {title}
                </th>
            </tr>
            {lines.map((line) => (
                <Line key={line.key} line={line} personal={personal} />
            ))}
        </TableBody>
    );
}

type FlowTableProps = { page: FlowPage; startingBalance: string; now: string };

/** The chart in numbers, as a statement that goes on into the future: only the periods that move. */
export function FlowTable({ page, startingBalance, now }: FlowTableProps) {
    const { done, expected } = linesOf(page);
    const personal = [...done, ...expected].some((line) => !isZero(line.personal));
    const { from, until, grouping } = page.filters;
    const shape = `${grouping} ${from} ${until}`;
    const headers = ['Entradas', 'Saídas', ...(personal ? ['Despesa pessoal'] : []), 'Saldo'];
    return (
        <Table
            caption="Fluxo de caixa: o que entrou e saiu e o que está previsto, em reais"
            captionHidden
            /* On a phone the columns take what they need: narrower, and the table scrolls if it must. */
            className="max-sm:text-xs sm:table-fixed max-sm:[&_td]:px-2 max-sm:[&_th]:px-2"
        >
            <TableHead>
                <tr>
                    <TableHeaderCell className="sm:w-[34%]">Período</TableHeaderCell>
                    {headers.map((label) => (
                        <TableHeaderCell key={label} className="text-right">
                            {label}
                        </TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <Lines key={`done ${shape}`} title="Realizado" lines={done} personal={personal} />
            <tbody className="border-y border-border bg-surface-subtle font-semibold">
                <tr>
                    <th scope="row" colSpan={personal ? 4 : 3} className="px-4 py-3 text-left">
                        {from > now ? `Previsto no início de ${shortDate(from)}` : `Em caixa hoje, ${shortDate(now)}`}
                    </th>
                    <td className={cn(NUMBER, 'px-4 py-3', startingBalance.startsWith('-') && 'text-danger')}>
                        {money(startingBalance)}
                    </td>
                </tr>
            </tbody>
            <Lines key={`expected ${shape}`} title="Previsto" lines={expected} personal={personal} />
        </Table>
    );
}
