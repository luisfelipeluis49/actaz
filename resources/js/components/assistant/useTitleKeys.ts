import { useState } from 'react';

import type { Group } from './runFacts';

/** A group on screen: `first` is the row right under its title. */
export type GroupPlace = { group: Group; first: string };
type Title = GroupPlace & { key: number };

/** The titles of the new groups. One whose group is gone passes to the group its card stands in now. */
function handOver(before: Title[], now: GroupPlace[]): Title[] {
    const gone = before.filter(({ group }) => !now.some((place) => place.group === group));
    let last = Math.max(0, ...before.map(({ key }) => key));
    return now.map((place) => {
        const heir = gone.find(({ first }) => first === place.first);
        const own = before.find(({ group }) => group === place.group);
        const key = (heir ?? own)?.key ?? (last += 1);
        return { ...place, key };
    });
}

/**
 * Which title row each group has. When a card stays where it is and only what it needs has changed,
 * the title over it is the same row with other words: nothing flies over the card.
 */
export function useTitleKeys(places: GroupPlace[]): Map<Group, number> {
    const [titles, setTitles] = useState<Title[]>(() => handOver([], places));
    const isSame = ({ group, first }: Title, i: number) => places[i]?.group === group && places[i]?.first === first;
    const current = titles.length === places.length && titles.every(isSame);
    const next = current ? titles : handOver(titles, places);
    if (!current) setTitles(next);
    return new Map(next.map(({ group, key }) => [group, key]));
}
