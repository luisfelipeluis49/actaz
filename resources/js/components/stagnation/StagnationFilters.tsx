import { FilterBar, FilterGroup, FilterSelect, useFilters } from '@/components/ui';

import { stagnationStrings as t } from '../../i18n/stagnation';

export interface StagnationFilterValues {
    scope: string;
    status: string;
    practice_area: string | null;
}

interface Props {
    filters: StagnationFilterValues;
    practiceAreas: { value: string; label: string }[];
}

const SCOPES = [
    { value: 'mine', label: t.filters.mine },
    { value: 'all', label: t.filters.all },
];

const STATUSES = [
    { value: 'open', label: t.filters.open },
    { value: 'dismissed', label: t.filters.dismissed },
];

/** Scope / status / practice-area filters for the stalled-cases list (#31). */
export default function StagnationFilters({ filters, practiceAreas }: Props) {
    const state = useFilters(
        '/erp/juridico/processos-parados',
        { scope: filters.scope, status: filters.status, practice_area: filters.practice_area },
        { defaults: { scope: 'mine', status: 'open' } },
    );
    return (
        <FilterBar label={t.filters.label} filters={state}>
            <FilterGroup>
                <FilterSelect name="scope" label={t.filters.scope} options={SCOPES} />
                <FilterSelect name="status" label={t.filters.status} options={STATUSES} />
                <FilterSelect
                    name="practice_area"
                    label={t.filters.practiceArea}
                    empty={t.filters.anyArea}
                    options={practiceAreas}
                />
            </FilterGroup>
        </FilterBar>
    );
}
