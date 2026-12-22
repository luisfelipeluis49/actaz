import { FilterBar, FilterDate, FilterGroup, type Filters, FilterSelect, useFilters } from '../ui';
import { agendaStrings as t } from './strings';
import type { AgendaFilters, Area, CaseOption, MemberOption } from './types';

/** The filters of one agenda; the view and week on screen stay as they are. */
export function useAgendaFilters(path: string, routeArea: Area, filters: AgendaFilters): Filters {
    const { area, assignee, from, to, legal_case_id, view, week } = filters;
    const fixed = Object.fromEntries(
        Object.entries({ view: view === 'board' ? null : view, week }).filter(([, value]) => value),
    ) as Record<string, string>;
    return useFilters(path, { area, assignee, from, to, legal_case_id }, { defaults: { area: routeArea }, fixed });
}

interface Props {
    filters: Filters;
    members: MemberOption[];
    cases: CaseOption[];
    currentUserId: number;
    canViewCases: boolean;
}

export function AgendaFilterBar({ filters, members, cases, currentUserId, canViewCases }: Props) {
    const areas = (Object.keys(t.areas) as Area[]).map((area) => ({ value: area, label: t.areas[area] }));
    const people = members
        .filter((member) => member.id !== currentUserId)
        .map((member) => ({ value: String(member.id), label: member.name }));
    const caseOptions = cases.map(({ id, case_number, title }) => ({ value: String(id), label: case_number ?? title }));
    return (
        <FilterBar label={t.filters.legend} filters={filters}>
            <FilterGroup>
                <FilterSelect
                    name="area"
                    label={t.filters.area}
                    options={[{ value: 'all', label: t.allAreas }, ...areas]}
                />
                <FilterSelect
                    name="assignee"
                    label={t.filters.assignee}
                    empty={t.filters.everyone}
                    options={[{ value: 'me', label: t.filters.mine }, ...people]}
                />
                {canViewCases && (
                    <FilterSelect
                        name="legal_case_id"
                        label={t.filters.case}
                        empty={t.filters.anyCase}
                        options={caseOptions}
                    />
                )}
            </FilterGroup>
            <FilterGroup>
                <FilterDate name="from" label={t.filters.from} />
                <FilterDate name="to" label={t.filters.to} />
            </FilterGroup>
        </FilterBar>
    );
}
