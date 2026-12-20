import { Link, router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { FILING_BASE, filingText as t } from '../../../i18n/filingPackages';
import { Button, buttonClasses, Card, FormField, Select } from '../../ui';
import type { CaseCandidate, OptionItem, PackageFilters } from './types';

export function caseOptionLabel(candidate: CaseCandidate): string {
    return candidate.case_number ? `${candidate.title} — ${candidate.case_number}` : candidate.title;
}

export function filterUrl(status: string, caseId: string): string {
    const params = new URLSearchParams();
    if (status) params.set('status', status);
    if (caseId) params.set('case_id', caseId);
    const query = params.toString();
    return query ? `${FILING_BASE}?${query}` : FILING_BASE;
}

type FilterProps = { filters: PackageFilters; statuses: OptionItem[]; cases: CaseCandidate[] };

function useFilterState(filters: PackageFilters) {
    const [status, setStatus] = useState(filters.status ?? '');
    const [caseId, setCaseId] = useState(filters.case_id ? String(filters.case_id) : '');
    const submit = (event: FormEvent) => {
        event.preventDefault();
        router.visit(filterUrl(status, caseId), { preserveScroll: true });
    };
    return { status, setStatus, caseId, setCaseId, submit };
}

/** Status and case filters, applied on submit (no navigation on change, WCAG 3.2.2). */
export default function PackagesFilters({ filters, statuses, cases }: FilterProps) {
    const state = useFilterState(filters);
    const caseOptions = cases.map((c) => ({ value: String(c.id), label: caseOptionLabel(c) }));
    return (
        <Card className="mb-6 p-4">
            <form onSubmit={state.submit} aria-label={t.filters.legend} className="flex flex-wrap items-end gap-3">
                <FormField id="filter-status" label={t.filters.status} className="min-w-48 flex-1">
                    <Select
                        name="status"
                        value={state.status}
                        onChange={(event) => state.setStatus(event.target.value)}
                        placeholder={t.filters.allStatuses}
                        options={statuses}
                    />
                </FormField>
                <FormField id="filter-case" label={t.filters.case} className="min-w-64 flex-[2]">
                    <Select
                        name="case_id"
                        value={state.caseId}
                        onChange={(event) => state.setCaseId(event.target.value)}
                        placeholder={t.filters.allCases}
                        options={caseOptions}
                    />
                </FormField>
                <Button type="submit" variant="secondary">
                    {t.filters.apply}
                </Button>
                <Link href={FILING_BASE} className={buttonClasses('ghost')}>
                    {t.filters.clear}
                </Link>
            </form>
        </Card>
    );
}
