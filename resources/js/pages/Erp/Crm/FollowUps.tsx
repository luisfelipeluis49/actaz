import { Head } from '@inertiajs/react';

import { today } from '../../../components/crm/dates';
import { FollowUpList } from '../../../components/crm/followups/FollowUpList';
import { type FollowUp, isOpen } from '../../../components/crm/followups/types';
import { useFollowUpAnswers } from '../../../components/crm/followups/useFollowUpAnswers';
import { CrmIcon } from '../../../components/crm/icons';
import Pagination, { type PaginatorLink } from '../../../components/erp/Pagination';
import {
    EmptyState,
    FilterBar,
    FilterGroup,
    type Filters,
    FilterSelect,
    Notice,
    SegmentedLinks,
    useFilters,
} from '../../../components/ui';
import { followUpResponsibleFilters, followUpText as text } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    follow_ups: { data: FollowUp[]; links: PaginatorLink[]; total: number };
    filters: { status: string; responsible: string };
    view_all: boolean;
    members: { id: number; name: string }[];
}

const PATH = '/erp/crm/follow-ups';
const RESULTS = 'follow-up-results';

/** Open follow-ups are one list; the address may still ask for only the due or the scheduled ones. */
const LISTS = [
    { status: 'open', label: text.openList, includes: ['open', 'due', 'pending'] },
    { status: 'done', label: text.doneList, includes: ['done'] },
    { status: 'cancelled', label: text.cancelledList, includes: ['cancelled'] },
];

function summaryOf({ data, total }: Props['follow_ups'], status: string): string {
    if (!LISTS[0].includes.includes(status)) return text.endedSummary(total);
    const now = today();
    const complete = data.length === total;
    const late = data.filter((row) => isOpen(row) && row.due_on < now).length;
    const due = data.filter((row) => isOpen(row) && row.due_on === now).length;
    return text.openSummary(total, complete ? late : 0, complete ? due : 0);
}

function listHref(status: string, responsible: string): string {
    const query = new URLSearchParams();
    if (status !== 'open') query.set('status', status);
    if (responsible) query.set('responsible', responsible);
    const search = query.toString();
    return search ? `${PATH}?${search}` : PATH;
}

type BarProps = Pick<Props, 'filters' | 'view_all' | 'members'> & { state: Filters };

function Bar({ filters, view_all, members, state }: BarProps) {
    const people = [
        ...Object.entries(followUpResponsibleFilters).map(([value, label]) => ({ value, label })),
        ...members.map(({ id, name }) => ({ value: String(id), label: name })),
    ];
    const lists = LISTS.map(({ status, label, includes }) => ({
        href: listHref(status, state.values.responsible),
        label,
        current: includes.includes(filters.status),
    }));
    return (
        <FilterBar
            label={text.filters}
            filters={state}
            end={<SegmentedLinks label={text.statusFilter} name="follow-ups" items={lists} />}
        >
            {view_all && (
                <FilterGroup>
                    <FilterSelect
                        name="responsible"
                        label={text.responsibleFilter}
                        empty={text.everyone}
                        options={people}
                    />
                </FilterGroup>
            )}
        </FilterBar>
    );
}

export default function FollowUps({ firm, follow_ups, filters, view_all, members }: Props) {
    const rows = follow_ups.data;
    const answers = useFollowUpAnswers(rows, RESULTS);
    const state = useFilters(
        PATH,
        { responsible: filters.responsible === 'all' ? '' : filters.responsible },
        { fixed: filters.status === 'open' ? {} : { status: filters.status } },
    );
    return (
        <ErpLayout firmName={firm.name} title={text.title} description={<p>{summaryOf(follow_ups, filters.status)}</p>}>
            <Head title={text.title} />
            <div className="space-y-4">
                <Bar filters={filters} view_all={view_all} members={members} state={state} />
                {answers.error && (
                    <Notice tone="danger" role="alert">
                        {answers.error}
                    </Notice>
                )}
                <div id={RESULTS} tabIndex={-1} className="outline-none">
                    {rows.length === 0 ? (
                        <EmptyState icon={<CrmIcon name="clock" className="size-5" />} title={text.noneTitle}>
                            {view_all ? text.noneHint : text.noneForUser}
                        </EmptyState>
                    ) : (
                        <FollowUpList rows={rows} answers={answers} />
                    )}
                </div>
                {rows.some(isOpen) && (
                    <p className="max-w-3xl text-xs leading-relaxed text-foreground-muted">
                        {text.intro} {text.guidance}
                    </p>
                )}
                <Pagination links={follow_ups.links} />
            </div>
            <p role="status" className="sr-only">
                {answers.notice}
            </p>
        </ErpLayout>
    );
}
