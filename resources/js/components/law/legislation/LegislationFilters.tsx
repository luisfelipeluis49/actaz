import { router } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { legislationText as text } from '../../../i18n/legislation';
import { Button, Card, FormField, Input, Select } from '../../ui';
import type { FilterOption, LegislationFiltersState } from './types';

export const LEGISLATION_PATH = '/erp/juridico/legislacao';

const FILTER_KEYS = ['q', 'norm_type', 'validity_status'] as const;

/** Only non-empty filters go in the query string. */
export function legislationFilterParams(form: FormData): Record<string, string> {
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
    router.get(LEGISLATION_PATH, legislationFilterParams(new FormData(event.currentTarget)), {
        preserveScroll: true,
    });
}

interface LegislationFiltersProps {
    filters: LegislationFiltersState;
    normTypes: FilterOption[];
    validityStatuses: FilterOption[];
}

function FilterSelects({ filters, normTypes, validityStatuses }: LegislationFiltersProps) {
    return (
        <>
            <FormField label={text.filters.normType}>
                <Select
                    name="norm_type"
                    defaultValue={filters.norm_type ?? ''}
                    placeholder={text.filters.all}
                    options={normTypes}
                />
            </FormField>
            <FormField label={text.filters.validity}>
                <Select
                    name="validity_status"
                    defaultValue={filters.validity_status ?? ''}
                    placeholder={text.filters.all}
                    options={validityStatuses}
                />
            </FormField>
        </>
    );
}

/** GET filter card for the federal corpus: free-text search, normative species and validity. */
export function LegislationFilters(props: LegislationFiltersProps) {
    const { filters } = props;
    const formKey = FILTER_KEYS.map((key) => filters[key] ?? '').join('|');
    return (
        <Card as="section" aria-labelledby="legislation-filters-title" className="mb-6 p-5">
            <h2 id="legislation-filters-title" className="mb-4 text-sm font-semibold text-foreground">
                {text.filters.title}
            </h2>
            <form
                key={formKey}
                role="search"
                method="get"
                action={LEGISLATION_PATH}
                onSubmit={submitFilters}
                className="grid gap-4 sm:grid-cols-2 lg:grid-cols-[minmax(0,2fr)_repeat(2,minmax(0,1fr))]"
            >
                <FormField label={text.filters.search} className="sm:col-span-2 lg:col-span-1">
                    <Input
                        type="search"
                        name="q"
                        maxLength={200}
                        defaultValue={filters.q}
                        placeholder={text.filters.searchPlaceholder}
                    />
                </FormField>
                <FilterSelects {...props} />
                <div className="flex flex-wrap gap-2 sm:col-span-2 lg:col-span-3">
                    <Button type="submit">{text.filters.submit}</Button>
                    <Button type="button" variant="secondary" onClick={() => router.get(LEGISLATION_PATH)}>
                        {text.filters.clear}
                    </Button>
                </div>
            </form>
        </Card>
    );
}
