import { router } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { legalAuthoritiesText as text } from '../../../i18n/legalAuthorities';
import { Button, Card, FormField, Input, Select } from '../../ui';
import type { AuthorityFiltersState, FilterOption } from './types';

export const AUTHORITIES_PATH = '/erp/juridico/autoridades';

const FILTER_KEYS = ['q', 'court', 'kind', 'validity_status'] as const;

/** Only non-empty filters go in the query string. */
export function filterParams(form: FormData): Record<string, string> {
    const params: Record<string, string> = {};
    for (const key of FILTER_KEYS) {
        const raw = form.get(key);
        const value = typeof raw === 'string' ? raw.trim() : '';
        if (value !== '') params[key] = value;
    }
    return params;
}

function submitFilters(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    router.get(AUTHORITIES_PATH, filterParams(new FormData(event.currentTarget)), { preserveScroll: true });
}

interface AuthorityFiltersProps {
    filters: AuthorityFiltersState;
    courts: string[];
    kinds: FilterOption[];
    validityStatuses: FilterOption[];
}

function FilterSelects({ filters, courts, kinds, validityStatuses }: AuthorityFiltersProps) {
    return (
        <>
            <FormField label={text.filters.court}>
                <Select
                    name="court"
                    defaultValue={filters.court ?? ''}
                    placeholder={text.filters.all}
                    options={courts.map((court) => ({ value: court, label: court }))}
                />
            </FormField>
            <FormField label={text.filters.kind}>
                <Select name="kind" defaultValue={filters.kind ?? ''} placeholder={text.filters.all} options={kinds} />
            </FormField>
            <FormField label={text.filters.validity}>
                <Select
                    name="validity_status"
                    defaultValue={filters.validity_status ?? ''}
                    placeholder={text.filters.allFeminine}
                    options={validityStatuses}
                />
            </FormField>
        </>
    );
}

/** GET filter card for the corpus: free-text search, court, kind and validity. */
export function AuthorityFilters(props: AuthorityFiltersProps) {
    const { filters } = props;
    const formKey = FILTER_KEYS.map((key) => filters[key] ?? '').join('|');
    return (
        <Card as="section" aria-labelledby="authority-filters-title" className="mb-6 p-5">
            <h2 id="authority-filters-title" className="mb-4 text-sm font-semibold text-foreground">
                {text.filters.title}
            </h2>
            <form
                key={formKey}
                role="search"
                method="get"
                action={AUTHORITIES_PATH}
                onSubmit={submitFilters}
                className="grid gap-4 sm:grid-cols-2 lg:grid-cols-[minmax(0,2fr)_repeat(3,minmax(0,1fr))]"
            >
                <FormField label={text.filters.search} className="sm:col-span-2 lg:col-span-1">
                    <Input
                        type="search"
                        name="q"
                        defaultValue={filters.q}
                        placeholder={text.filters.searchPlaceholder}
                    />
                </FormField>
                <FilterSelects {...props} />
                <div className="flex flex-wrap gap-2 sm:col-span-2 lg:col-span-4">
                    <Button type="submit">{text.filters.submit}</Button>
                    <Button type="button" variant="secondary" onClick={() => router.get(AUTHORITIES_PATH)}>
                        {text.filters.clear}
                    </Button>
                </div>
            </form>
        </Card>
    );
}
