import { Head } from '@inertiajs/react';
import { formatFinanceCents } from '../../../i18n/finance-money.js';
import { formatIsoDateBR } from '../../../i18n/cases';
import { clientFundsText as text } from '../../../i18n/client-funds';
import { Button } from '../../../components/ui';
import { PrintExpensesTable, PrintItemsTable } from '../../../components/finance/part-a/client-funds/PrintTables';
import {
    type StatementDetail,
    type StatementExpense,
    type StatementItem,
    statementNumber,
} from '../../../components/finance/part-a/client-funds/statement-types';

type Props = {
    firm: { name: string };
    statement: StatementDetail;
    items: StatementItem[];
    expenses: StatementExpense[];
};
const money = formatFinanceCents;
/** Section dividers: theme border on screen, light grey ink on paper. */
const divider = 'border-border print:border-black/30';

function PrintHeader({ firm, statement }: Pick<Props, 'firm' | 'statement'>) {
    return (
        <header className={`border-b pb-5 ${divider}`}>
            <p className="text-sm">{firm.name}</p>
            <h1 className="mt-2 font-serif text-3xl print:font-sans print:text-2xl print:font-semibold">
                {text.statementFor} nº {statementNumber(statement)}
            </h1>
            <p className="mt-2">
                {text.client}: {statement.client_name}
            </p>
            <p>
                {text.transferDate}: {formatIsoDateBR(statement.transferred_on)} · {text.transferProof}:{' '}
                {statement.proof_reference}
            </p>
        </header>
    );
}

function PrintTotals({ statement }: { statement: StatementDetail }) {
    return (
        <section className={`grid gap-x-6 gap-y-2 border-b py-5 sm:grid-cols-2 ${divider}`}>
            <p>
                {text.totalGross}: <strong>{money(statement.gross_cents)}</strong>
            </p>
            <p>
                {text.retainedFees}: <strong>{money(statement.fees_cents)}</strong>
            </p>
            <p>
                {text.retainedExpenses}: <strong>{money(statement.expenses_cents)}</strong>
            </p>
            <p>
                {text.retainedTaxes}: <strong>{money(statement.tax_cents)}</strong>
                {statement.tax_description ? ` · ${statement.tax_description}` : ''}
            </p>
            <p className="text-lg font-semibold sm:col-span-2">
                {text.netPassedOn}: {money(statement.net_cents)}
            </p>
        </section>
    );
}

function PrintToolbar({ statementId }: { statementId: number }) {
    return (
        <div className="mb-6 flex flex-wrap items-center justify-between gap-3 print:hidden">
            <a
                className="ax-focus-ring rounded-control underline underline-offset-4"
                href={`/erp/financeiro/valores-de-terceiros/prestacoes/${statementId}`}
            >
                {text.backToClientFunds}
            </a>
            <Button onClick={() => window.print()}>{text.print}</Button>
        </div>
    );
}

/**
 * Printable statement. Not wrapped in the ERP shell: on screen it follows the theme tokens; on
 * paper it is always black on white.
 */
export default function ClientFundPrint({ firm, statement, items, expenses }: Props) {
    return (
        <div className="min-h-screen bg-background text-foreground print:min-h-0 print:bg-white print:text-black">
            <main className="mx-auto max-w-4xl p-6 print:p-0">
                <Head title={`Prestação ${statementNumber(statement)} · ${firm.name}`} />
                <PrintToolbar statementId={statement.id} />
                <PrintHeader firm={firm} statement={statement} />
                <PrintTotals statement={statement} />
                <section className="py-5">
                    <h2 className="mb-3 text-lg font-semibold">{text.includedReceipts}</h2>
                    <PrintItemsTable items={items} />
                </section>
                <section className="py-5">
                    <h2 className="mb-3 text-lg font-semibold">{text.reimbursedExpenses}</h2>
                    {expenses.length ? <PrintExpensesTable expenses={expenses} /> : <p>{text.noRetainedExpenses}</p>}
                </section>
                <footer className={`border-t pt-4 text-sm ${divider}`}>{text.clientDocument}</footer>
                <style>{'@media print { body { background: white; } }'}</style>
            </main>
        </div>
    );
}
