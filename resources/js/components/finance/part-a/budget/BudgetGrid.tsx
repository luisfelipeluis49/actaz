import type { Dispatch, FormEvent, SetStateAction } from 'react';

import { Button, Input, TableBody, TableHead, TableHeaderCell, TableRow } from '../../../ui';
import { FinanceTable } from '../shared';
import { type Category, keyFor, months } from './budget-math';

type Values = Record<string, string>;
type CellProps = {
    category: Category;
    month: string;
    monthNumber: number;
    values: Values;
    setValues: Dispatch<SetStateAction<Values>>;
    canManage: boolean;
    unclear: string[];
};

const UNCLEAR_ID = 'budget-unclear';
export const cellId = (key: string) => `budget-${key}`;

/** One planned-amount cell. Plain `Input` (no FormField provider) to keep the 12×N grid cheap. */
function BudgetCell({ category, month, monthNumber, values, setValues, canManage, unclear }: CellProps) {
    const cellKey = keyFor(category.id, monthNumber);
    const wrong = unclear.includes(cellKey);
    return (
        <td className="p-2">
            <label className="sr-only" htmlFor={cellId(cellKey)}>
                {category.name} — {month} — valor planejado em reais
            </label>
            <Input
                id={cellId(cellKey)}
                aria-invalid={wrong || undefined}
                aria-describedby={wrong ? UNCLEAR_ID : undefined}
                type="text"
                inputMode="decimal"
                value={values[cellKey] ?? '0,00'}
                disabled={!canManage}
                onChange={(event) => setValues((current) => ({ ...current, [cellKey]: event.target.value }))}
                className="w-28! px-2! text-right tabular-nums"
            />
        </td>
    );
}

function BudgetGridHead() {
    return (
        <TableHead>
            <tr>
                <TableHeaderCell className="sticky left-0 z-10 bg-surface-subtle">Categoria</TableHeaderCell>
                {months.map((month) => (
                    <TableHeaderCell key={month}>{month}</TableHeaderCell>
                ))}
            </tr>
        </TableHead>
    );
}

function BudgetGridRow(props: Omit<CellProps, 'month' | 'monthNumber'>) {
    return (
        <TableRow>
            <th scope="row" className="sticky left-0 z-10 min-w-48 bg-surface px-4 py-3 text-left font-medium">
                {props.category.name}
            </th>
            {months.map((month, index) => (
                <BudgetCell key={month} {...props} month={month} monthNumber={index + 1} />
            ))}
        </TableRow>
    );
}

type GridProps = {
    year: number;
    rows: Category[];
    values: Values;
    setValues: Dispatch<SetStateAction<Values>>;
    canManage: boolean;
    /** Cells whose text is no amount, marked after a try to save. */
    unclear: string[];
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

/** Editable monthly budget grid (category × month). Solid surface, sticky first column. */
export function BudgetGrid({ year, rows, values, setValues, canManage, unclear, onSubmit }: GridProps) {
    return (
        <form onSubmit={onSubmit} className="space-y-4">
            <FinanceTable
                label="Grade de orçamento por categoria e mês"
                caption={<span className="font-semibold text-foreground">Orçamento mensal por categoria — {year}</span>}
                captionHidden={false}
                minWidth="min-w-[1120px]"
            >
                <BudgetGridHead />
                <TableBody>
                    {rows.map((category) => (
                        <BudgetGridRow
                            key={category.id}
                            category={category}
                            values={values}
                            setValues={setValues}
                            canManage={canManage}
                            unclear={unclear}
                        />
                    ))}
                </TableBody>
            </FinanceTable>
            {unclear.length > 0 && (
                <p id={UNCLEAR_ID} role="alert" className="text-sm font-medium text-danger">
                    O orçamento não foi salvo. Corrija os campos marcados: escreva o valor em reais, como 1.500,00.
                </p>
            )}
            {canManage && <Button type="submit">Salvar orçamento</Button>}
        </form>
    );
}
