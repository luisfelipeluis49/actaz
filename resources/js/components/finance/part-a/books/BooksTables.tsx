import { formatFinanceCents } from '../../../../i18n/finance-money';
import { TableBody, TableCell, TableEmpty, TableRow } from '../../../ui';
import { FinanceTable, HeadRow, MutedText, rowHeaderClass, SectionTitle } from '../shared';
import {
    type BasisRow,
    type Book,
    monthName,
    type ThirdPartySubledgerRow,
    type Withholding,
    type WithholdingTotal,
} from './types';

const cents = formatFinanceCents;
const minWidth = 'min-w-[680px]';

function periodHeadingId(title: string) {
    return `period-${title
        .normalize('NFD')
        .replace(/[̀-ͯ]/g, '')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')}-heading`;
}

function basisDirection(direction: string) {
    if (direction === 'entrada') return 'Recebimentos';
    return direction === 'saida' ? 'Despesas' : direction;
}

export function PeriodTable({ title, rows }: { title: string; rows: BasisRow[] }) {
    const headingId = periodHeadingId(title);
    return (
        <section aria-labelledby={headingId} className="space-y-3">
            <SectionTitle id={headingId}>{title}</SectionTitle>
            <FinanceTable
                label={title}
                caption="Valores consolidados por mês e direção, em centavos de BRL."
                captionHidden={false}
                minWidth={minWidth}
            >
                <HeadRow labels={['Mês', 'Direção', 'Total']} />
                <TableBody>
                    {rows.map((row) => (
                        <TableRow key={`${row.month}:${row.direction}`}>
                            <th scope="row" className={rowHeaderClass}>
                                {monthName(row.month)}
                            </th>
                            <TableCell>{basisDirection(row.direction)}</TableCell>
                            <TableCell className="tabular-nums">{cents(row.total_cents)}</TableCell>
                        </TableRow>
                    ))}
                </TableBody>
            </FinanceTable>
            {rows.length === 0 && <MutedText>Nenhum movimento no período.</MutedText>}
        </section>
    );
}

export function CashBookSection({ rows }: { rows: Book[] }) {
    return (
        <section aria-labelledby="books-cash-heading" className="space-y-3">
            <SectionTitle id="books-cash-heading">Livro-Caixa (base de caixa)</SectionTitle>
            <FinanceTable
                label="Livro-Caixa por categoria"
                caption="Totais por categoria e direção; transferências, passivo de terceiros e despesas pessoais excluídos."
                captionHidden={false}
                minWidth={minWidth}
            >
                <HeadRow labels={['Categoria', 'Direção', 'Total']} />
                <TableBody>
                    {rows.map((row) => (
                        <TableRow key={`${row.category_code}:${row.direction}`}>
                            <th scope="row" className={rowHeaderClass}>
                                {row.category_name}
                            </th>
                            <TableCell>{row.direction === 'entrada' ? 'Recebimentos' : 'Despesas'}</TableCell>
                            <TableCell className="tabular-nums">{cents(row.total_cents)}</TableCell>
                        </TableRow>
                    ))}
                </TableBody>
            </FinanceTable>
        </section>
    );
}

const typedOf = (row: Withholding) => row.typed_withheld_cents ?? null;
const isMissing = (row: Withholding) => row.csll_cents === null && typedOf(row) === null;

type WithholdingRowProps = { row: Withholding; withOld: boolean; withTyped: boolean };

function WithholdingRow({ row, withOld, withTyped }: WithholdingRowProps) {
    const typed = typedOf(row);
    const calculated = (amount: string | null) => (amount === null ? 'Não calculada' : cents(amount));
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {monthName(row.month)}
            </th>
            <TableCell>
                {row.payer} · contato {row.payer_id} · {row.payer_document_masked}
            </TableCell>
            <TableCell>{row.invoice_number}</TableCell>
            <TableCell className="tabular-nums">{calculated(row.irrf_cents)}</TableCell>
            <TableCell className="tabular-nums">{calculated(row.csll_cents)}</TableCell>
            {withOld && <TableCell className="tabular-nums">{cents(row.csrf_cents)}</TableCell>}
            {withTyped && <TableCell className="tabular-nums">{typed === null ? '—' : cents(typed)}</TableCell>}
            <TableCell className="tabular-nums">{cents(row.iss_cents)}</TableCell>
            <TableCell className="tabular-nums">{cents(row.total_cents)}</TableCell>
        </TableRow>
    );
}

const OLD_CONTRIBUTIONS = 'PIS/COFINS/CSLL';
const TYPED = 'Federais (digitado)';

