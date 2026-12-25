import { Head } from '@inertiajs/react';
import { useState } from 'react';

import { useLocalFilters } from '../../../components/finance/part-b/forms/useLocalFilters';
import type { LedgerPage } from '../../../components/finance/part-b/ledger-types';
import { AccountsPanel } from '../../../components/finance/part-b/ledger/AccountsPanel';
import { CategoriesPanel } from '../../../components/finance/part-b/ledger/CategoriesPanel';
import { EntriesPanel } from '../../../components/finance/part-b/ledger/EntriesPanel';
import {
    LedgerDialogs,
    type LedgerTab,
    type LedgerTask,
} from '../../../components/finance/part-b/ledger/LedgerDialogs';
import {
    AccountTiles,
    LedgerActions,
    ledgerSummary,
    OverdueClientMoney,
} from '../../../components/finance/part-b/ledger/LedgerHead';
import { useFinanceAccess } from '../../../components/finance/part-b/permissions';
import { Tab, TabList, TabPanel, Tabs } from '../../../components/ui';
import { financeText as text } from '../../../i18n/finance';
import ErpLayout from '../../../layouts/ErpLayout';

/** Which tab is in front, which dialog is open, and how one leads to the other. */
function useLedger() {
    const [tab, setTab] = useState<LedgerTab>('entries');
    const [task, setTask] = useState<LedgerTask | null>(null);
    const filters = useLocalFilters({ account: '', category: '', month: '' });
    const close = () => setTask(null);
    const showNew = (where: LedgerTab) => {
        close();
        filters.clear();
        setTab(where);
    };
    const showEntriesOf = (account: number) => {
        filters.clear();
        filters.set('account', String(account));
        setTab('entries');
    };
    return { tab, setTab, task, setTask, filters, close, showNew, showEntriesOf };
}

function Panels({ page, ledger }: { page: LedgerPage; ledger: ReturnType<typeof useLedger> }) {
    const access = useFinanceAccess();
    const { canManage } = access;
    const { tab, setTab, setTask, filters, showEntriesOf } = ledger;
    const create = (task: LedgerTask) => (canManage ? () => setTask(task) : undefined);
    return (
        <Tabs value={tab} onValueChange={(value) => setTab(value as LedgerTab)}>
            <TabList label="Livro financeiro">
                <Tab value="entries">{text.entries}</Tab>
                <Tab value="accounts">Contas</Tab>
                <Tab value="categories">Categorias</Tab>
            </TabList>
            <TabPanel value="entries">
                <EntriesPanel
                    {...page}
                    filters={filters}
                    canManage={canManage}
                    onReverse={(id) => setTask({ reverse: id })}
                    onCreate={create('entry')}
                />
            </TabPanel>
            <TabPanel value="accounts">
                <AccountsPanel
                    accounts={page.accounts}
                    {...access}
                    onEntries={showEntriesOf}
                    onCreate={create('account')}
                    onReceive={(id) => setTask({ receive: id })}
                />
            </TabPanel>
            <TabPanel value="categories">
                <CategoriesPanel
                    categories={page.categories}
                    canManage={canManage}
                    onEdit={(id) => setTask({ edit: id })}
                />
            </TabPanel>
        </Tabs>
    );
}

export default function FinanceIndex(page: LedgerPage) {
    const { firm, accounts, client_fund_overdue_count: overdue } = page;
    const access = useFinanceAccess();
    const ledger = useLedger();
    return (
        <ErpLayout
            firmName={firm.name}
            title={text.title}
            description={ledgerSummary(accounts)}
            actions={<LedgerActions accounts={accounts} {...access} onTask={ledger.setTask} />}
        >
            <Head title={`${text.title} · ActaZ`} />
            <div className="space-y-6">
                <OverdueClientMoney count={overdue} />
                <AccountTiles accounts={accounts} />
                <Panels page={page} ledger={ledger} />
            </div>
            <LedgerDialogs task={ledger.task} page={page} onClose={ledger.close} onAdded={ledger.showNew} />
        </ErpLayout>
    );
}
