import { legislationText as text } from '../../../i18n/legislation';
import { FilterBar, FilterGroup, FilterSearch, FilterSelect, useFilters } from '../../ui';
import type { FilterOption, LegislationFiltersState } from './types';

export const LEGISLATION_PATH = '/erp/juridico/legislacao';

interface LegislationFiltersProps {
    filters: LegislationFiltersState;
    normTypes: FilterOption[];
    validityStatuses: FilterOption[];
}

/** Free-text search, normative species and validity of the federal corpus, kept in the address. */
export function LegislationFilters({ filters, normTypes, validityStatuses }: LegislationFiltersProps) {
    const { q, norm_type, validity_status } = filters;
    const state = useFilters(LEGISLATION_PATH, { q, norm_type, validity_status });
    const { all } = text.filters;
    return (
        <FilterBar label={text.filters.title} filters={state} className="mb-6">
            <FilterSearch name="q" label={text.filters.search} placeholder={text.filters.searchPlaceholder} />
            <FilterGroup>
                <FilterSelect name="norm_type" label={text.filters.normType} empty={all} options={normTypes} />
                <FilterSelect
                    name="validity_status"
                    label={text.filters.validity}
                    empty={all}
                    options={validityStatuses}
                />
            </FilterGroup>
        </FilterBar>
    );
}
