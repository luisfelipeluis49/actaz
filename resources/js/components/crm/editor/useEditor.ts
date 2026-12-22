import { type RefObject, useEffect, useRef, useState } from 'react';

import { editorText as text } from '../../../i18n/crm-settings';
import { useConfirm } from '../../ui';

type Row = { id: number };

export type Editor<T extends Row> = {
    /** The entry being edited; none while a new one is being written. */
    current: T | undefined;
    isNew: boolean;
    open: (row: T) => void;
    start: () => void;
    /** After a save that created an entry: the one being written becomes it, given the list it is now in. */
    created: (after: T[]) => T | undefined;
    /** The entries to list: a created one waits until it takes the place of the one being written. */
    listed: T[];
    /** Names an entry's row and form, or the ones being written, and keeps the name after the first save. */
    keyOf: (row?: T) => string;
    /** Whether the form on screen has something to lose. */
    unsaved: RefObject<boolean>;
    /** Whether the page has been drawn once, so another entry is news. */
    settled: RefObject<boolean>;
};

/** The new entry being written, and the ids there were when it was started. */
type Draft = { key: string; known: number[] };

/** The entry being written, if any, and the names of the ones that began that way. */
function useNewEntry<T extends Row>(rows: T[]) {
    const [draft, setDraft] = useState<Draft | null>(null);
    const [names, setNames] = useState<Record<number, string>>({});
    const isKnown = ({ id }: Row) => !draft || draft.known.includes(id);
    const start = () => setDraft({ key: `new-${Object.keys(names).length}`, known: rows.map(({ id }) => id) });
    const keyOf = (row?: T) => (row ? (names[row.id] ?? String(row.id)) : (draft?.key ?? ''));

    function born(after: T[]): T | undefined {
        const added = after.find((row) => !isKnown(row));
        if (added && draft) setNames({ ...names, [added.id]: draft.key });
        return added;
    }

    return { isNew: draft !== null, listed: rows.filter(isKnown), start, stop: () => setDraft(null), born, keyOf };
}

/** Which entry of a settings list is open: the first one until another is chosen or a new one is started. */
export function useEditor<T extends Row>(rows: T[]): Editor<T> {
    const { stop, born, isNew, ...fresh } = useNewEntry(rows);
    const [chosen, setChosen] = useState({ id: rows[0]?.id, at: 0 });
    const unsaved = useRef(false);
    const settled = useRef(false);
    useEffect(() => {
        settled.current = true;
    }, []);
    /* One that was removed leaves its place to the next. */
    const current = rows.find(({ id }) => id === chosen.id) ?? rows[Math.min(chosen.at, rows.length - 1)];

    function open(row: T, list = rows) {
        setChosen({ id: row.id, at: list.indexOf(row) });
        stop();
    }

    function created(after: T[]) {
        const added = born(after);
        if (added) open(added, after);
        else stop();
        return added;
    }

    return { ...fresh, current: isNew ? undefined : current, isNew, open, created, unsaved, settled };
}

/** Asks before going somewhere that would lose what was typed. Use it below `ErpLayout`. */
export function useLeave(unsaved: RefObject<boolean>) {
    const confirm = useConfirm();
    return async (go: () => void) => {
        const question = {
            title: text.discardTitle,
            description: text.discardNote,
            confirmLabel: text.discard,
            cancelLabel: text.keepEditing,
            tone: 'danger',
        } as const;
        if (!unsaved.current || (await confirm(question))) go();
    };
}
