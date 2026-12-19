import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { Notice } from '../../../components/finance/part-b/Notice';
import {
    FilterPanel,
    LineSection,
    PaginationLinks,
    SummaryPanel,
    UploadPanel,
} from '../../../components/finance/part-b/ReconciliationPanels';
import { HistoryTable, PendingTable } from '../../../components/finance/part-b/ReconciliationRows';
import type {
    Account,
    Category,
    Pagination,
    ReconciliationSummary,
    StatementLine,
} from '../../../components/finance/part-b/reconciliation-types';
import ErpLayout from '../../../layouts/ErpLayout';
import { reconciliationText as text } from '../../../i18n/finance-reconciliation';

type Props = {
    firm: { name: string };
    accounts: Account[];
    categories: Category[];
    selected_account_id: number | null;
    filters: { from: string; until: string };
    pending_lines: StatementLine[];
    reconciled_lines: StatementLine[];
    ignored_lines: StatementLine[];
    pending_pagination: Pagination;
    reconciled_pagination: Pagination;
    ignored_pagination: Pagination;
    summary: ReconciliationSummary | null;
    can_manage: boolean;
};

function useReconciliationControls(selectedAccountId: number | null, filters: Props['filters']) {
    const upload = useForm<{ account_id: number; statement: File | null }>({
        account_id: selectedAccountId ?? 0,
        statement: null,
    });
    const [selectedAccount, setSelectedAccount] = useState(selectedAccountId ?? 0);
    const [from, setFrom] = useState(filters.from);
    const [until, setUntil] = useState(filters.until);

    function submitUpload(event: FormEvent) {
        event.preventDefault();
        upload.post('/erp/financeiro/conciliacao/importacoes', { forceFormData: true });
    }
    function submitFilters(event: FormEvent) {
        event.preventDefault();
        router.get(
            '/erp/financeiro/conciliacao',
            { account_id: selectedAccount || undefined, from, until },
            { preserveState: true },
        );
    }
    function onAccount(id: number) {
        setSelectedAccount(id);
        upload.setData('account_id', id);
    }
    const filterProps = { selectedAccount, onAccount, from, setFrom, until, setUntil, onSubmit: submitFilters };
    return { upload, submitUpload, filterProps };
}

function PageNotices({ hasAccounts }: { hasAccounts: boolean }) {
    const page = usePage<{ status?: string }>();
    return (
        <>
            {typeof page.props.status === 'string' && (
                <Notice role="status" tone="success">
                    {page.props.status}
                </Notice>
            )}
            {!hasAccounts && (
                <Notice role="status" tone="warning">
                    {text.noAccounts}
                </Notice>
            )}
        </>
    );
}

function LineSections(props: Props) {
    const { selected_account_id: accountId, filters, can_manage: canManage } = props;
    const pager = { accountId, from: filters.from, until: filters.until };
    return (
        <>
            <LineSection title={text.pending} label={text.pending}>
                <PendingTable lines={props.pending_lines} categories={props.categories} canManage={canManage} />
                <PaginationLinks pagination={props.pending_pagination} kind="pending_page" {...pager} />
            </LineSection>
            <LineSection title={text.reconciled} label={text.reconciled}>
                <HistoryTable lines={props.reconciled_lines} ignored={false} canManage={canManage} />
                <PaginationLinks pagination={props.reconciled_pagination} kind="reconciled_page" {...pager} />
            </LineSection>
            <LineSection title={text.ignored} label={text.ignored}>
                <HistoryTable lines={props.ignored_lines} ignored canManage={canManage} />
                <PaginationLinks pagination={props.ignored_pagination} kind="ignored_page" {...pager} />
            </LineSection>
        </>
    );
}

export default function FinanceReconciliation(props: Props) {
    const { firm, accounts, selected_account_id, filters, summary, can_manage } = props;
    const { upload, submitUpload, filterProps } = useReconciliationControls(selected_account_id, filters);
    return (
        <ErpLayout firmName={firm.name} title={text.title} compact>
            <Head title={`${text.title} · ActaZ`} />
            <main className="mx-auto max-w-7xl space-y-7">
                <p>
                    <Link
                        className="ax-focus-ring rounded-control text-sm font-medium text-primary underline"
                        href="/erp/financeiro"
                    >
                        {text.back}
                    </Link>
                </p>
                <PageNotices hasAccounts={accounts.length > 0} />
                <FilterPanel accounts={accounts} {...filterProps} />
                {can_manage && <UploadPanel accounts={accounts} upload={upload} onSubmit={submitUpload} />}
                <SummaryPanel summary={summary} />
                <LineSections {...props} />
            </main>
        </ErpLayout>
    );
}
