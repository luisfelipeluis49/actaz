import { useEffect, useState } from 'react';

import type { CommandGroup, RemoteResults } from '../../components/ui';
import { searchText } from '../../i18n/search';
import { xsrfToken } from '../../lib/xsrf';

/** The server is not asked for less than this. */
const MIN_LETTERS = 2;
/** Typing asks when it pauses. */
const TYPING_MS = 250;

type Hit = { label: string; detail: string | null; href: string; is_sealed: boolean };
type FoundGroup = { id: string; label: string; items: Hit[] };
type Answer = { text: string; groups: FoundGroup[]; problem: string | null };

async function ask(text: string, signal: AbortSignal): Promise<Answer> {
    const response = await fetch('/erp/busca', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { Accept: 'application/json', 'Content-Type': 'application/json', 'X-XSRF-TOKEN': xsrfToken() },
        body: JSON.stringify({ q: text }),
        signal,
    });
    if (response.status === 429) return { text, groups: [], problem: searchText.tooMany };
    if (!response.ok) return { text, groups: [], problem: searchText.failed };
    const { groups } = (await response.json()) as { groups: FoundGroup[] };
    return { text, groups, problem: null };
}

/** The records as lines of the command menu. */
export function commandGroupsOf(groups: FoundGroup[], navigate: (href: string) => void): CommandGroup[] {
    return groups.map((group) => ({
        id: `achado-${group.id}`,
        label: group.label,
        items: group.items.map((hit) => ({
            id: hit.href,
            label: hit.label,
            detail: [hit.is_sealed ? searchText.sealed : null, hit.detail].filter(Boolean).join(' · ') || undefined,
            onSelect: () => navigate(hit.href),
        })),
    }));
}

/** Cases, contacts and documents that match the text of the command menu. */
export function useServerSearch(typed: string, navigate: (href: string) => void): RemoteResults {
    const text = typed.trim();
    const [answer, setAnswer] = useState<Answer>({ text: '', groups: [], problem: null });
    const asks = text.length >= MIN_LETTERS;
    useEffect(() => {
        if (!asks) return undefined;
        const controller = new AbortController();
        const settle = (next: Answer) => !controller.signal.aborted && setAnswer(next);
        const timer = window.setTimeout(() => {
            ask(text, controller.signal).then(settle, () => settle({ text, groups: [], problem: searchText.failed }));
        }, TYPING_MS);
        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [asks, text]);
    const current = answer.text === text;
    return {
        groups: asks ? commandGroupsOf(answer.groups, navigate) : [],
        pending: asks && !current,
        problem: asks && current ? answer.problem : null,
    };
}
