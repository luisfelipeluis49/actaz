import type { Dispatch, FormEvent, SetStateAction } from 'react';

import { Button, Input, TableBody, TableHead, TableHeaderCell, TableRow } from '../../../ui';
import { FieldError, FinanceTable } from '../shared';
import { type Category, keyFor, months } from './budget-math';

type Values = Record<string, string>;
type CellProps = {
    category: Category;
    month: string;
    monthNumber: number;
    values: Values;
    setValues: Dispatch<SetStateAction<Values>>;
    canManage: boolean;
    /** Why each cell was not saved, by cell key. */
    problems: Values;
};

export const cellId = (key: string) => `budget-${key}`;

/** One planned-amount cell. Plain `Input` (no FormField provider) to keep the 12×N grid cheap. */
function BudgetCell({ category, month, monthNumber, values, setValues, canManage, problems }: CellProps) {
    const cellKey = keyFor(category.id, monthNumber);
    const problem = problems[cellKey];
    const problemId = `${cellId(cellKey)}-error`;
    return (
        <td className="p-2 align-top">
            <label className="sr-only" htmlFor={cellId(cellKey)}>
                {category.name} — {month} — valor planejado em reais
            </label>
            <Input
                id={cellId(cellKey)}
                aria-invalid={problem ? true : undefined}
                aria-describedby={problem ? problemId : undefined}
                type="text"
                inputMode="decimal"
                value={values[cellKey] ?? '0,00'}
                disabled={!canManage}
                onChange={(event) => setValues((current) => ({ ...current, [cellKey]: event.target.value }))}
                className="w-28! px-2! text-right tabular-nums"
            />
            {problem && (
                <p id={problemId} className="mt-1 w-28 text-xs font-medium text-danger">
                    {problem}
                </p>
            )}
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
    problems: Values;
    /** Refusals that belong to no cell on screen. */
    loose: string[];
    saving: boolean;
    /** Another save or copy is running. */
    blocked: boolean;
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

function Refusals({ problems, loose }: Pick<GridProps, 'problems' | 'loose'>) {
    const marked = Object.keys(problems).length > 0;
    if (!marked && loose.length === 0) return null;
    const words = ['O orçamento não foi salvo.', ...(marked ? ['Corrija os campos marcados.'] : []), ...loose];
    return <FieldError message={words.join(' ')} />;
}

/** Editable monthly budget grid (category × month). Solid surface, sticky first column. */
export function BudgetGrid(props: GridProps) {
    const { year, rows, values, setValues, canManage, problems, loose, saving, blocked, onSubmit } = props;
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
                            problems={problems}
                        />
                    ))}
                </TableBody>
            </FinanceTable>
            <Refusals problems={problems} loose={loose} />
            {canManage && (
                <Button type="submit" loading={saving} loadingLabel="Salvando" disabled={blocked}>
                    Salvar orçamento
                </Button>
            )}
        </form>
    );
}
