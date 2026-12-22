import { type Minutes, minutesIn } from '../kinds';
import type { AgendaItem } from '../types';

/** Pixels an hour takes on the week's ruler. */
export const HOUR = 52;
/** The office day the week always shows; what starts earlier or ends later makes it longer. */
const OFFICE_DAY = { from: 8, to: 18 };
/** The shortest block that still holds a line of text, in minutes. */
const SHORTEST = 30;

export type Hours = { from: number; to: number };
/** An item with its hours, and which of the columns side by side is its own. */
export type Block = Minutes & { item: AgendaItem; column: number; columns: number };

/** The hours the week has to show. */
export function hoursOf(items: AgendaItem[]): Hours {
    const spans = items.map(minutesIn).filter((span) => span !== null);
    return {
        from: Math.min(OFFICE_DAY.from, ...spans.map(({ from }) => Math.floor(from / 60))),
        to: Math.max(OFFICE_DAY.to, ...spans.map(({ to }) => Math.ceil(to / 60))),
    };
}

/** Things at the same time stand side by side, in as many columns as are needed at once. */
export function blocksOf(items: AgendaItem[]): Block[] {
    const spans = items
        .flatMap((item) => {
            const span = minutesIn(item);
            return span ? [{ item, from: span.from, to: Math.max(span.to, span.from + SHORTEST) }] : [];
        })
        .sort((a, b) => a.from - b.from || b.to - a.to);
    const groups: Block[][] = [];
    for (const span of spans) {
        const group = groups.at(-1);
        const together = group?.some(({ to }) => to > span.from) ? group : undefined;
        const taken = (together ?? []).filter(({ to }) => to > span.from).map(({ column }) => column);
        const column = [...taken.keys(), taken.length].find((free) => !taken.includes(free)) ?? 0;
        const block = { ...span, column, columns: 1 };
        if (together) together.push(block);
        else groups.push([block]);
    }
    return groups.flatMap((group) => {
        const columns = Math.max(...group.map(({ column }) => column)) + 1;
        return group.map((block) => ({ ...block, columns }));
    });
}
