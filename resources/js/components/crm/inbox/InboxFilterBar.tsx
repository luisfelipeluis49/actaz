import { contactSources } from '../../../i18n/crm';
import { inboxText as text } from '../../../i18n/crm-inbox';
import { FilterBar, FilterGroup, type Filters, FilterSelect, FilterToggle, SegmentedLinks, useFilters } from '../../ui';
import { INBOX_PATH, type InboxEntry, type InboxFilterValues, type MemberOption, statusOf } from './types';

const LISTS: { status: InboxEntry['status']; label: string }[] = [
    { status: 'pending', label: text.pendingList },
    { status: 'handled', label: text.handledList },
];

const channels = Object.entries(contactSources).map(([value, label]) => ({ value, label }));

export function useInboxFilters(filters: InboxFilterValues): Filters {
    const { canal, atribuido, duplicado, resposta } = filters;
    return useFilters(
        INBOX_PATH,
        { canal, atribuido, duplicado: duplicado && '1', resposta: resposta && '1' },
        { fixed: { status: statusOf(filters) } },
    );
}

function listHref(status: string, values: Filters['values']): string {
    const chosen = Object.entries({ status, ...values }).filter(([, value]) => value !== '');
    return `${INBOX_PATH}?${new URLSearchParams(chosen)}`;
}

type BarProps = { filters: Filters; status: InboxEntry['status']; members: MemberOption[] };

export function InboxFilterBar({ filters, status, members }: BarProps) {
    const people = [
        { value: 'me', label: text.mine },
        { value: 'unassigned', label: text.unassigned },
        ...members.map(({ user_id, name }) => ({ value: String(user_id), label: name })),
    ];
    const lists = LISTS.map((list) => ({
        href: listHref(list.status, filters.values),
        label: list.label,
        current: list.status === status,
    }));
    return (
        <FilterBar
            label={text.filters}
            filters={filters}
            end={<SegmentedLinks label={text.lists} name="inbox-lists" items={lists} />}
        >
            <FilterGroup>
                <FilterSelect name="canal" label={text.channel} empty={text.allChannels} options={channels} />
                <FilterSelect name="atribuido" label={text.responsible} empty={text.everyone} options={people} />
            </FilterGroup>
            {status === 'pending' && <FilterToggle name="resposta" label={text.replies} value="1" />}
            <FilterToggle name="duplicado" label={text.duplicates} value="1" />
        </FilterBar>
    );
}
