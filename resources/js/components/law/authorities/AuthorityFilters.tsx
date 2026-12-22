import { legalAuthoritiesText as text } from '../../../i18n/legalAuthorities';
import { FilterBar, FilterGroup, FilterSearch, FilterSelect, useFilters } from '../../ui';
import type { AuthorityFiltersState, FilterOption } from './types';

export const AUTHORITIES_PATH = '/erp/juridico/autoridades';

interface AuthorityFiltersProps {
    filters: AuthorityFiltersState;
    courts: string[];
    kinds: FilterOption[];
    validityStatuses: FilterOption[];
}

/** Free-text search, court, kind and validity of the corpus, kept in the address. */
export function AuthorityFilters({ filters, courts, kinds, validityStatuses }: AuthorityFiltersProps) {
    const { q, court, kind, validity_status } = filters;
    const state = useFilters(AUTHORITIES_PATH, { q, court, kind, validity_status });
    const courtOptions = courts.map((value) => ({ value, label: value }));
    const { all, allFeminine } = text.filters;
    return (
        <FilterBar label={text.filters.title} filters={state} className="mb-6">
            <FilterSearch name="q" label={text.filters.search} placeholder={text.filters.searchPlaceholder} />
            <FilterGroup>
                <FilterSelect name="court" label={text.filters.court} empty={all} options={courtOptions} />
                <FilterSelect name="kind" label={text.filters.kind} empty={all} options={kinds} />
                <FilterSelect
                    name="validity_status"
                    label={text.filters.validity}
                    empty={allFeminine}
                    options={validityStatuses}
                />
            </FilterGroup>
        </FilterBar>
    );
}
