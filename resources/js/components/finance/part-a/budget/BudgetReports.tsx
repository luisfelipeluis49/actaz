import { formatFinanceCents } from '../../../../i18n/finance-money';
import { TableBody, TableCell, TableRow } from '../../../ui';
import { FinanceTable, HeadRow, MutedText, rowHeaderClass, SectionTitle } from '../shared';
import { type BudgetLine, months, type SummaryRow } from './budget-math';

const money = formatFinanceCents;

function ActualRow({ line }: { line: BudgetLine }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {line.category_name}
            </th>
            <TableCell>{months[line.month - 1]}</TableCell>
            <TableCell className="tabular-nums">{money(line.planned_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(line.actual_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(line.variance_cents)}</TableCell>
            <TableCell className="tabular-nums">{line.variance_bps ?? '—'}</TableCell>
        </TableRow>
    );
}

/** Planned × actual per category and month. */
export function BudgetActualSection({ lines }: { lines: BudgetLine[] }) {
    return (
        <section aria-labelledby="budget-actual-heading" className="space-y-3">
            <SectionTitle id="budget-actual-heading">Orçado × realizado</SectionTitle>
            <FinanceTable
                label="Relatório de orçamento e realizado"
                caption="Variação = realizado menos planejado. Valores inteiros em centavos."
                captionHidden={false}
                minWidth="min-w-[720px]"
            >
                <HeadRow labels={['Categoria', 'Mês', 'Planejado', 'Realizado', 'Variação', 'Variação (bps)']} />
                <TableBody>
                    {lines.map((line) => (
                        <ActualRow key={`${line.category_id}:${line.month}`} line={line} />
                    ))}
                </TableBody>
            </FinanceTable>
            {lines.length === 0 && <MutedText>Cadastre categorias e salve o orçamento para ver o realizado.</MutedText>}
        </section>
    );
}

function SummaryRowView({ row }: { row: SummaryRow }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {row.period}
            </th>
            <TableCell>{row.category}</TableCell>
            <TableCell className="tabular-nums">{money(row.planned.toString())}</TableCell>
            <TableCell className="tabular-nums">{money(row.actual.toString())}</TableCell>
            <TableCell className="tabular-nums">{money(row.variance.toString())}</TableCell>
            <TableCell className="tabular-nums">{row.varianceBps ?? '—'}</TableCell>
        </TableRow>
    );
}

/** Quarterly or annual totals derived from the monthly lines. */
export function BudgetSummarySection({ label, summary }: { label: 'trimestres' | 'ano'; summary: SummaryRow[] }) {
    const annual = label === 'ano';
    return (
        <section aria-labelledby={`budget-${label}-heading`} className="space-y-3">
            <SectionTitle id={`budget-${label}-heading`}>
                Orçado × realizado — por {annual ? 'ano' : 'trimestre'}
            </SectionTitle>
            <FinanceTable
                label={`Resumo anual e trimestral ${label}`}
                caption="Totais derivados das linhas mensais; variação em centavos e pontos-base."
                captionHidden={false}
                minWidth="min-w-[700px]"
            >
                <HeadRow
                    labels={[
                        annual ? 'Ano' : 'Trimestre',
                        'Categoria',
                        'Planejado',
                        'Realizado',
                        'Variação',
                        'Variação (bps)',
                    ]}
                />
                <TableBody>
                    {summary.map((row) => (
                        <SummaryRowView key={`${row.period}:${row.category}`} row={row} />
                    ))}
                </TableBody>
            </FinanceTable>
        </section>
    );
}
