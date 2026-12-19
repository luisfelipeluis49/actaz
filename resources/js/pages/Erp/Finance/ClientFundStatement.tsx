import { Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatIsoDateBR } from '../../../i18n/cases';
import { clientFundsText as text } from '../../../i18n/client-funds';
import { buttonClasses } from '../../../components/ui';
import { PageHeader } from '../../../components/finance/part-a/shared';
import {
    StatementExpensesSection,
    StatementItemsSection,
    StatementReversalForm,
    StatementTotals,
} from '../../../components/finance/part-a/client-funds/StatementSections';
import {
    type StatementDetail,
    type StatementExpense,
    type StatementItem,
    statementNumber,
} from '../../../components/finance/part-a/client-funds/statement-types';

type Statement = StatementDetail & { contact_id: number };
type Item = StatementItem & { legal_case_id: number | null };
type Expense = StatementExpense & { legal_case_id: number };
type Props = { firm: { name: string }; statement: Statement; items: Item[]; expenses: Expense[]; can_manage: boolean };

function StatementHeader({ firm, statement }: Pick<Props, 'firm' | 'statement'>) {
    return (
        <PageHeader eyebrow={`${text.statementFor} · ${firm.name}`} title={`Nº ${statementNumber(statement)}`}>
            <p>
                {text.client}: {statement.client_name}
            </p>
            <p>
                {text.transferDate} {formatIsoDateBR(statement.transferred_on)} · {text.transferProof}:{' '}
                {statement.proof_reference}
            </p>
            {statement.reversed ? (
                <p role="status" className="font-semibold text-danger">
                    {text.statementReversed}
                </p>
            ) : null}
        </PageHeader>
    );
}

export default function ClientFundStatementPage({ firm, statement, items, expenses, can_manage }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={text.statement} compact>
            <Head title={`Prestação ${statementNumber(statement)} · ActaZ`} />
            <main className="mx-auto max-w-5xl space-y-6">
                <nav aria-label={text.financeNavigation}>
                    <Link
                        className="ax-focus-ring rounded-control text-foreground underline underline-offset-4"
                        href="/erp/financeiro/valores-de-terceiros"
                    >
                        {text.backToClientFunds}
                    </Link>
                </nav>
                <StatementHeader firm={firm} statement={statement} />
                {can_manage && !statement.reversed ? <StatementReversalForm statementId={statement.id} /> : null}
                <StatementTotals statement={statement} />
                <StatementItemsSection items={items} />
                <StatementExpensesSection expenses={expenses} />
                <Link
                    className={buttonClasses('primary')}
                    href={`/erp/financeiro/valores-de-terceiros/prestacoes/${statement.id}/imprimir`}
                >
                    {text.printVersion}
                </Link>
            </main>
        </ErpLayout>
    );
}
