import { useState } from 'react';

import type { Filters } from '../../../ui';

/** What is wrong with a period, or null when the server takes it. */
type Rule = (from: string, until: string) => string | null;

/** One date alone is a period too: from it on, or up to it. */
export const inOrder: Rule = (from, until) =>
    from && until && from > until ? 'A data final deve vir depois da inicial.' : null;

/** Both dates, inside the limits of the server. */
export function within({ min, max, refusal }: { min: string; max: string; refusal: string }): Rule {
    return (from, until) => {
        if (!from || !until) return 'Escolha as duas datas.';
        return inOrder(from, until) ?? (from < min || until > max ? refusal : null);
    };
}

/** On its way to 2027 a year is 2, 20 and 202: not yet a mistake to talk about. */
const isTyped = (date: string) => date === '' || date >= '1900';

/**
 * Filters whose `from` and `until` ask the server only when they make a period it accepts. Until then
 * the dates stay on screen as they are typed, and `problem` says what is missing.
 */
export function usePeriod(filters: Filters, problemOf: Rule): { filters: Filters; problem: string | null } {
    const [draft, setDraft] = useState<Filters['values']>({});
    const values = { ...filters.values, ...draft };
    const areTyped = ({ from, until }: Filters['values']) => isTyped(from) && isTyped(until);
    const set = (name: string, value: string) => {
        if (name !== 'from' && name !== 'until') return filters.set(name, value);
        const next = { ...values, [name]: value };
        if (!areTyped(next) || problemOf(next.from, next.until)) return setDraft({ ...draft, [name]: value });
        setDraft({});
        /* The other date may have been waiting too: `type` keeps it, and `set` asks for both. */
        const other = name === 'from' ? 'until' : 'from';
        filters.type(other, next[other]);
        return filters.set(name, value);
    };
    const clear = () => {
        setDraft({});
        filters.clear();
    };
    const waiting = Object.keys(draft).length > 0;
    return {
        filters: { ...filters, values, set, clear, active: filters.active || waiting },
        problem: waiting && areTyped(values) ? problemOf(values.from, values.until) : null,
    };
}
