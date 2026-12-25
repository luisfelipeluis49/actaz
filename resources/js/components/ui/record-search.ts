import { useEffect, useState, useSyncExternalStore } from 'react';

import { normalizeSearch } from './command-filter';

export type RecordKind = 'case' | 'contact' | 'city';

export type RecordOption = {
    id: number;
    label: string;
    /** What tells two records with the same name apart: case number, client, e-mail. */
    detail?: string | null;
    is_sealed?: boolean;
};

const ADDRESSES: Record<RecordKind, string> = {
    case: '/erp/opcoes/processos',
    contact: '/erp/opcoes/contatos',
    city: '/erp/opcoes/municipios',
};

/** Typing asks the server when it pauses. */
const TYPING_MS = 250;
export const MIN_LETTERS = 2;
const MAX_OPTIONS = 8;

type State = 'waiting' | 'ready' | 'denied' | 'missing' | 'failed';
type Answer = { state: State; options: RecordOption[] };

/** Kinds the server has no search for: their pickers are plain number fields. */
const missing = new Set<RecordKind>();
const listeners = new Set<() => void>();
/** The latest records of each kind, shown at once the next time a picker opens. */
const recents = new Map<RecordKind, RecordOption[]>();

function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => void listeners.delete(listener);
}

export function useSearchMissing(kind: RecordKind): boolean {
    return useSyncExternalStore(
        subscribe,
        () => missing.has(kind),
        () => false,
    );
}

/** The label of the field around a picker: it says "(ID)" when the person has to type a number. */
export function useRecordLabel(kind: RecordKind, label: string): string {
    return useSearchMissing(kind) ? `${label} (ID)` : label;
}

function stateOf(response: Response): State {
    if (response.status === 403) return 'denied';
    const isJson = response.headers.get('content-type')?.includes('json') ?? false;
    if (response.status === 404 || (response.ok && !isJson)) return 'missing';
    return response.ok ? 'ready' : 'failed';
}

async function ask(kind: RecordKind, query: string, signal: AbortSignal): Promise<Answer> {
    const response = await fetch(`${ADDRESSES[kind]}?${new URLSearchParams({ q: query })}`, {
        credentials: 'same-origin',
        headers: { Accept: 'application/json' },
        signal,
    });
    const state = stateOf(response);
    if (state !== 'ready') return { state, options: [] };
    const { options } = (await response.json()) as { options: RecordOption[] };
    return { state, options: options.slice(0, MAX_OPTIONS) };
}

function remember(kind: RecordKind, query: string, { state, options }: Answer) {
    if (state === 'ready' && query === '') recents.set(kind, options);
    if (state !== 'missing') return;
    missing.add(kind);
    listeners.forEach((listener) => listener());
}

/** What the server is asked for: nothing (the recent ones) until there are enough letters. */
export function queryOf(text: string): string {
    const query = text.trim();
    return query.length >= MIN_LETTERS ? query : '';
}

/**
 * The records that match the text. Asks once as the field appears, so the recent ones are ready (and
 * a missing search is known) before anyone types. While the text is newer than the answer, `pending`
 * is true and the last results stay.
 */
export function useRecordSearch(kind: RecordKind, typed: string, open: boolean) {
    const text = typed.trim();
    const known = recents.get(kind);
    const [answer, setAnswer] = useState<Answer & { text: string | null }>({
        text: known ? '' : null,
        state: known ? 'ready' : 'waiting',
        options: known ?? [],
    });
    useEffect(() => {
        const query = queryOf(text);
        const controller = new AbortController();
        const settle = (next: Answer) => {
            if (controller.signal.aborted) return;
            remember(kind, query, next);
            setAnswer({ ...next, text });
        };
        const run = () => {
            const cached = query === '' ? recents.get(kind) : undefined;
            if (cached) settle({ state: 'ready', options: cached });
            if (cached && !open) return;
            ask(kind, query, controller.signal).then(settle, () => settle({ state: 'failed', options: [] }));
        };
        const timer = text === '' ? undefined : window.setTimeout(run, TYPING_MS);
        if (text === '') run();
        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [kind, text, open]);
    return { ...answer, recent: queryOf(answer.text ?? '') === '', pending: answer.text !== text };
}

/** A text cut around the typed part, found without accents or case: [before, match, after]. */
export function splitMatch(text: string, typed: string): [string, string, string] {
    const wanted = normalizeSearch(typed);
    const letters = Array.from(text);
    const places: number[] = [];
    let plain = '';
    letters.forEach((letter, i) => {
        const bare = /\s/.test(letter) ? ' ' : normalizeSearch(letter);
        plain += bare;
        for (let n = 0; n < bare.length; n += 1) places.push(i);
    });
    const at = wanted === '' ? -1 : plain.indexOf(wanted);
    if (at < 0) return [text, '', ''];
    const [start, end] = [places[at], places[at + wanted.length - 1] + 1];
    return [letters.slice(0, start).join(''), letters.slice(start, end).join(''), letters.slice(end).join('')];
}
