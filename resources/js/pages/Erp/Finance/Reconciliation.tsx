import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { useState, type FormEvent, type ReactNode } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { reconciliationText as text } from '../../../i18n/finance-reconciliation';

type Account = { id: number; name: string; active: boolean };
type Category = { id: number; name: string; active: boolean; nature: string };
type Suggestion = {
    entry_id: number;
    occurred_on: string;
    amount_cents: string;
    direction: string;
    description: string;
    date_distance: number;
    case_reference: string | null;
};
type StatementLine = {
    id: number;
    posted_on: string;
    amount_cents: string;
    memo: string;
    status: string;
    ignored_reason: string | null;
    suggestions: Suggestion[];
    matched_entry_id: number | null;
    matched_entry_description: string | null;
    matched_entry_case_reference: string | null;
};
type Summary = {
    ledger_balance_cents: string;
    statement_ledger_balance_cents: string | null;
    statement_balance_cents: string | null;
    statement_balance_date: string | null;
    difference_cents: string | null;
    pending_count: number;
    reconciled_count: number;
    ignored_count: number;
    unmatched_entry_count: number;
};
type Pagination = { page: number; last_page: number };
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
    summary: Summary | null;
    can_manage: boolean;
};

const control = 'min-h-11 rounded-md border border-slate-300 bg-white px-3 py-2 text-sm';
const button =
    'min-h-11 rounded-md bg-slate-900 px-4 py-2 text-sm font-semibold text-white hover:bg-slate-700 disabled:opacity-50';
const secondary =
    'min-h-11 rounded-md border border-slate-300 px-3 py-2 text-sm font-medium hover:bg-slate-100 disabled:opacity-50';

function TableRegion({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div
            role="region"
            aria-label={label}
            tabIndex={0}
            className="max-w-full overflow-x-auto rounded-lg border border-slate-200 focus-visible:outline-2"
        >
            {children}
        </div>
    );
}

function ScrollTable({ children }: { children: ReactNode }) {
    return <table className="min-w-[760px] w-full divide-y divide-slate-200 text-left text-sm">{children}</table>;
}

function PendingRow({
    line,
    categories,
    canManage,
}: {
    line: StatementLine;
    categories: Category[];
    canManage: boolean;
}) {
    const match = useForm({ entry_id: line.suggestions[0]?.entry_id ?? 0 });
    const create = useForm({ category_id: categories.find((category) => category.active)?.id ?? 0 });
    const ignore = useForm({ reason: '' });
    const activeCategories = categories.filter((category) => category.active);

    function confirm(event: FormEvent) {
        event.preventDefault();
        match.post(`/erp/financeiro/conciliacao/linhas/${line.id}/conciliar`);
    }
    function createEntry(event: FormEvent) {
        event.preventDefault();
        create.post(`/erp/financeiro/conciliacao/linhas/${line.id}/lancamento`);
    }
    function ignoreLine(event: FormEvent) {
        event.preventDefault();
        ignore.post(`/erp/financeiro/conciliacao/linhas/${line.id}/ignorar`);
    }

    return (
        <tr className="align-top">
            <td className="whitespace-nowrap px-3 py-3">{line.posted_on.split('-').reverse().join('/')}</td>
            <td className="max-w-72 px-3 py-3">{line.memo || '—'}</td>
            <td className="whitespace-nowrap px-3 py-3">{formatFinanceCents(line.amount_cents)}</td>
            <td className="min-w-64 px-3 py-3">
                {!canManage ? (
                    <ul className="space-y-2">
                        {line.suggestions.map((suggestion) => (
                            <li key={suggestion.entry_id}>
                                <span className="font-medium">{suggestion.description}</span>
                                {suggestion.case_reference && <span> · {suggestion.case_reference}</span>}
                                <span>
                                    {' '}
                                    · #{suggestion.entry_id} · {suggestion.occurred_on.split('-').reverse().join('/')}
                                </span>
                            </li>
                        ))}
                    </ul>
                ) : line.suggestions.length === 0 ? (
                    <p>{text.noSuggestions}</p>
                ) : (
                    <form
                        aria-label={`${text.match}: ${line.memo || line.id}`}
                        onSubmit={confirm}
                        className="grid gap-2"
                    >
                        <label htmlFor={`match-${line.id}`} className="font-medium">
                            {text.suggestions}
                        </label>
                        <select
                            id={`match-${line.id}`}
                            className={control}
                            required
                            value={match.data.entry_id}
                            onChange={(event) => match.setData('entry_id', Number(event.target.value))}
                        >
                            {line.suggestions.map((suggestion) => (
                                <option key={suggestion.entry_id} value={suggestion.entry_id}>
                                    #{suggestion.entry_id} · {suggestion.occurred_on.split('-').reverse().join('/')} ·{' '}
                                    {formatFinanceCents(suggestion.amount_cents)} · {suggestion.date_distance} dia(s)
                                </option>
                            ))}
                        </select>
                        <button className={secondary} disabled={match.processing}>
                            {text.match}
                        </button>
                    </form>
                )}
            </td>
            <td className="min-w-64 px-3 py-3">
                {canManage && (
                    <>
                        <form
                            aria-label={`${text.createEntry}: ${line.memo || line.id}`}
                            onSubmit={createEntry}
                            className="grid gap-2"
                        >
                            <label htmlFor={`category-${line.id}`} className="font-medium">
                                {text.category}
                            </label>
                            <select
                                id={`category-${line.id}`}
                                className={control}
                                required
                                value={create.data.category_id}
                                onChange={(event) => create.setData('category_id', Number(event.target.value))}
                            >
                                {activeCategories.map((category) => (
                                    <option key={category.id} value={category.id}>
                                        {category.name}
                                    </option>
                                ))}
                            </select>
                            <button className={secondary} disabled={create.processing || activeCategories.length === 0}>
                                {text.createEntry}
                            </button>
                        </form>
                        <form
                            aria-label={`${text.ignore}: ${line.memo || line.id}`}
                            onSubmit={ignoreLine}
                            className="mt-3 grid gap-2"
                        >
                            <label htmlFor={`reason-${line.id}`} className="font-medium">
                                {text.ignoreReason}
                            </label>
                            <input
                                id={`reason-${line.id}`}
                                className={control}
                                maxLength={160}
                                required
                                value={ignore.data.reason}
                                onChange={(event) => ignore.setData('reason', event.target.value)}
                            />
                            {ignore.errors.reason && (
                                <p role="alert" className="text-sm text-red-700">
                                    {ignore.errors.reason}
                                </p>
                            )}
                            <button className={secondary} disabled={ignore.processing}>
                                {text.ignore}
                            </button>
                        </form>
                    </>
                )}
            </td>
        </tr>
    );
}

