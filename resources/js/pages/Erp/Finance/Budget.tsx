import { Head, router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { Notice, PageHeader } from '../../../components/finance/part-a/shared';
import { BudgetCopyForm, BudgetYearForm } from '../../../components/finance/part-a/budget/BudgetControls';
import { BudgetGrid } from '../../../components/finance/part-a/budget/BudgetGrid';
import { BudgetActualSection, BudgetSummarySection } from '../../../components/finance/part-a/budget/BudgetReports';
import {
    type BudgetLine,
    type Category,
    eligible,
    initialValues,
    serializeLines,
    summarized,
} from '../../../components/finance/part-a/budget/budget-math';

type Props = {
    firm: { name: string };
    year: number;
    lines: BudgetLine[];
    budgets: { id: number; year: number }[];
    categories: Category[];
    can_manage: boolean;
    recognition: string;
    legal_form: string;
    personal_expenses: string;
};

function copy(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    router.post('/erp/financeiro/orcamento/copias', {
        from_year: Number(data.get('from_year')),
        to_year: Number(data.get('to_year')),
        adjustment_bps: Math.round(Number(data.get('adjustment_percent')) * 100),
    });
}

function defaultCopySourceFor(budgets: Props['budgets'], year: number) {
    return (
        budgets.find((budget) => budget.year === year - 1)?.year ??
        budgets.find((budget) => budget.year !== year)?.year ??
        year - 1
    );
}

function BudgetHeader({ recognition, legal_form: legalForm, personal_expenses: personalExpenses }: Props) {
    return (
        <>
            <PageHeader title="Orçamento e realizado">
                <p className="text-sm text-foreground-muted">
                    Valores em reais. Base fiscal ativa para o realizado:{' '}
                    <strong className="text-foreground">{recognition === 'caixa' ? 'caixa' : 'competência'}</strong>.
                </p>
            </PageHeader>
            {legalForm === 'autonomo_pf' && (
                <Notice tone="warning">
                    Despesas pessoais na visão de gestão: {formatFinanceCents(personalExpenses)}. Permanecem fora do
                    orçamento fiscal e do Livro-Caixa.
                </Notice>
            )}
        </>
    );
}

function postBudget({ budgets, year, lines }: Props, rows: Category[], values: Record<string, string>) {
    router.post('/erp/financeiro/orcamento', {
        budget_id: budgets.find((budget) => budget.year === year)?.id,
        year,
        lines: serializeLines(rows, values, lines),
    });
}

export default function Budget(props: Props) {
    const { firm, year, lines, budgets, categories, can_manage } = props;
    const rows = categories.filter(eligible);
    const [values, setValues] = useState(() => initialValues(lines));
    const save = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        postBudget(props, rows, values);
    };
    return (
        <ErpLayout firmName={firm.name} title="Orçamento e realizado" compact>
            <Head title={`Orçamento ${year} · ActaZ`} />
            <main className="mx-auto max-w-6xl space-y-6">
                <BudgetHeader {...props} />
                <BudgetYearForm year={year} />
                {can_manage && (
                    <BudgetCopyForm
                        year={year}
                        budgets={budgets}
                        defaultCopySource={defaultCopySourceFor(budgets, year)}
                        onSubmit={copy}
                    />
                )}
                <BudgetGrid
                    year={year}
                    rows={rows}
                    values={values}
                    setValues={setValues}
                    canManage={can_manage}
                    onSubmit={save}
                />
                <BudgetActualSection lines={lines} />
                <BudgetSummarySection label="trimestres" summary={summarized(lines, year, 'trimestre')} />
                <BudgetSummarySection label="ano" summary={summarized(lines, year, 'ano')} />
            </main>
        </ErpLayout>
    );
}
