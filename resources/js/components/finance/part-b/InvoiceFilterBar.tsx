import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { buttonClasses, FilterBar, FilterDate, FilterGroup, FilterSearch, FilterSelect, useFilters } from '../../ui';
import type { Filters } from '../../ui';
import type { InvoicingFilters } from './invoicing-types';

const PATH = '/erp/financeiro/faturamento';
const STATUSES = [
    { value: 'rascunho', label: text.draftStatus },
    { value: 'emitida', label: text.issuedAnyStatus },
    { value: 'aberta', label: text.openStatus },
    { value: 'parcial', label: text.partlyPaidStatus },
    { value: 'vencida', label: text.overdueStatus },
    { value: 'paga', label: text.paidStatus },
    { value: 'cancelada', label: text.canceledStatus },
];

export function isFiltered({ status, client_id: client, q, month }: InvoicingFilters): boolean {
    return Boolean(status || client || q || month);
}

function chosenOf({ status, client_id: client, q, month }: InvoicingFilters): URLSearchParams {
    const chosen = { status, client_id: client === null ? null : String(client), q, month };
    return new URLSearchParams(Object.entries(chosen).flatMap(([name, value]) => (value ? [[name, value]] : [])));
}

/** The address of one page of the list, with its filters. */
export function pageAddress(filters: InvoicingFilters, page: number): string {
    const query = chosenOf(filters);
    query.set('page', String(page));
    return `${PATH}?${query}`;
}

/** A month applies once it is complete. Until then what is typed stays on screen. */
function useInvoiceFilters({ status, client_id: client, q, month }: InvoicingFilters): Filters {
    const kept = useFilters(PATH, { status, client_id: client, q, month });
    const [typedMonth, setTypedMonth] = useState<string | null>(null);
    const set = (name: string, value: string) => {
        if (name === 'month' && value !== '' && !/^\d{4}-\d{2}$/.test(value)) return setTypedMonth(value);
        if (name === 'month') setTypedMonth(null);
        kept.set(name, value);
    };
    const clear = () => {
        setTypedMonth(null);
        kept.clear();
    };
    const values = typedMonth === null ? kept.values : { ...kept.values, month: typedMonth };
    return { ...kept, values, set, clear };
}

export function InvoiceFilterBar({ filters }: { filters: InvoicingFilters }) {
    const state = useInvoiceFilters(filters);
    const csv = (
        <a className={buttonClasses('secondary')} href={`${PATH}.csv?${chosenOf(filters)}`}>
            {text.exportCsv}
        </a>
    );
    return (
        <FilterBar label="Filtrar faturas" filters={state} end={csv}>
            <FilterSearch name="q" label={text.searchFilter} placeholder={text.searchPlaceholder} />
            <FilterGroup>
                <FilterSelect name="status" label={text.statusFilter} empty={text.allStatuses} options={STATUSES} />
                <FilterDate name="month" type="month" label={text.competenceFilter} />
            </FilterGroup>
            {/* Without a submit button, Enter does nothing where the month falls back to a second text input. */}
            <button type="submit" tabIndex={-1} className="sr-only">
                Aplicar filtros
            </button>
        </FilterBar>
    );
}