export function WithholdingSection({ rows }: { rows: Withholding[] }) {
    const withOld = rows.some((row) => row.csrf_cents !== '0');
    const withTyped = rows.some((row) => typedOf(row) !== null);
    const extra = [...(withOld ? [OLD_CONTRIBUTIONS] : []), ...(withTyped ? [TYPED] : [])];
    return (
        <section aria-labelledby="withholding-heading" className="space-y-3">
            <SectionTitle id="withholding-heading">Retenções de notas fiscais</SectionTitle>
            <FinanceTable
                label="Retenções por mês e pagador"
                caption="IRRF, CSLL e ISS por mês, pagador e nota. Notas canceladas não são incluídas."
                captionHidden={false}
                minWidth={minWidth}
            >
                <HeadRow labels={['Mês', 'Pagador', 'Nota', 'IRRF', 'CSLL', ...extra, 'ISS', 'Total']} />
                <TableBody>
                    {rows.map((row, index) => (
                        <WithholdingRow
                            key={`${row.invoice_number}:${index}`}
                            row={row}
                            withOld={withOld}
                            withTyped={withTyped}
                        />
                    ))}
                </TableBody>
            </FinanceTable>
            {rows.length === 0 && <MutedText>Nenhuma retenção no período.</MutedText>}
            {withTyped && (
                <MutedText>
                    Os valores da coluna {TYPED} foram digitados por uma pessoa na fatura. O ActaZ não os calculou.
                </MutedText>
            )}
            {rows.some(isMissing) && (
                <MutedText>
                    Nas notas com CSLL não calculada, o cliente pode ter retido PIS, COFINS e CSLL no pagamento.
                </MutedText>
            )}
        </section>
    );
}

export function WithholdingTotalsSection({ rows }: { rows: WithholdingTotal[] }) {
    return (
        <section aria-labelledby="withholding-totals-heading" className="space-y-3">
            <SectionTitle id="withholding-totals-heading" size="lg">
                Totais por mês e pagador
            </SectionTitle>
            <FinanceTable
                label="Totais de retenção por mês e pagador"
                caption="Somatório de IRRF, contribuições e ISS para cada contato e mês."
                captionHidden={false}
                minWidth={minWidth}
            >
                <HeadRow labels={['Mês', 'Pagador', 'Total retido']} />
                <TableBody>
                    {rows.map((row) => (
                        <TableRow key={`${row.month}:${row.payer_id}`}>
                            <th scope="row" className={rowHeaderClass}>
                                {monthName(row.month)}
                            </th>
                            <TableCell>
                                {row.payer} · contato {row.payer_id} · {row.payer_document_masked}
                            </TableCell>
                            <TableCell className="tabular-nums">
                                {cents(row.total_cents)}
                                {row.not_calculated > 0 && ` (sem as contribuições de ${row.not_calculated} nota(s))`}
                                {(row.typed ?? 0) > 0 && ` (inclui valor digitado em ${row.typed} nota(s))`}
                            </TableCell>
                        </TableRow>
                    ))}
                </TableBody>
            </FinanceTable>
        </section>
    );
}

export function ThirdPartySection({ rows }: { rows: ThirdPartySubledgerRow[] }) {
    return (
        <section
            aria-labelledby="third-party-heading"
            className="space-y-3 rounded-card border border-border bg-surface p-4 shadow-elev-1"
        >
            <SectionTitle id="third-party-heading" size="lg">
                Subledger de valores de terceiros
            </SectionTitle>
            <MutedText>
                Saldo atual do passivo de valores de terceiros. Esses valores não são receita e não integram o
                Carnê-Leão.
            </MutedText>
            <FinanceTable
                label="Saldos de valores de terceiros por cliente e processo"
                caption="Saldo atual da obrigação de valores de terceiros"
                minWidth={minWidth}
            >
                <HeadRow labels={['Cliente', 'Processo', 'Recebimentos abertos', 'Saldo da obrigação']} />
                <TableBody>
                    {rows.map((row, index) => (
                        <TableRow key={`${row.client_name}-${index}`}>
                            <TableCell>{row.client_name}</TableCell>
                            <TableCell>{row.case_reference ?? '—'}</TableCell>
                            <TableCell className="tabular-nums">{row.receipt_count}</TableCell>
                            <TableCell className="font-medium tabular-nums">{cents(row.balance_cents)}</TableCell>
                        </TableRow>
                    ))}
                    {rows.length === 0 && <TableEmpty colSpan={4}>Não há valores de terceiros pendentes.</TableEmpty>}
                </TableBody>
            </FinanceTable>
        </section>
    );
}
