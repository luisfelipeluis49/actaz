import { Head, router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { AskAssistant } from '../../../components/assistant/AskAssistant';
import { Notice } from '../../../components/finance/part-a/shared';
import { BudgetCopyForm, BudgetYearForm } from '../../../components/finance/part-a/budget/BudgetControls';
import { BudgetGrid, cellId } from '../../../components/finance/part-a/budget/BudgetGrid';
import { BudgetActualSection, BudgetSummarySection } from '../../../components/finance/part-a/budget/BudgetReports';
import {
    type BudgetLine,
    type Category,
    eligible,
    initialValues,
    serializeLines,
    summarized,
    unclearCells,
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
    router.post(
        '/erp/financeiro/orcamento/copias',
        {
            from_year: Number(data.get('from_year')),
            to_year: Number(data.get('to_year')),
            adjustment_bps: Math.round(Number(data.get('adjustment_percent')) * 100),
        },
        /* The grid holds its own values, so a successful copy starts the page over. */
        { preserveState: 'errors' },
    );
}

function defaultCopySourceFor(budgets: Props['budgets'], year: number) {
    return (
        budgets.find((budget) => budget.year === year - 1)?.year ??
        budgets.find((budget) => budget.year !== year)?.year ??
        year - 1
    );
}

const ASK_PROMPT =
    'Explique como ler um relatório de orçado × realizado de um escritório de advocacia e que providências ' +
    'costumam ser tomadas quando há variações relevantes.';

function Basis({ recognition }: { recognition: string }) {
    return (
        <p>
            Valores em reais. Base fiscal ativa para o realizado:{' '}
            <strong className="text-foreground">{recognition === 'caixa' ? 'caixa' : 'competência'}</strong>.
        </p>
    );
}

function postBudget({ budgets, year, lines }: Props, rows: Category[], values: Record<string, string>) {
    router.post('/erp/financeiro/orcamento', {
        budget_id: budgets.find((budget) => budget.year === year)?.id,
        year,
        lines: serializeLines(rows, values, lines),
    });
}

/** Moves to a cell, out from under the category column that stays at the left. */
function showCell(key: string) {
    const cell = document.getElementById(cellId(key));
    cell?.focus({ preventScroll: true });
    cell?.scrollIntoView?.({ block: 'nearest', inline: 'center' });
}

/** Year choices and the grid. Keyed by year, so typed values never move from one year to another. */
function BudgetWorkspace(props: Props) {
    const { year, lines, budgets, categories, can_manage } = props;
    const rows = categories.filter(eligible);
    const [values, setValues] = useState(() => initialValues(lines));
    const [marked, setMarked] = useState<string[]>([]);
    const unclear = unclearCells(rows, values);
    const save = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        setMarked(unclear);
        if (unclear.length > 0) showCell(unclear[0]);
        else postBudget(props, rows, values);
    };
    return (
        <>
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
                unclear={marked.filter((key) => unclear.includes(key))}
                onSubmit={save}
            />
            <BudgetActualSection lines={lines} />
            <BudgetSummarySection label="trimestres" summary={summarized(lines, year, 'trimestre')} />
            <BudgetSummarySection label="ano" summary={summarized(lines, year, 'ano')} />
        </>
    );
}

export default function Budget(props: Props) {
    const { firm, year, legal_form: legalForm, personal_expenses: personal } = props;
    return (
        <ErpLayout
            firmName={firm.name}
            title="Orçamento e realizado"
            description={<Basis recognition={props.recognition} />}
            actions={
                <AskAssistant prompt={ASK_PROMPT} context={null} size="md">
                    Como ler o orçamento
                </AskAssistant>
            }
        >
            <Head title={`Orçamento ${year} · ActaZ`} />
            <div className="space-y-6">
                {legalForm === 'autonomo_pf' && (
                    <Notice tone="warning">
                        Despesas pessoais na visão de gestão: {formatFinanceCents(personal)}. Permanecem fora do
                        orçamento fiscal e do Livro-Caixa.
                    </Notice>
                )}
                <BudgetWorkspace key={year} {...props} />
            </div>
        </ErpLayout>
    );
}
