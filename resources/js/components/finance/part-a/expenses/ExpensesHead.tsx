import { usePage } from '@inertiajs/react';

import { SmoothHeight } from '../../../motion';
import { FilterBar, FilterGroup, type Filters, FilterSelect, RecordPicker, useFilters } from '../../../ui';
import { isZero, money, sumCents } from '../../part-b/money';
import {
    type Expense,
    EXPENSES_URL,
    type ExpensesPage,
    isChargeable,
    outstandingCents,
    PAYERS,
    STATUSES,
} from './types';

const countText = (count: number) => (count === 1 ? '1 despesa' : `${count} despesas`);

/** "R$ 8.879,00 em 8 despesas, R$ 3.719,00 a cobrar dos clientes". */
export function expensesSummary({ total, total_cents: cents, expenses }: ExpensesPage, ofCase: boolean): string {
    if (total === 0) return 'Nenhuma despesa registrada';
    const owed = sumCents(expenses.filter(isChargeable).map(outstandingCents));
    /* With more pages the sum of this one would mislead. */
    const known = total <= expenses.length && !isZero(owed);
    const debt = `, ${money(owed)} a cobrar ${ofCase ? 'do cliente' : 'dos clientes'}`;
    return `${money(cents)} em ${countText(total)}${known ? debt : ''}`;
}

/** The server does not send every filter back, so they are read where they are kept: in the address. */
export function useExpenseFilters(): Filters {
    const query = new URLSearchParams(usePage().url.split('?')[1] ?? '');
    const names = ['status', 'funding_state', 'case_id', 'contact_id'];
    return useFilters(EXPENSES_URL, Object.fromEntries(names.map((name) => [name, query.get(name)])));
}

/** The chosen record by the name the rows give it. */
function known(id: string, first: Expense | undefined, field: 'case' | 'contact') {
    const [firstId, label] =
        field === 'case' ? [first?.legal_case_id, first?.case_reference] : [first?.contact_id, first?.contact_name];
    return label && String(firstId) === id ? { id: Number(id), label } : null;
}

export function ExpensesFilterBar({ filters, page }: { filters: Filters; page: ExpensesPage }) {
    const { case_id: legalCase, contact_id: contact } = filters.values;
    const [first] = page.expenses;
    return (
        <SmoothHeight className="[overflow-clip-margin:1.5rem]">
            <FilterBar label="Filtrar despesas" filters={filters} summary={countText(page.total)}>
                <FilterGroup>
                    <FilterSelect name="status" label="Situação" empty="Todas" options={STATUSES} />
                    <FilterSelect name="funding_state" label="Quem pagou" empty="Todos" options={PAYERS} />
                    <RecordPicker
                        kind="case"
                        name="case_id"
                        label="Processo"
                        value={legalCase}
                        onChange={(id) => filters.set('case_id', id)}
                        initial={known(legalCase, first, 'case')}
                    />
                    <RecordPicker
                        kind="contact"
                        name="contact_id"
                        label="Cliente"
                        value={contact}
                        onChange={(id) => filters.set('contact_id', id)}
                        initial={known(contact, first, 'contact')}
                    />
                </FilterGroup>
            </FilterBar>
        </SmoothHeight>
    );
}
