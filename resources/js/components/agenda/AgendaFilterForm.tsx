import { Link } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, buttonClasses, Card, FormField, Input, Select } from '../ui';
import { agendaStrings as t } from './strings';
import type { AgendaFilters, Area, CaseOption, MemberOption } from './types';

export interface FilterDraft {
    area: AgendaFilters['area'];
    assignee: string;
    from: string;
    to: string;
    legal_case_id: string;
}

export function initialDraft(filters: AgendaFilters): FilterDraft {
    return {
        area: filters.area,
        assignee: filters.assignee ?? '',
        from: filters.from ?? '',
        to: filters.to ?? '',
        legal_case_id: filters.legal_case_id ? String(filters.legal_case_id) : '',
    };
}

interface Props {
    draft: FilterDraft;
    setDraft: (draft: FilterDraft) => void;
    onSubmit: (event: FormEvent) => void;
    clearHref: string;
    members: MemberOption[];
    cases: CaseOption[];
    currentUserId: number;
    canViewCases: boolean;
}

type FieldProps = Pick<Props, 'draft' | 'setDraft'>;

function AreaFilter({ draft, setDraft }: FieldProps) {
    return (
        <FormField id="filter-area" label={t.filters.area}>
            <Select
                value={draft.area}
                onChange={(e) => setDraft({ ...draft, area: e.target.value as AgendaFilters['area'] })}
            >
                <option value="all">{t.allAreas}</option>
                {(Object.keys(t.areas) as Area[]).map((area) => (
                    <option key={area} value={area}>
                        {t.areas[area]}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

function AssigneeFilter({
    draft,
    setDraft,
    members,
    currentUserId,
}: FieldProps & Pick<Props, 'members' | 'currentUserId'>) {
    return (
        <FormField id="filter-assignee" label={t.filters.assignee}>
            <Select value={draft.assignee} onChange={(e) => setDraft({ ...draft, assignee: e.target.value })}>
                <option value="">{t.filters.everyone}</option>
                <option value="me">{t.filters.mine}</option>
                {members
                    .filter((member) => member.id !== currentUserId)
                    .map((member) => (
                        <option key={member.id} value={member.id}>
                            {member.name}
                        </option>
                    ))}
            </Select>
        </FormField>
    );
}

function DateFilters({ draft, setDraft }: FieldProps) {
    return (
        <>
            <FormField id="filter-from" label={t.filters.from}>
                <Input type="date" value={draft.from} onChange={(e) => setDraft({ ...draft, from: e.target.value })} />
            </FormField>
            <FormField id="filter-to" label={t.filters.to}>
                <Input type="date" value={draft.to} onChange={(e) => setDraft({ ...draft, to: e.target.value })} />
            </FormField>
        </>
    );
}

function CaseFilter({ draft, setDraft, cases }: FieldProps & Pick<Props, 'cases'>) {
    return (
        <FormField id="filter-case" label={t.filters.case}>
            <Select value={draft.legal_case_id} onChange={(e) => setDraft({ ...draft, legal_case_id: e.target.value })}>
                <option value="">{t.filters.anyCase}</option>
                {cases.map((legalCase) => (
                    <option key={legalCase.id} value={legalCase.id}>
                        {legalCase.case_number ?? legalCase.title}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

/** Agenda filters: a dense form, so always on a solid card. */
export function AgendaFilterForm(props: Props) {
    const { draft, setDraft, onSubmit, clearHref } = props;
    return (
        <Card className="p-4">
            <form onSubmit={onSubmit} aria-labelledby="agenda-filters">
                <h2 id="agenda-filters" className="sr-only">
                    {t.filters.legend}
                </h2>
                <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-6">
                    <AreaFilter draft={draft} setDraft={setDraft} />
                    <AssigneeFilter
                        draft={draft}
                        setDraft={setDraft}
                        members={props.members}
                        currentUserId={props.currentUserId}
                    />
                    <DateFilters draft={draft} setDraft={setDraft} />
                    {props.canViewCases && <CaseFilter draft={draft} setDraft={setDraft} cases={props.cases} />}
                    <div className="flex items-end gap-2">
                        <Button type="submit">{t.filters.apply}</Button>
                        <Link href={clearHref} className={buttonClasses('secondary')}>
                            {t.filters.clear}
                        </Link>
                    </div>
                </div>
            </form>
        </Card>
    );
}
