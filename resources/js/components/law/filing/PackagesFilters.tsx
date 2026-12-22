import { FILING_BASE, filingText as t } from '../../../i18n/filingPackages';
import { FilterBar, FilterGroup, FilterSelect, useFilters } from '../../ui';
import type { CaseCandidate, OptionItem, PackageFilters } from './types';

export function caseOptionLabel(candidate: CaseCandidate): string {
    return candidate.case_number ? `${candidate.title} — ${candidate.case_number}` : candidate.title;
}

type FilterProps = { filters: PackageFilters; statuses: OptionItem[]; cases: CaseCandidate[] };

/** Status and case filters, kept in the address and applied as they change. */
export default function PackagesFilters({ filters, statuses, cases }: FilterProps) {
    const state = useFilters(FILING_BASE, { status: filters.status, case_id: filters.case_id });
    const caseOptions = cases.map((c) => ({ value: String(c.id), label: caseOptionLabel(c) }));
    return (
        <FilterBar label={t.filters.legend} filters={state} className="mb-4">
            <FilterGroup>
                <FilterSelect name="status" label={t.filters.status} empty={t.filters.allStatuses} options={statuses} />
                <FilterSelect name="case_id" label={t.filters.case} empty={t.filters.allCases} options={caseOptions} />
            </FilterGroup>
        </FilterBar>
    );
}
