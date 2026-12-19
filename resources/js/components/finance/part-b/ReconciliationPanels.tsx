import { type InertiaFormProps, Link } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { formatFinanceCents } from '../../../i18n/finance-money';
import { reconciliationText as text } from '../../../i18n/finance-reconciliation';
import { Button, Card, CardTitle, FormField, Input, Select } from '../../ui';
import {
    type Account,
    brDate,
    type PageKind,
    type Pagination,
    type ReconciliationSummary,
} from './reconciliation-types';

export type UploadForm = InertiaFormProps<{ account_id: number; statement: File | null }>;

type FilterProps = {
    accounts: Account[];
    selectedAccount: number;
    onAccount: (id: number) => void;
    from: string;
    setFrom: (value: string) => void;
    until: string;
    setUntil: (value: string) => void;
    onSubmit: (event: FormEvent) => void;
};

export function FilterPanel(props: FilterProps) {
    const { accounts, selectedAccount, onAccount, from, setFrom, until, setUntil, onSubmit } = props;
    return (
        <Card as="section" aria-label={text.title} className="p-5">
            <form onSubmit={onSubmit} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <FormField label={text.account} id="account-filter">
                    <Select value={selectedAccount} onChange={(event) => onAccount(Number(event.target.value))}>
                        {accounts.map((account) => (
                            <option key={account.id} value={account.id}>
                                {account.name}
                                {account.active ? '' : ' (inativa)'}
                            </option>
                        ))}
                    </Select>
                </FormField>
                <FormField label={text.from} id="period-from">
                    <Input type="month" required value={from} onChange={(event) => setFrom(event.target.value)} />
                </FormField>
                <FormField label={text.until} id="period-until">
                    <Input type="month" required value={until} onChange={(event) => setUntil(event.target.value)} />
                </FormField>
                <div className="flex items-end">
                    <Button type="submit">{text.filter}</Button>
                </div>
            </form>
        </Card>
    );
}

export function UploadPanel({
    accounts,
    upload,
    onSubmit,
}: {
    accounts: Account[];
    upload: UploadForm;
    onSubmit: (event: FormEvent) => void;
}) {
    const active = accounts.filter((account) => account.active);
    return (
        <Card as="section" aria-labelledby="import-title" className="p-5">
            <CardTitle as="h2" id="import-title">
                {text.uploadTitle}
            </CardTitle>
            <form
                aria-labelledby="import-title"
                onSubmit={onSubmit}
                className="mt-4 grid gap-4 sm:grid-cols-[minmax(0,1fr)_minmax(0,2fr)_auto] sm:items-end"
            >
                <UploadFields active={active} upload={upload} />
                <Button type="submit" disabled={upload.processing || active.length === 0}>
                    {text.upload}
                </Button>
            </form>
        </Card>
    );
}

function UploadFields({ active, upload }: { active: Account[]; upload: UploadForm }) {
    return (
        <>
            <FormField label={text.account} id="import-account">
                <Select
                    required
                    value={upload.data.account_id}
                    onChange={(event) => upload.setData('account_id', Number(event.target.value))}
                    options={active.map((account) => ({ value: String(account.id), label: account.name }))}
                />
            </FormField>
            <FormField label={text.file} id="statement-file" hint={text.csvHelp} error={upload.errors.statement}>
                <Input
                    className="py-1.5"
                    type="file"
                    accept=".ofx,.csv,.xml"
                    required
                    onChange={(event) => upload.setData('statement', event.target.files?.[0] ?? null)}
                />
            </FormField>
        </>
    );
}

function Metric({ label, value }: { label: string; value: ReactNode }) {
    return (
        <div className="rounded-control border border-border bg-surface-subtle p-3">
            <dt className="text-sm text-foreground-muted">{label}</dt>
            <dd className="mt-1 font-serif text-xl text-foreground tabular-nums">{value}</dd>
        </div>
    );
}

const cents = (value: string | null) => (value === null ? '—' : formatFinanceCents(value));

function SummaryMetrics({ summary }: { summary: ReconciliationSummary }) {
    const date = summary.statement_balance_date;
    return (
        <dl className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
            <Metric label={text.ledger} value={formatFinanceCents(summary.ledger_balance_cents)} />
            <Metric
                label={`${text.statement}${date ? ` em ${brDate(date)}` : ''}`}
                value={cents(summary.statement_balance_cents)}
            />
            {date && summary.statement_ledger_balance_cents !== null && (
                <Metric
                    label={`${text.statementLedger} · ${brDate(date)}`}
                    value={formatFinanceCents(summary.statement_ledger_balance_cents)}
                />
            )}
            <Metric label={text.difference} value={cents(summary.difference_cents)} />
            <Metric label={text.pendingCount} value={summary.pending_count} />
            <Metric label={text.reconciledCount} value={summary.reconciled_count} />
            <Metric label={text.ignoredCount} value={summary.ignored_count} />
            <Metric label={text.unmatchedCount} value={summary.unmatched_entry_count} />
        </dl>
    );
}

export function SummaryPanel({ summary }: { summary: ReconciliationSummary | null }) {
    return (
        <Card as="section" aria-labelledby="summary-title" className="p-5">
            <CardTitle as="h2" id="summary-title">
                {text.summary}
            </CardTitle>
            {summary ? (
                <SummaryMetrics summary={summary} />
            ) : (
                <p className="mt-3 text-sm text-foreground-muted">{text.noAccounts}</p>
            )}
        </Card>
    );
}

export function LineSection({ title, label, children }: { title: string; label: string; children: ReactNode }) {
    return (
        <section aria-labelledby={`${label}-heading`} className="space-y-3">
            <h2 id={`${label}-heading`} className="font-serif text-xl text-foreground">
                {title}
            </h2>
            {children}
        </section>
    );
}

type PaginationProps = {
    pagination: Pagination;
    kind: PageKind;
    accountId: number | null;
    from: string;
    until: string;
};

export function PaginationLinks({ pagination, kind, accountId, from, until }: PaginationProps) {
    if (pagination.last_page < 2) return null;
    const href = (page: number) =>
        `/erp/financeiro/conciliacao?account_id=${accountId ?? ''}&from=${encodeURIComponent(from)}&until=${encodeURIComponent(until)}&${kind}=${page}`;
    const linkClass = 'ax-focus-ring rounded-control text-primary underline';
    return (
        <nav
            aria-label={`${text.status} ${pagination.page} de ${pagination.last_page}`}
            className="flex items-center justify-between py-3 text-sm text-foreground"
        >
            {pagination.page > 1 ? (
                <Link className={linkClass} href={href(pagination.page - 1)}>
                    {text.previousPage}
                </Link>
            ) : (
                <span />
            )}
            <span aria-current="page" className="tabular-nums">
                {pagination.page} / {pagination.last_page}
            </span>
            {pagination.page < pagination.last_page ? (
                <Link className={linkClass} href={href(pagination.page + 1)}>
                    {text.nextPage}
                </Link>
            ) : (
                <span />
            )}
        </nav>
    );
}
