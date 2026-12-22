import { router } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

export type FilterValue = string | number | boolean | null | undefined;
export type FilterValues = Record<string, string>;

/** Typing applies when it pauses; everything else applies at once. */
const TYPING_MS = 350;

export type FilterOptions = {
    /** Values that mean "no filter" when that is not the empty string: `{ area: 'all' }`. */
    defaults?: FilterValues;
    /** Sent with every request and never cleared: the tab or kind of list on screen. */
    fixed?: FilterValues;
};

export type Filters = {
    values: FilterValues;
    /** A choice, a date or a switch: applies at once. */
    set: (name: string, value: string) => void;
    /** Text: applies when the typing pauses, or on `apply`. */
    type: (name: string, value: string) => void;
    apply: () => void;
    clear: () => void;
    /** Something is filtered, so "Limpar filtros" makes sense. */
    active: boolean;
    isActive: (name: string) => boolean;
};

const asText = (value: FilterValue) => (value === null || value === undefined || value === false ? '' : String(value));

/** Runs what was typed once the typing pauses, unless the person is already leaving the page. */
function useTypingPause() {
    const timer = useRef<number | undefined>(undefined);
    const forget = () => window.clearTimeout(timer.current);
    useEffect(() => {
        const cancel = () => window.clearTimeout(timer.current);
        /* A pending search must not call back someone who is already on the way to another page.
           Asynchronous visits work in the background and take nobody anywhere. */
        const stopListening = router.on('before', ({ detail: { visit } }) => {
            if (!visit.async) cancel();
        });
        return () => {
            cancel();
            stopListening();
        };
    }, []);
    const wait = (run: () => void) => {
        forget();
        timer.current = window.setTimeout(run, TYPING_MS);
    };
    return { wait, forget };
}

/**
 * State of a list's filters, kept in the address so a filtered list can be shared and survives a
 * reload. The page stays mounted: rows arrive and leave where they are (docs/design/design-system.md).
 */
export function useFilters(
    url: string,
    current: Record<string, FilterValue>,
    { defaults = {}, fixed = {} }: FilterOptions = {},
): Filters {
    const start = () => Object.fromEntries(Object.entries(current).map(([name, value]) => [name, asText(value)]));
    const [values, setValues] = useState<FilterValues>(start);
    const latest = useRef(values);
    const typing = useTypingPause();

    const isSet = (name: string, value: string) => value !== '' && value !== defaults[name];
    const visit = () => {
        typing.forget();
        const chosen = Object.entries(latest.current).filter(([name, value]) => isSet(name, value));
        const options = { preserveState: true, preserveScroll: true, replace: true } as const;
        router.get(url, { ...Object.fromEntries(chosen), ...fixed }, options);
    };
    const keep = (next: FilterValues) => {
        latest.current = next;
        setValues(next);
    };
    const set = (name: string, value: string) => {
        keep({ ...latest.current, [name]: value });
        visit();
    };
    const type = (name: string, value: string) => {
        keep({ ...latest.current, [name]: value });
        typing.wait(visit);
    };
    const clear = () => {
        keep(Object.fromEntries(Object.keys(latest.current).map((name) => [name, defaults[name] ?? ''])));
        visit();
    };
    const isActive = (name: string) => isSet(name, values[name] ?? '');
    return { values, set, type, clear, apply: visit, isActive, active: Object.keys(values).some(isActive) };
}
