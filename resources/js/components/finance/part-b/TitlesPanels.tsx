import { Link } from '@inertiajs/react';

import { financeText, financeTitleText as titlesText } from '../../../i18n/finance';
import { collectionText as collection } from '../../../i18n/finance-collection';
import { Button, buttonClasses, Card, FormField, Input, Select } from '../../ui';
import { PageTitle } from './Notice';
import { money, type TitleCategory, type TitleFilters, type TitleKind, type TitleTotals } from './titles-types';

const navLink = buttonClasses('secondary', 'lg');

function TitlesNav({ kind, csvQuery }: { kind: TitleKind; csvQuery: string }) {
    return (
        <nav aria-label={titlesText.titleAccounts} className="flex flex-wrap gap-2">
            <Link
                className={navLink}
                href="/erp/financeiro/titulos?kind=pagar"
                aria-current={kind === 'pagar' ? 'page' : undefined}
            >
                {titlesText.payables}
            </Link>
            <Link
                className={navLink}
                href="/erp/financeiro/titulos?kind=receber"
                aria-current={kind === 'receber' ? 'page' : undefined}
            >
                {titlesText.receivables}
            </Link>
            <Link className={navLink} href="/erp/financeiro">
                {titlesText.financialOverview}
            </Link>
            <Link className={navLink} href="/erp/financeiro/fluxo-de-caixa">
                {collection.cashFlow}
            </Link>
            <Link className={navLink} href="/erp/financeiro/inadimplencia">
                {collection.aging}
            </Link>
            <Link className={navLink} href="/erp/financeiro/indices">
                {collection.indices}
            </Link>
            <a className={navLink} href={`/erp/financeiro/titulos.csv?${csvQuery}`}>
                {financeText.exportCsv}
            </a>
        </nav>
    );
}

export function TitlesHeader({ kind, heading, csvQuery }: { kind: TitleKind; heading: string; csvQuery: string }) {
    return (
        <header className="flex flex-wrap items-center justify-between gap-3">
            <div>
                <p className="text-sm text-foreground-muted">{financeText.title}</p>
                <PageTitle>{heading}</PageTitle>
            </div>
            <TitlesNav kind={kind} csvQuery={csvQuery} />
        </header>
    );
}

function Kpi({ label, value }: { label: string; value: string }) {
    return (
        <Card surface="glass" className="p-4">
            <p className="text-sm text-foreground-muted">{label}</p>
            <p className="font-serif text-2xl text-foreground tabular-nums">{value}</p>
        </Card>
    );
}

export function TitlesTotals({ totals }: { totals: TitleTotals }) {
    return (
        <section aria-label={titlesText.periodTotals} className="grid gap-3 sm:grid-cols-3">
            <Kpi label={titlesText.open} value={money(totals.open_cents)} />
            <Kpi label={titlesText.overdue} value={money(totals.overdue_cents)} />
            <Kpi label={titlesText.paidThisMonth} value={money(totals.paid_period_cents)} />
        </section>
    );
}

function StatusFilter({ value }: { value: string | null }) {
    return (
        <FormField label={titlesText.status} id="status">
            <Select name="status" defaultValue={value ?? ''}>
                <option value="">{titlesText.allStatuses}</option>
                <option value="aberto">{titlesText.statusOpen}</option>
                <option value="parcial">{titlesText.statusPartial}</option>
                <option value="quitado">{titlesText.statusPaid}</option>
                <option value="cancelado">{titlesText.statusCancelled}</option>
            </Select>
        </FormField>
    );
}

type FilterProps = { kind: TitleKind; filters: TitleFilters; categories: TitleCategory[] };

function RangeAndCategory({ filters, categories }: Omit<FilterProps, 'kind'>) {
    return (
        <>
            <FormField label={titlesText.dueFrom} id="due-from">
                <Input name="due_from" type="date" defaultValue={filters.due_from ?? ''} />
            </FormField>
            <FormField label={titlesText.dueUntil} id="due-until">
                <Input name="due_until" type="date" defaultValue={filters.due_until ?? ''} />
            </FormField>
            <FormField label={titlesText.category} id="category-filter">
                <Select name="category_id" defaultValue={filters.category_id ?? ''}>
                    <option value="">{titlesText.allCategories}</option>
                    {categories.map((category) => (
                        <option key={category.id} value={category.id}>
                            {category.name}
                        </option>
                    ))}
                </Select>
            </FormField>
        </>
    );
}

export function TitlesFilterForm({ kind, filters, categories }: FilterProps) {
    return (
        <Card>
            <form
                method="get"
                action="/erp/financeiro/titulos"
                className="grid gap-3 p-4 sm:grid-cols-2 lg:grid-cols-6"
            >
                <input type="hidden" name="kind" value={kind} />
                <StatusFilter value={filters.status} />
                <RangeAndCategory filters={filters} categories={categories} />
                <FormField label={titlesText.contactId} id="contact-filter">
                    <Input name="contact_id" type="number" min="1" defaultValue={filters.contact_id ?? ''} />
                </FormField>
                <label className="flex items-center gap-2 self-end pb-2 text-sm text-foreground">
                    <input
                        type="checkbox"
                        className="ax-focus-ring size-4 accent-primary"
                        name="overdue"
                        value="true"
                        defaultChecked={filters.overdue === true}
                    />
                    {titlesText.onlyOverdue}
                </label>
                <Button type="submit" variant="secondary" className="sm:col-span-2 lg:col-span-6">
                    {titlesText.applyFilters}
                </Button>
            </form>
        </Card>
    );
}
