/** Keeps what did not change: a poll that brings the same data must not redraw anything (#394). */

type Fields = Record<string, unknown>;

const isRecord = (value: unknown): value is Fields => typeof value === 'object' && value !== null;

const idOf = (item: unknown): unknown => (isRecord(item) && 'id' in item ? item.id : undefined);

function keepItems(before: unknown[], after: unknown[]): unknown[] {
    const known = new Map(before.map((item, i) => [idOf(item) ?? i, item]));
    const next = after.map((item, i) => keepSame(known.get(idOf(item) ?? i), item));
    const same = next.length === before.length && next.every((item, i) => item === before[i]);
    return same ? before : next;
}

function keepFields(before: Fields, after: Fields): Fields {
    const names = Object.keys(after);
    const next = Object.fromEntries(names.map((name) => [name, keepSame(before[name], after[name])]));
    const same = names.length === Object.keys(before).length && names.every((name) => next[name] === before[name]);
    return same ? before : next;
}

/** `after` with every part that equals its counterpart in `before` replaced by that very object. */
export function keepSame<T>(before: unknown, after: T): T {
    if (Object.is(before, after)) return after;
    if (Array.isArray(before) && Array.isArray(after)) return keepItems(before, after) as T;
    if (Array.isArray(before) || Array.isArray(after)) return after;
    if (isRecord(before) && isRecord(after)) return keepFields(before, after) as T;
    return after;
}
