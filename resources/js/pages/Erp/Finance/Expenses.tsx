import { Head, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { ExpenseDialogs, type OpenExpenseTask } from '../../../components/finance/part-a/expenses/ExpenseDialogs';
import {
    ExpensesFilterBar,
    expensesSummary,
    useExpenseFilters,
} from '../../../components/finance/part-a/expenses/ExpensesHead';
import { ExpensesTable } from '../../../components/finance/part-a/expenses/ExpensesTable';
import { EXPENSES_URL, type ExpensesPage, isChargeable } from '../../../components/finance/part-a/expenses/types';
import { ReceiptIcon } from '../../../components/finance/part-b/icons';
import { Pager } from '../../../components/finance/part-b/Pager';
import { useFinanceAccess } from '../../../components/finance/part-b/permissions';
import CaseTabs from '../../../components/law/cases/CaseTabs';
import { Button, EmptyState, type Filters, Menu } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

function NoExpenses({ filters, onCreate }: { filters: Filters; onCreate?: () => void }) {
    if (filters.active) {
        return (
            <EmptyState
                icon={<ReceiptIcon />}
                title="Nenhuma despesa com estes filtros"
                action={
                    <Button variant="secondary" onClick={filters.clear}>
                        Limpar filtros
                    </Button>
                }
            />
        );
    }
    return (
        <EmptyState
            icon={<ReceiptIcon />}
            title="Nenhuma despesa registrada"
            action={onCreate && <Button onClick={onCreate}>Registrar despesa</Button>}
        >
            Custas, certidões e deslocamentos ficam aqui até o reembolso.
        </EmptyState>
    );
}

function Pages({ page, filters }: { page: ExpensesPage; filters: Filters }) {
    const { page: current, per_page: size, total } = page;
    const address = (to: number) => {
        const chosen = Object.entries(filters.values).filter(([, value]) => value !== '');
        return `${EXPENSES_URL}?${new URLSearchParams([...chosen, ['page', String(to)]])}`;
    };
    return (
        <Pager
            label="Páginas de despesas"
            page={current}
            lastPage={Math.ceil(total / size)}
            href={address}
            summary={`${(current - 1) * size + 1} a ${Math.min(current * size, total)} de ${total}`}
        />
    );
}

type ActionsProps = { page: ExpensesPage; onTask: (task: OpenExpenseTask) => void };

function Actions({ page, onTask }: ActionsProps) {
    const charge = page.can_manage && page.expenses.some(isChargeable);
    return (
        <>
            {charge && (
                <Menu
                    label="Mais ações"
                    trigger={<Button variant="secondary">Mais</Button>}
                    items={[{ label: 'Cobrar despesas do cliente', onSelect: () => onTask({ task: 'charge' }) }]}
                />
            )}
            {page.can_log && <Button onClick={() => onTask({ task: 'new' })}>Registrar despesa</Button>}
        </>
    );
}

type ListProps = { page: ExpensesPage; filters: Filters; ofCase: number | null; onTask: ActionsProps['onTask'] };

function List({ page, filters, ofCase, onTask }: ListProps) {
    const { expenses, accounts, can_manage: canManage, can_log: canLog } = page;
    if (expenses.length === 0) {
        return <NoExpenses filters={filters} onCreate={canLog ? () => onTask({ task: 'new' }) : undefined} />;
    }
    return (
        <>
            <ExpensesTable
                {...{ expenses, accounts, canManage, canLog }}
                showCase={ofCase === null}
                onTask={(task, { id }) => onTask({ task, id })}
            />
            <Pages page={page} filters={filters} />
        </>
    );
}

export default function Expenses(page: ExpensesPage) {
    const [open, setOpen] = useState<OpenExpenseTask>(null);
    const { canView } = useFinanceAccess();
    const filters = useExpenseFilters();
    /* The same list, inside the case it is about: there the case is not a choice. */
    const ofCase = usePage().url.startsWith('/erp/juridico/cases/') ? page.case_id : null;
    const title = ofCase === null ? 'Despesas de processos' : 'Despesas do processo';
    const elsewhere = ofCase === null && (filters.active || page.page > 1);
    return (
        <ErpLayout
            firmName={page.firm.name}
            title={title}
            description={expensesSummary(page, ofCase !== null)}
            actions={<Actions page={page} onTask={setOpen} />}
        >
            <Head title={`${title} · ActaZ`} />
            {ofCase !== null && <CaseTabs caseId={ofCase} current="despesas" showExpenses showFees={canView} />}
            <div className="space-y-6">
                {ofCase === null && <ExpensesFilterBar filters={filters} page={page} />}
                <List page={page} filters={filters} ofCase={ofCase} onTask={setOpen} />
            </div>
            <ExpenseDialogs
                open={open}
                page={page}
                caseId={ofCase}
                onClose={() => setOpen(null)}
                showNew={elsewhere ? filters.clear : undefined}
            />
        </ErpLayout>
    );
}
