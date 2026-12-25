import { funnelText as text, practiceAreas } from '../../../i18n/crm';
import { FilterBar, FilterGroup, type Filters, FilterSearch, FilterSelect, normalizeSearch } from '../../ui';
import type { FunnelCard, OlderOutcomes } from './types';

export const BOARD_FILTERS = ['q', 'responsavel', 'area'];
const UNASSIGNED = 'unassigned';
const areas = Object.entries(practiceAreas).map(([value, label]) => ({ value, label }));

type Filterable = Pick<OlderOutcomes, 'responsible_member_id' | 'practice_area'>;

function fits({ responsavel, area }: Record<string, string>, entry: Filterable) {
    const assigned = entry.responsible_member_id?.toString() ?? UNASSIGNED;
    return (!responsavel || assigned === responsavel) && (!area || entry.practice_area === area);
}

export function filterCards(cards: FunnelCard[], values: Record<string, string>) {
    const wanted = normalizeSearch(values.q);
    const found = (card: FunnelCard) => normalizeSearch(`${card.title} ${card.contact_name}`).includes(wanted);
    return cards.filter((card) => fits(values, card) && (!wanted || found(card)));
}

/** Outcomes too old for the board, per lane. They have no name here, so a search leaves them out. */
export function countOlder(older: OlderOutcomes[], values: Record<string, string>): Map<number, number> {
    const counts = new Map<number, number>();
    if (values.q) return counts;
    for (const entry of older.filter((outcome) => fits(values, outcome))) {
        counts.set(entry.stage_id, (counts.get(entry.stage_id) ?? 0) + entry.count);
    }
    return counts;
}

type Person = { id: number; name: string };

/** The members who may be chosen, and whoever else a won or lost card still names: they left, or changed profile. */
export function peopleOnBoard(members: Person[], cards: FunnelCard[]): Person[] {
    const people = new Map(members.map((member) => [member.id, member]));
    for (const { responsible_member_id: id, responsible_name: name } of cards) {
        if (id && name && !people.has(id)) people.set(id, { id, name });
    }
    return [...people.values()];
}

type BarProps = { filters: Filters; members: Person[]; found: number };

export function FunnelFilterBar({ filters, members, found }: BarProps) {
    const people = members.map(({ id, name }) => ({ value: String(id), label: name }));
    return (
        <FilterBar label={text.filters} filters={filters} summary={filters.active && text.results(found)}>
            <FilterSearch name="q" label={text.search} placeholder={text.searchHint} />
            <FilterGroup>
                <FilterSelect
                    name="responsavel"
                    label={text.responsible}
                    empty={text.allMembers}
                    options={[...people, { value: UNASSIGNED, label: text.unassigned }]}
                />
                <FilterSelect name="area" label={text.practiceArea} empty={text.allAreas} options={areas} />
            </FilterGroup>
        </FilterBar>
    );
}
