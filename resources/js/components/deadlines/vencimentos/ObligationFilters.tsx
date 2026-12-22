import { vencimentosStrings as t } from '../../../i18n/vencimentos';
import { FilterBar, FilterGroup, type Filters, FilterSelect, useFilters } from '../../ui';
import type { CaseOption, KindOption, Member, ObligationFilters } from './types';

/** `aberta` is what the server lists when no status is asked for. */
export function useObligationFilters(filters: ObligationFilters): Filters {
    return useFilters(
        '/erp/juridico/vencimentos',
        {
            status: filters.status ?? 'aberta',
            kind: filters.kind,
            responsible: filters.responsible,
            case: filters.case,
        },
        { defaults: { status: 'aberta' } },
    );
}

/** The CSV of the filters as currently chosen; the status always goes along. */
export function exportHrefOf({ values }: Filters): string {
    const chosen = Object.entries(values).filter(([, value]) => value !== '');
    return `/erp/juridico/vencimentos/exportar.csv?${new URLSearchParams(chosen).toString()}`;
}

const STATUSES = [
    { value: 'aberta', label: t.filters.open },
    { value: 'todas', label: t.filters.all },
];

function Responsible({ members }: { members: Member[] }) {
    const options = [
        { value: 'me', label: t.filters.me },
        { value: 'none', label: t.filters.none },
        ...members.map((member) => ({ value: String(member.id), label: member.name })),
    ];
    return (
        <FilterSelect
            name="responsible"
            label={t.filters.responsible}
            empty={t.filters.anyResponsible}
            options={options}
        />
    );
}

export function ObligationFilterBar({
    filters,
    kinds,
    members,
    cases,
}: {
    filters: Filters;
    kinds: KindOption[];
    members: Member[];
    cases: CaseOption[];
}) {
    const caseOptions = cases.map((item) => ({ value: String(item.id), label: item.label }));
    return (
        <FilterBar label={t.filters.label} filters={filters}>
            <FilterGroup>
                <FilterSelect name="kind" label={t.filters.kind} empty={t.filters.anyKind} options={kinds} />
                <Responsible members={members} />
                <FilterSelect name="case" label={t.filters.case} empty={t.filters.anyCase} options={caseOptions} />
                <FilterSelect name="status" label={t.filters.status} options={STATUSES} />
            </FilterGroup>
        </FilterBar>
    );
}
