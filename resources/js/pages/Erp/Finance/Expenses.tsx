import { Head, Link, usePage } from '@inertiajs/react';
import { useMemo } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { Notice, PageHeader } from '../../../components/finance/part-a/shared';
import { CreateExpenseForm } from '../../../components/finance/part-a/expenses/CreateExpenseForm';
import { ExpenseList } from '../../../components/finance/part-a/expenses/ExpenseList';
import {
    eligibleForReimbursement,
    ReimbursementRequestSection,
} from '../../../components/finance/part-a/expenses/ReimbursementRequest';
import type { Account, Category, Expense } from '../../../components/finance/part-a/expenses/types';

type Props = {
    firm: { name: string };
    expenses: Expense[];
    page: number;
    per_page: number;
    total: number;
    total_cents: string;
    accounts: Account[];
    categories: Category[];
    case_id: number | null;
    contact_id: number | null;
    can_manage: boolean;
    can_log: boolean;
    is_case_context: boolean;
};

const navLink = 'ax-focus-ring rounded-control text-foreground underline underline-offset-4';

function ExpensesHeader({ isCaseContext }: { isCaseContext: boolean }) {
    return (
        <PageHeader
            eyebrow="Financeiro"
            title="Despesas"
            navLabel="Navegação financeira"
            nav={
                <div className="flex flex-wrap gap-2 text-sm">
                    <Link className={navLink} href="/erp/financeiro">
                        Visão financeira
                    </Link>
                    <Link className={navLink} href="/erp/financeiro/titulos?kind=receber">
                        Contas a receber
                    </Link>
                </div>
            }
        >
            {isCaseContext && <p className="text-sm text-foreground-muted">Despesas vinculadas a este processo.</p>}
        </PageHeader>
    );
}

function listProps(props: Props) {
    return {
        expenses: props.expenses,
        accounts: props.accounts,
        categories: props.categories,
        currentPage: props.page,
        perPage: props.per_page,
        filteredTotal: props.total,
        totalCents: props.total_cents,
        contactId: props.contact_id,
        canManage: props.can_manage,
        canLog: props.can_log,
        isCaseContext: props.is_case_context,
    };
}

export default function Expenses(props: Props) {
    const { firm, expenses, accounts, categories, can_manage, can_log, is_case_context } = props;
    const page = usePage<{ flash?: { status?: string } }>();
    const filteredEligible = useMemo(() => eligibleForReimbursement(expenses), [expenses]);
    return (
        <ErpLayout firmName={firm.name} title="Despesas de processos">
            <Head title="Despesas de processos" />
            <main className="mx-auto grid max-w-7xl gap-6 px-4 py-6 sm:px-6 lg:px-8">
                <ExpensesHeader isCaseContext={is_case_context} />
                {page.props.flash?.status && (
                    <Notice tone="success" role="status">
                        {page.props.flash.status}
                    </Notice>
                )}
                {can_log && (
                    <CreateExpenseForm
                        accounts={accounts}
                        categories={categories}
                        caseId={props.case_id}
                        canManage={can_manage}
                        isCaseContext={is_case_context}
                    />
                )}
                {can_manage && filteredEligible.length > 0 && (
                    <ReimbursementRequestSection eligible={filteredEligible} />
                )}
                <ExpenseList {...listProps(props)} />
            </main>
        </ErpLayout>
    );
}