function HistoryRows({ lines, ignored, canManage }: { lines: StatementLine[]; ignored: boolean; canManage: boolean }) {
    return (
        <tbody className="divide-y divide-slate-200 bg-white">
            {lines.length === 0 ? (
                <tr>
                    <td className="px-3 py-5 text-slate-600" colSpan={5}>
                        {text.noLines}
                    </td>
                </tr>
            ) : (
                lines.map((line) => (
                    <tr key={line.id}>
                        <td className="whitespace-nowrap px-3 py-3">{line.posted_on.split('-').reverse().join('/')}</td>
                        <td className="max-w-72 px-3 py-3">
                            {line.memo || '—'}
                            {ignored && line.ignored_reason && (
                                <p className="mt-1 text-xs text-slate-600">{line.ignored_reason}</p>
                            )}
                        </td>
                        <td className="whitespace-nowrap px-3 py-3">{formatFinanceCents(line.amount_cents)}</td>
                        <td className="px-3 py-3">
                            {ignored ? (
                                text.ignored
                            ) : (
                                <>
                                    {line.matched_entry_description || `#${line.matched_entry_id ?? ''}`}
                                    {line.matched_entry_case_reference && (
                                        <p className="text-xs text-slate-600">{line.matched_entry_case_reference}</p>
                                    )}
                                </>
                            )}
                        </td>
                        <td className="px-3 py-3">
                            {canManage && (
                                <form
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        router.post(
                                            `/erp/financeiro/conciliacao/linhas/${line.id}/${ignored ? 'reativar' : 'desfazer'}`,
                                        );
                                    }}
                                >
                                    <button className={secondary}>{ignored ? text.unignore : text.unmatch}</button>
                                </form>
                            )}
                        </td>
                    </tr>
                ))
            )}
        </tbody>
    );
}

