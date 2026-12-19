import { Head, Link } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { collectionText as text } from '../../../i18n/finance-collection';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { Button, Card, FormField, Select, TableBody, TableCell, TableEmpty, TableRow } from '../../../components/ui';
import { MonthRangeFields } from '../../../components/finance/part-a/MonthRangeFields';
import {
    FinanceTable,
    HeadRow,
    linkButton,
    PageHeader,
    rowHeaderClass,
} from '../../../components/finance/part-a/shared';

type Account = { id: number; name: string; active: boolean };
type FlowRow = {
    period: string;
    bucket: string;
    realized_in_cents: string;
    realized_out_cents: string;
    projected_in_cents: string;
    projected_out_cents: string;
    personal_expense_cents: string;
    running_balance_cents: string;
};
type Filters = { from: string; until: string; grouping: string; account_id: number | null };
type Props = { firm: { name: string }; rows: FlowRow[]; accounts: Account[]; filters: Filters };
const money = formatFinanceCents;

function submit(event: FormEvent<HTMLFormElement>) {
    const form = event.currentTarget;
    const from = form.elements.namedItem('from') as HTMLInputElement;
    const until = form.elements.namedItem('until') as HTMLInputElement;
    if (from.value > until.value) {
        event.preventDefault();
        until.setCustomValidity(text.invalidRange);
        until.reportValidity();
    } else until.setCustomValidity('');
}

function CashFlowNav({ query }: { query: URLSearchParams }) {
    return (
        <>
            <Link className={linkButton} href="/erp/financeiro">
                {text.backToFinance}
            </Link>
            <Link className={linkButton} href="/erp/financeiro/inadimplencia">
                {text.aging}
            </Link>
            <Link className={linkButton} href="/erp/financeiro/indices">
                {text.indices}
            </Link>
            <a className={linkButton} href={`/erp/financeiro/fluxo-de-caixa.csv?${query}`}>
                {text.export}
            </a>
        </>
    );
}

function CashFlowSelects({ accounts, filters }: { accounts: Account[]; filters: Filters }) {
    return (
        <>
            <FormField id="cash-group" label={text.grouping}>
                <Select name="grouping" defaultValue={filters.grouping}>
                    <option value="day">{text.day}</option>
                    <option value="week">{text.week}</option>
                    <option value="month">{text.month}</option>
                </Select>
            </FormField>
            <FormField id="cash-account" label={text.account}>
                <Select name="account_id" defaultValue={filters.account_id ?? ''}>
                    <option value="">{text.allAccounts}</option>
                    {accounts.map((account) => (
                        <option key={account.id} value={account.id}>
                            {account.name}
                        </option>
                    ))}
                </Select>
            </FormField>
        </>
    );
}

function CashFlowFilters({ accounts, filters }: { accounts: Account[]; filters: Filters }) {
    return (
        <search>
            <Card className="p-4">
                <form
                    action="/erp/financeiro/fluxo-de-caixa"
                    method="get"
                    onSubmit={submit}
                    aria-label="Filtros de fluxo de caixa"
                    className="flex flex-wrap items-end gap-3"
                >
                    <MonthRangeFields
                        prefix="cash"
                        type="date"
                        from={filters.from}
                        until={filters.until}
                        fromLabel={text.from}
                        untilLabel={text.until}
                    />
                    <CashFlowSelects accounts={accounts} filters={filters} />
                    <Button type="submit" variant="secondary">
                        {text.apply}
                    </Button>
                </form>
            </Card>
        </search>
    );
}

function FlowRowView({ row }: { row: FlowRow }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {row.period}
            </th>
            <TableCell>{row.bucket}</TableCell>
            <TableCell className="tabular-nums">{money(row.realized_in_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(row.realized_out_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(row.projected_in_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(row.projected_out_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(row.personal_expense_cents)}</TableCell>
            <TableCell className="font-semibold tabular-nums">{money(row.running_balance_cents)}</TableCell>
        </TableRow>
    );
}

function CashFlowTable({ rows }: { rows: FlowRow[] }) {
    const columns = [
        text.period,
        text.bucket,
        text.realizedIn,
        text.realizedOut,
        text.projectedIn,
        text.projectedOut,
        text.personal,
        text.balance,
    ];
    return (
        <FinanceTable
            label="Tabela do fluxo de caixa"
            caption="Fluxo de caixa realizado e projetado, valores em reais."
            minWidth="min-w-[980px]"
        >
            <HeadRow labels={columns} />
            <TableBody>
                {rows.map((row, index) => (
                    <FlowRowView key={`${row.period}-${row.bucket}-${index}`} row={row} />
                ))}
                {rows.length === 0 && <TableEmpty colSpan={columns.length}>{text.noRows}</TableEmpty>}
            </TableBody>
        </FinanceTable>
    );
}

export default function CashFlow({ firm, rows, accounts, filters }: Props) {
    const query = new URLSearchParams({ from: filters.from, until: filters.until, grouping: filters.grouping });
    if (filters.account_id) query.set('account_id', String(filters.account_id));
    return (
        <ErpLayout firmName={firm.name} title={text.cashFlow} compact>
            <Head title={`${text.cashFlow} · ActaZ`} />
            <main className="mx-auto max-w-7xl space-y-6 p-2 sm:p-4">
                <PageHeader
                    eyebrow={text.financeSection}
                    title={text.cashFlow}
                    navLabel="Navegação do Financeiro"
                    nav={<CashFlowNav query={query} />}
                >
                    <p className="text-sm text-foreground-muted">{text.cashFlowDescription}</p>
                </PageHeader>
                <CashFlowFilters accounts={accounts} filters={filters} />
                <section aria-label={text.cashFlow}>
                    <CashFlowTable rows={rows} />
                </section>
            </main>
        </ErpLayout>
    );
}
