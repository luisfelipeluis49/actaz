import { Head, Link } from '@inertiajs/react';

import { BillingFilterBar, BillingTiles } from '../../../components/finance/part-b/billing/BillingHead';
import { BillingTable } from '../../../components/finance/part-b/billing/BillingTable';
import { BILLING_URL, INVOICING_URL, toBillCents } from '../../../components/finance/part-b/billing/figures';
import type { BillingPage } from '../../../components/finance/part-b/billing/types';
import { ReceiptIcon } from '../../../components/finance/part-b/icons';
import { money } from '../../../components/finance/part-b/money';
import { useMay } from '../../../components/law/cases/useMay';
import { Pager } from '../../../components/finance/part-b/Pager';
import { Button, buttonClasses, EmptyState, type Filters, useFilters } from '../../../components/ui';
import { caseBillingText as text } from '../../../i18n/caseBilling';
import ErpLayout from '../../../layouts/ErpLayout';

const PAGE_SIZE = 50;

function summaryOf({ listing: { totals }, can_manage: canManage }: BillingPage): string {
    const open = money(totals.open_cents);
    return canManage ? text.summaryToBill(money(toBillCents(totals)), open) : text.summaryOpen(open);
}

function ClearFilters({ filters }: { filters: Filters }) {
    return (
        <Button variant="secondary" onClick={filters.clear}>
            {text.filtered.action}
        </Button>
    );
}

/** No case at all: the next step is the case list, for who may open it. */
function NoCasesYet() {
    const mayList = useMay('law.cases.view');
    const cases = mayList && (
        <Link href="/erp/juridico/processos" className={buttonClasses('primary')}>
            {text.empty.action}
        </Link>
    );
    return (
        <EmptyState icon={<ReceiptIcon />} title={text.empty.title} action={cases}>
            {mayList ? text.empty.body : text.empty.noAccessBody}
        </EmptyState>
    );
}

function NoCases({ page, filters }: { page: BillingPage; filters: Filters }) {
    const { client_id: client, pending, q } = page.filters;
    const clear = <ClearFilters filters={filters} />;
    if (pending && client === null && q === '') {
        return (
            <EmptyState icon={<ReceiptIcon />} title={text.nothingPending.title} action={clear}>
                {text.nothingPending.body}
            </EmptyState>
        );
    }
    if (pending || client !== null || q !== '') {
        return <EmptyState icon={<ReceiptIcon />} title={text.filtered.title} action={clear} />;
    }
    return <NoCasesYet />;
}

function Pages({ page }: { page: BillingPage }) {
    const { page: current, last_page: last, case_count: total } = page.listing;
    const chosen = Object.entries(page.filters).filter(([, value]) => value !== null && value !== '');
    const href = (to: number) => {
        const query = new URLSearchParams(chosen.map(([name, value]) => [name, String(value)]));
        query.set('page', String(to));
        return `${BILLING_URL}?${query}`;
    };
    const first = (current - 1) * PAGE_SIZE + 1;
    const summary = text.pageSummary(first, Math.min(current * PAGE_SIZE, total), total);
    return <Pager label={text.pages} page={current} lastPage={last} href={href} summary={summary} />;
}

export default function CaseBilling(page: BillingPage) {
    const { firm, listing, can_manage: canManage } = page;
    const { client_id, pending, q } = page.filters;
    const filters = useFilters(BILLING_URL, { client_id, pending, q });
    const empty = listing.rows.length === 0 && !listing.restricted && !listing.unassigned;
    const invoicing = (
        <Link href={INVOICING_URL} className={buttonClasses('secondary')}>
            {text.openInvoicing}
        </Link>
    );
    return (
        <ErpLayout firmName={firm.name} title={text.title} description={summaryOf(page)} actions={invoicing}>
            <Head title={`${text.title} · ActaZ`} />
            <div className="space-y-6">
                <BillingTiles {...page} />
                <BillingFilterBar page={page} filters={filters} />
                {empty ? <NoCases page={page} filters={filters} /> : <BillingTable {...page} />}
                <Pages page={page} />
                <p className="max-w-3xl text-xs leading-relaxed text-foreground-muted">
                    {filters.active && `${text.filteredNote} `}
                    {text.note}
                    {!canManage && ` ${text.viewOnlyNote}`}
                </p>
            </div>
        </ErpLayout>
    );
}