export default function FinanceReconciliation(props: Props) {
    const {
        firm,
        accounts,
        categories,
        selected_account_id,
        filters,
        pending_lines,
        reconciled_lines,
        ignored_lines,
        pending_pagination,
        reconciled_pagination,
        ignored_pagination,
        summary,
        can_manage,
    } = props;
    const upload = useForm<{ account_id: number; statement: File | null }>({
        account_id: selected_account_id ?? 0,
        statement: null,
    });
    const [selectedAccount, setSelectedAccount] = useState(selected_account_id ?? 0);
    const [from, setFrom] = useState(filters.from);
    const [until, setUntil] = useState(filters.until);
    const page = usePage<{ status?: string }>();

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

    return (
        <ErpLayout firmName={firm.name} title={text.title} compact>
            <Head title={`${text.title} · ActaZ`} />
            <main className="mx-auto max-w-7xl space-y-7">
                <p>
                    <Link className="text-sm font-medium underline" href="/erp/financeiro">
                        {text.back}
                    </Link>
                </p>
                {typeof page.props.status === 'string' && (
                    <p role="status" className="rounded-md bg-emerald-50 p-3 text-sm text-emerald-900">
                        {page.props.status}
                    </p>
                )}
                {accounts.length === 0 && (
                    <p role="status" className="rounded-md bg-amber-50 p-3">
                        {text.noAccounts}
                    </p>
                )}
                <section aria-label={text.title} className="rounded-xl border border-slate-200 bg-white p-5">
                    <form onSubmit={submitFilters} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                        <div className="grid gap-1">
                            <label htmlFor="account-filter">{text.account}</label>
                            <select
                                id="account-filter"
                                className={control}
                                value={selectedAccount}
                                onChange={(event) => {
                                    const id = Number(event.target.value);
                                    setSelectedAccount(id);
                                    upload.setData('account_id', id);
                                }}
                            >
                                {accounts.map((account) => (
                                    <option key={account.id} value={account.id}>
                                        {account.name}
                                        {account.active ? '' : ' (inativa)'}
                                    </option>
                                ))}
                            </select>
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="period-from">{text.from}</label>
                            <input
                                id="period-from"
                                className={control}
                                type="month"
                                required
                                value={from}
                                onChange={(event) => setFrom(event.target.value)}
                            />
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="period-until">{text.until}</label>
                            <input
                                id="period-until"
                                className={control}
                                type="month"
                                required
                                value={until}
                                onChange={(event) => setUntil(event.target.value)}
                            />
                        </div>
                        <div className="flex items-end">
                            <button className={button}>{text.filter}</button>
                        </div>
                    </form>
                </section>

                {can_manage && (
                    <section aria-labelledby="import-title" className="rounded-xl border border-slate-200 bg-white p-5">
                        <h2 id="import-title" className="text-lg font-semibold">
                            {text.uploadTitle}
                        </h2>
                        <form
                            aria-labelledby="import-title"
                            onSubmit={submitUpload}
                            className="mt-4 grid gap-4 sm:grid-cols-[minmax(0,1fr)_minmax(0,2fr)_auto] sm:items-end"
                        >
                            <div className="grid gap-1">
                                <label htmlFor="import-account">{text.account}</label>
                                <select
                                    id="import-account"
                                    className={control}
                                    required
                                    value={upload.data.account_id}
                                    onChange={(event) => upload.setData('account_id', Number(event.target.value))}
                                >
                                    {accounts
                                        .filter((account) => account.active)
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name}
                                            </option>
                                        ))}
                                </select>
                            </div>
                            <div className="grid gap-1">
                                <label htmlFor="statement-file">{text.file}</label>
                                <p id="csv-help" className="text-sm text-slate-600">
                                    {text.csvHelp}
                                </p>
                                <input
                                    id="statement-file"
                                    className={control}
                                    type="file"
                                    accept=".ofx,.csv,.xml"
                                    required
                                    aria-describedby="csv-help"
                                    onChange={(event) => upload.setData('statement', event.target.files?.[0] ?? null)}
                                />
                                {upload.errors.statement && (
                                    <p role="alert" className="text-sm text-red-700">
                                        {upload.errors.statement}
                                    </p>
                                )}
                            </div>
                            <button
                                className={button}
                                disabled={upload.processing || accounts.every((account) => !account.active)}
                            >
                                {text.upload}
                            </button>
                        </form>
                    </section>
                )}

                <section aria-labelledby="summary-title" className="rounded-xl border border-slate-200 bg-white p-5">
                    <h2 id="summary-title" className="text-lg font-semibold">
                        {text.summary}
                    </h2>
                    {summary ? (
                        <dl className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                            <Metric label={text.ledger} value={formatFinanceCents(summary.ledger_balance_cents)} />
                            <Metric
                                label={`${text.statement}${summary.statement_balance_date ? ` em ${summary.statement_balance_date.split('-').reverse().join('/')}` : ''}`}
                                value={
                                    summary.statement_balance_cents === null
                                        ? '—'
                                        : formatFinanceCents(summary.statement_balance_cents)
                                }
                            />
                            {summary.statement_balance_date && summary.statement_ledger_balance_cents !== null && (
                                <Metric
                                    label={`${text.statementLedger} · ${summary.statement_balance_date.split('-').reverse().join('/')}`}
                                    value={formatFinanceCents(summary.statement_ledger_balance_cents)}
                                />
                            )}
                            <Metric
                                label={text.difference}
                                value={
                                    summary.difference_cents === null
                                        ? '—'
                                        : formatFinanceCents(summary.difference_cents)
                                }
                            />
                            <Metric label={text.pendingCount} value={summary.pending_count} />
                            <Metric label={text.reconciledCount} value={summary.reconciled_count} />
                            <Metric label={text.ignoredCount} value={summary.ignored_count} />
                            <Metric label={text.unmatchedCount} value={summary.unmatched_entry_count} />
                        </dl>
                    ) : (
                        <p className="mt-3 text-sm text-slate-600">{text.noAccounts}</p>
                    )}
                </section>

                <LineSection title={text.pending} label={text.pending}>
                    <TableRegion label={text.pending}>
                        <ScrollTable>
                            <caption className="sr-only">{text.pending}</caption>
                            <thead className="bg-slate-50">
                                <tr>
                                    {[text.date, text.memo, text.amount, text.suggestions, text.actions].map(
                                        (label) => (
                                            <th key={label} scope="col" className="px-3 py-3 font-semibold">
                                                {label}
                                            </th>
                                        ),
                                    )}
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-slate-200 bg-white">
                                {pending_lines.length === 0 ? (
                                    <tr>
                                        <td colSpan={5} className="px-3 py-5 text-slate-600">
                                            {text.noLines}
                                        </td>
                                    </tr>
                                ) : (
                                    pending_lines.map((line) => (
                                        <PendingRow
                                            key={line.id}
                                            line={line}
                                            categories={categories}
                                            canManage={can_manage}
                                        />
                                    ))
                                )}
                            </tbody>
                        </ScrollTable>
                    </TableRegion>
                    <PaginationLinks
                        pagination={pending_pagination}
                        kind="pending_page"
                        accountId={selected_account_id}
                        from={filters.from}
                        until={filters.until}
                    />
                </LineSection>

                <LineSection title={text.reconciled} label={text.reconciled}>
                    <TableRegion label={text.reconciled}>
                        <ScrollTable>
                            <caption className="sr-only">{text.reconciled}</caption>
                            <thead className="bg-slate-50">
                                <tr>
                                    {[text.date, text.memo, text.amount, text.entry, text.actions].map((label) => (
                                        <th key={label} scope="col" className="px-3 py-3 font-semibold">
                                            {label}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <HistoryRows lines={reconciled_lines} ignored={false} canManage={can_manage} />
                        </ScrollTable>
                    </TableRegion>
                    <PaginationLinks
                        pagination={reconciled_pagination}
                        kind="reconciled_page"
                        accountId={selected_account_id}
                        from={filters.from}
                        until={filters.until}
                    />
                </LineSection>

                <LineSection title={text.ignored} label={text.ignored}>
                    <TableRegion label={text.ignored}>
                        <ScrollTable>
                            <caption className="sr-only">{text.ignored}</caption>
                            <thead className="bg-slate-50">
                                <tr>
                                    {[text.date, text.memo, text.amount, text.status, text.actions].map((label) => (
                                        <th key={label} scope="col" className="px-3 py-3 font-semibold">
                                            {label}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <HistoryRows lines={ignored_lines} ignored canManage={can_manage} />
                        </ScrollTable>
                    </TableRegion>
                    <PaginationLinks
                        pagination={ignored_pagination}
                        kind="ignored_page"
                        accountId={selected_account_id}
                        from={filters.from}
                        until={filters.until}
                    />
                </LineSection>
            </main>
        </ErpLayout>
    );
}

function Metric({ label, value }: { label: string; value: ReactNode }) {
    return (
        <div className="rounded-lg bg-slate-50 p-3">
            <dt className="text-sm text-slate-600">{label}</dt>
            <dd className="mt-1 font-semibold tabular-nums">{value}</dd>
        </div>
    );
}

function LineSection({ title, label, children }: { title: string; label: string; children: ReactNode }) {
    return (
        <section aria-labelledby={`${label}-heading`} className="space-y-3">
            <h2 id={`${label}-heading`} className="text-lg font-semibold">
                {title}
            </h2>
            {children}
        </section>
    );
}

function PaginationLinks({
    pagination,
    kind,
    accountId,
    from,
    until,
}: {
    pagination: Pagination;
    kind: 'pending_page' | 'reconciled_page' | 'ignored_page';
    accountId: number | null;
    from: string;
    until: string;
}) {
    if (pagination.last_page < 2) return null;
    const href = (page: number) =>
        `/erp/financeiro/conciliacao?account_id=${accountId ?? ''}&from=${encodeURIComponent(from)}&until=${encodeURIComponent(until)}&${kind}=${page}`;
    return (
        <nav
            aria-label={`${text.status} ${pagination.page} de ${pagination.last_page}`}
            className="flex items-center justify-between py-3"
        >
            {pagination.page > 1 ? (
                <Link className="underline" href={href(pagination.page - 1)}>
                    {text.previousPage}
                </Link>
            ) : (
                <span />
            )}
            <span aria-current="page">
                {pagination.page} / {pagination.last_page}
            </span>
            {pagination.page < pagination.last_page ? (
                <Link className="underline" href={href(pagination.page + 1)}>
                    {text.nextPage}
                </Link>
            ) : (
                <span />
            )}
        </nav>
    );
}
