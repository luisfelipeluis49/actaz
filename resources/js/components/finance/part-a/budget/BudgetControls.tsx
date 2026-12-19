import type { FormEvent } from 'react';

import { Button, Card, FormField, Input, Select } from '../../../ui';

/** GET form that opens another budget year (`year` query parameter). */
export function BudgetYearForm({ year }: { year: number }) {
    return (
        <form action="/erp/financeiro/orcamento" method="get" className="flex flex-wrap items-end gap-4">
            <FormField id="budget-year" label="Ano do orçamento">
                <Input name="year" type="number" min="1900" max="2200" required defaultValue={year} />
            </FormField>
            <Button type="submit" variant="secondary">
                Abrir ano
            </Button>
        </form>
    );
}

type CopyProps = {
    year: number;
    budgets: { id: number; year: number }[];
    defaultCopySource: number;
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

/** Copies a whole budget year with a percentage adjustment (managers only). */
export function BudgetCopyForm({ year, budgets, defaultCopySource, onSubmit }: CopyProps) {
    return (
        <Card className="p-4">
            <form onSubmit={onSubmit} className="flex flex-wrap items-end gap-4">
                <FormField id="budget-from-year" label="Copiar orçamento do ano">
                    <Select name="from_year" defaultValue={defaultCopySource}>
                        {budgets.map((budget) => (
                            <option key={budget.id} value={budget.year}>
                                {budget.year}
                            </option>
                        ))}
                    </Select>
                </FormField>
                <FormField id="budget-to-year" label="Para o ano">
                    <Input name="to_year" type="number" min="1900" max="2200" defaultValue={year} />
                </FormField>
                <FormField
                    id="budget-adjustment"
                    label="Ajuste (%)"
                    hint="Arredondado metade para cima em cada valor mensal."
                >
                    <Input name="adjustment_percent" type="number" step="0.01" defaultValue="0" />
                </FormField>
                <Button type="submit">Copiar</Button>
            </form>
        </Card>
    );
}
