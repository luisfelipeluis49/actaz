import type { ReactNode } from 'react';

export type CommandItem = {
    id: string;
    label: string;
    /** A second, smaller line under the label: what tells two records apart. */
    detail?: string;
    /** Drawn before the label. */
    icon?: ReactNode;
    /** Extra search terms (synonyms, CNJ number, client name…). */
    keywords?: string[];
    /** Right-aligned hint, e.g. a shortcut or area. */
    hint?: string;
    /** Receives the chosen line, still on screen, for whatever grows out of it. */
    onSelect: (line?: HTMLElement) => void;
};

export type CommandGroup = { id: string; label: string; items: CommandItem[] };

/** What the server found for the text typed. It is listed as it comes: the server already matched it. */
export type RemoteResults = {
    groups: CommandGroup[];
    /** An answer for the text now in the field is still on its way. */
    pending: boolean;
    /** Why there is no answer, in words for the person. */
    problem: string | null;
};

/** Lower-case and strip accents, so "acao" finds "Ação" and "prazos" finds "Prazos". */
export function normalizeSearch(text: string): string {
    return text
        .normalize('NFD')
        .replace(/\p{Diacritic}/gu, '')
        .toLowerCase()
        .trim();
}

function matches(item: CommandItem, words: string[]): boolean {
    const haystack = normalizeSearch([item.label, ...(item.keywords ?? [])].join(' '));
    return words.every((word) => haystack.includes(word));
}

/** Groups with only the items that contain every word of the query; empty groups are dropped. */
export function filterCommandGroups(groups: CommandGroup[], query: string): CommandGroup[] {
    const words = normalizeSearch(query).split(/\s+/).filter(Boolean);
    if (words.length === 0) return groups.filter((group) => group.items.length > 0);
    return groups
        .map((group) => ({ ...group, items: group.items.filter((item) => matches(item, words)) }))
        .filter((group) => group.items.length > 0);
}

export function isCommandShortcut(event: { key: string; metaKey: boolean; ctrlKey: boolean }): boolean {
    return (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k';
}

export function resultCountLabel(count: number): string {
    if (count === 0) return 'Nenhum resultado';
    return count === 1 ? '1 resultado' : `${count} resultados`;
}
