import { Head, Link } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { BankIcon, CheckIcon } from '../../../components/finance/part-b/icons';
import { IgnoredTable, ReconciledTable } from '../../../components/finance/part-b/reconciliation/DoneTables';
import {
    type LineGroup,
    RECONCILIATION_URL,
    type ReconciliationPage,
    type Summary,
    totalOf,
} from '../../../components/finance/part-b/reconciliation/lines';
import { PendingTable } from '../../../components/finance/part-b/reconciliation/PendingTable';
import {
    type OpenTask,
    ReconciliationDialogs,
} from '../../../components/finance/part-b/reconciliation/ReconciliationDialogs';
import {
    BooksNote,
    ReconciliationFilterBar,
    reconciliationSummary,
    ReconciliationTiles,
    useReconciliationFilters,
} from '../../../components/finance/part-b/reconciliation/ReconciliationHead';
import { Pager } from '../../../components/finance/part-b/Pager';
import { Button, buttonClasses, EmptyState, Tab, TabList, TabPanel, Tabs } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

const GROUPS: { value: LineGroup; label: string; empty: string }[] = [
    { value: 'pending', label: 'Pendentes', empty: 'Nenhuma linha espera conciliação' },
    { value: 'reconciled', label: 'Conciliadas', empty: 'Nenhuma linha conciliada ainda' },
    { value: 'ignored', label: 'Ignoradas', empty: 'Nenhuma linha ignorada' },
];

const countOf = (summary: Summary, group: LineGroup) => summary[`${group}_count`];

function GroupPager({ page, group }: { page: ReconciliationPage; group: LineGroup }) {
    const { page: current, last_page: last } = page[`${group}_pagination`];
    const address = (to: number) => {
        const { from, until } = page.filters;
        const chosen = {
            account_id: String(page.selected_account_id ?? ''),
            from,
            until,
            [`${group}_page`]: String(to),
        };
        return `${RECONCILIATION_URL}?${new URLSearchParams(chosen)}`;
    };
    return (
        <Pager
            label={`Páginas das linhas ${GROUPS.find(({ value }) => value === group)?.label.toLowerCase()}`}
            page={current}
            lastPage={last}
            href={address}
            summary={`Página ${current} de ${last}`}
            only={[`${group}_lines`, `${group}_pagination`]}
        />
    );
}

type LinesProps = { page: ReconciliationPage; summary: Summary; onOpen: (task: OpenTask) => void };

function Lines({ page, summary, onOpen }: LinesProps) {
    const { can_manage: canManage } = page;
    const tables: Record<LineGroup, ReactNode> = {
        pending: (
            <PendingTable
                lines={page.pending_lines}
                canManage={canManage}
                onTask={(task, line) => onOpen({ task, line })}
            />
        ),
        reconciled: <ReconciledTable lines={page.reconciled_lines} canManage={canManage} />,
        ignored: <IgnoredTable lines={page.ignored_lines} canManage={canManage} />,
    };
    return (
        <Tabs defaultValue="pending">
            <TabList label="Linhas do extrato">
                {GROUPS.map(({ value, label }) => (
                    <Tab key={value} value={value}>
                        {label}
                        <span className="ml-2 text-xs text-foreground-muted tabular-nums">
                            {countOf(summary, value)}
                        </span>
                    </Tab>
                ))}
            </TabList>
            {GROUPS.map(({ value, empty }) => (
                <TabPanel key={value} value={value} className="space-y-4">
                    {page[`${value}_lines`].length === 0 ? (
                        <EmptyState icon={<CheckIcon />} title={empty} />
                    ) : (
                        tables[value]
                    )}
                    <GroupPager page={page} group={value} />
                </TabPanel>
            ))}
        </Tabs>
    );
}

function NoAccount() {
    return (
        <EmptyState
            icon={<BankIcon />}
            title="Nenhuma conta cadastrada"
            action={
                <Link href="/erp/financeiro" className={buttonClasses('primary')}>
                    Abrir a visão geral
                </Link>
            }
        >
            Cadastre a conta do banco na visão geral para importar o primeiro extrato.
        </EmptyState>
    );
}

export default function FinanceReconciliation(page: ReconciliationPage) {
    const { firm, accounts, summary, filters: months, can_manage: canManage } = page;
    const [open, setOpen] = useState<OpenTask>(null);
    const filters = useReconciliationFilters(page);
    const importButton = canManage && summary && (
        <Button onClick={() => setOpen({ task: 'import' })}>Importar extrato</Button>
    );
    return (
        <ErpLayout
            firmName={firm.name}
            title="Conciliação bancária"
            description={reconciliationSummary(page)}
            actions={importButton}
        >
            <Head title="Conciliação bancária · ActaZ" />
            {summary ? (
                <div className="space-y-6">
                    <ReconciliationFilterBar filters={filters} accounts={accounts} />
                    <ReconciliationTiles summary={summary} filters={months} />
                    {totalOf(summary) === 0 ? (
                        <EmptyState
                            icon={<BankIcon />}
                            title="Nenhuma linha de extrato neste período"
                            action={importButton}
                        >
                            Importe o arquivo do banco para conferir os lançamentos do escritório.
                        </EmptyState>
                    ) : (
                        <Lines page={page} summary={summary} onOpen={setOpen} />
                    )}
                    <BooksNote summary={summary} filters={months} />
                </div>
            ) : (
                <NoAccount />
            )}
            <ReconciliationDialogs open={open} page={page} onClose={() => setOpen(null)} />
        </ErpLayout>
    );
}
