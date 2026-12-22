import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { buttonClasses, FilterBar, FilterDate, FilterGroup, FilterSearch, FilterSelect, useFilters } from '../../ui';
import type { Filters } from '../../ui';
import type { InvoicingFilters } from './invoicing-types';

const PATH = '/erp/financeiro/faturamento';
const STATUSES = [
    { value: 'rascunho', label: text.draftStatus },
    { value: 'emitida', label: text.issuedStatus },
    { value: 'cancelada', label: text.canceledStatus },
];

export function isFiltered({ status, client_id: client, month }: InvoicingFilters): boolean {
    return Boolean(status || client || month);
}

function csvAddress({ status, client_id: client, month }: InvoicingFilters): string {
    const query = new URLSearchParams({ status: status ?? '', client_id: String(client ?? ''), month: month ?? '' });
    return `${PATH}.csv?${query}`;
}

/**
 * The client number asks the server only on Enter (an unknown number answers 404), and a month only
 * once it is complete. Until then what is typed stays on screen.
 */
function useInvoiceFilters({ status, client_id: client, month }: InvoicingFilters): Filters {
    const kept = useFilters(PATH, { status, client_id: client, month });
    const [draft, setDraft] = useState<Filters['values']>({});
    const forget = (name: string) =>
        setDraft((now) => Object.fromEntries(Object.entries(now).filter(([key]) => key !== name)));
    const set = (name: string, value: string) => {
        if (name === 'month' && value !== '' && !/^\d{4}-\d{2}$/.test(value)) {
            return setDraft((now) => ({ ...now, month: value }));
        }
        forget(name);
        kept.set(name, value);
    };
    const type = (name: string, value: string) => setDraft((now) => ({ ...now, [name]: value.replace(/\D/g, '') }));
    const apply = () => {
        if (draft.client_id !== undefined) set('client_id', draft.client_id);
    };
    const clear = () => {
        setDraft({});
        kept.clear();
    };
    return { ...kept, values: { ...kept.values, ...draft }, set, type, apply, clear };
}

export function InvoiceFilterBar({ filters }: { filters: InvoicingFilters }) {
    const state = useInvoiceFilters(filters);
    const csv = (
        <a className={buttonClasses('secondary')} href={csvAddress(filters)}>
            {text.exportCsv}
        </a>
    );
    return (
        <FilterBar label="Filtrar faturas" filters={state} end={csv}>
            <FilterSearch name="client_id" label={text.clientFilter} placeholder="Nº do cliente (Enter)" />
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
