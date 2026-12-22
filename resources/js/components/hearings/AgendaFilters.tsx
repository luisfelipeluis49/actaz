import { FilterBar, FilterDate, FilterGroup, FilterSelect, useFilters } from '@/components/ui';

import { examinationStatusLabels, hearingStatusLabels, hearingStrings as t } from '../../i18n/hearings';
import type { CaseOption, MemberOption } from './types';

export interface AgendaFilterValues {
    kind: string | null;
    status: string | null;
    responsible_user_id: number | null;
    legal_case_id: number | null;
    from: string | null;
    to: string | null;
}

const KIND_OPTIONS = [
    { value: 'all', label: t.filters.all },
    { value: 'hearing', label: t.filters.hearing },
    { value: 'expert_examination', label: t.filters.examination },
];

const STATUS_OPTIONS = Object.entries({ ...hearingStatusLabels, ...examinationStatusLabels }).map(([value, label]) => ({
    value,
    label,
}));

interface Props {
    filters: AgendaFilterValues;
    cases: CaseOption[];
    members: MemberOption[];
}

function WhoAndWhich({ cases, members }: Pick<Props, 'cases' | 'members'>) {
    const caseOptions = cases.map((c) => ({
        value: String(c.id),
        label: c.case_number ? `${c.case_number} — ${c.title}` : c.title,
    }));
    const people = members.map((m) => ({ value: String(m.id), label: m.name }));
    return (
        <>
            <FilterSelect
                name="responsible_user_id"
                label={t.filters.responsible}
                empty={t.filters.anyone}
                options={people}
            />
            <FilterSelect name="legal_case_id" label={t.filters.case} empty={t.filters.anyCase} options={caseOptions} />
        </>
    );
}

/** Kind, status, responsible, case and period filters for the hearings & examinations agenda (#30). */
export default function AgendaFilters({ filters, cases, members }: Props) {
    const state = useFilters(
        '/erp/juridico/audiencias-pericias',
        { ...filters, kind: filters.kind ?? 'all' },
        { defaults: { kind: 'all' } },
    );
    return (
        <FilterBar label={t.filters.legend} filters={state}>
            <FilterGroup>
                <FilterSelect name="kind" label={t.filters.kind} options={KIND_OPTIONS} />
                <FilterSelect
                    name="status"
                    label={t.filters.status}
                    empty={t.filters.anyStatus}
                    options={STATUS_OPTIONS}
                />
                <WhoAndWhich cases={cases} members={members} />
            </FilterGroup>
            <FilterGroup>
                <FilterDate name="from" label={t.filters.from} />
                <FilterDate name="to" label={t.filters.to} />
            </FilterGroup>
        </FilterBar>
    );
}
