import { Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatIsoDateBR } from '../../../i18n/cases';
import { clientFundsText as text } from '../../../i18n/client-funds';
import { buttonClasses, Notice } from '../../../components/ui';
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

function StatementFacts({ firm, statement }: Pick<Props, 'firm' | 'statement'>) {
    return (
        <>
            <p>
                {text.statementFor} · {firm.name}
            </p>
            <p>
                {text.client}: {statement.client_name}
            </p>
            <p>
                {text.transferDate} {formatIsoDateBR(statement.transferred_on)} · {text.transferProof}:{' '}
                {statement.proof_reference}
            </p>
        </>
    );
}

const backLink = 'ax-focus-ring rounded-control underline underline-offset-4';

export default function ClientFundStatementPage({ firm, statement, items, expenses, can_manage }: Props) {
    const printHref = `/erp/financeiro/valores-de-terceiros/prestacoes/${statement.id}/imprimir`;
    return (
        <ErpLayout
            firmName={firm.name}
            title={`Nº ${statementNumber(statement)}`}
            lead={
                <Link className={backLink} href="/erp/financeiro/valores-de-terceiros">
                    {text.backToClientFunds}
                </Link>
            }
            description={<StatementFacts firm={firm} statement={statement} />}
            actions={
                <Link className={buttonClasses('primary')} href={printHref}>
                    {text.printVersion}
                </Link>
            }
        >
            <Head title={`Prestação ${statementNumber(statement)} · ActaZ`} />
            <div className="space-y-6">
                {statement.reversed && (
                    <Notice tone="danger" role="status">
                        {text.statementReversed}
                    </Notice>
                )}
                {can_manage && !statement.reversed ? <StatementReversalForm statementId={statement.id} /> : null}
                <StatementTotals statement={statement} />
                <StatementItemsSection items={items} />
                <StatementExpensesSection expenses={expenses} />
            </div>
        </ErpLayout>
    );
}
