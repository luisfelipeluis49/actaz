import { router } from '@inertiajs/react';
import { useState } from 'react';

import { type Interaction, type InteractionPage, keyOf } from './interactions';

type Pages = Record<number, Interaction[]>;

/** Every page read so far, newest first and each entry once: a save pushes entries to the next page. */
function flatten(pages: Pages): Interaction[] {
    const all = Object.keys(pages)
        .map(Number)
        .sort((a, b) => a - b)
        .flatMap((number) => pages[number]);
    return [...new Map(all.map((entry) => [keyOf(entry), entry])).values()];
}

/** The history as far as the user has read it. */
export function useTimeline(page: InteractionPage) {
    const [seen, setSeen] = useState(page);
    const [pages, setPages] = useState<Pages>({ [page.current_page]: page.data });
    const [last, setLast] = useState(page);
    const [loading, setLoading] = useState(false);
    if (page !== seen) {
        setSeen(page);
        setPages({ ...pages, [page.current_page]: page.data });
        if (page.current_page >= last.current_page) setLast(page);
    }

    const read = (number: number, done?: () => void) =>
        router.reload({
            data: { page: number },
            only: ['interactions'],
            preserveUrl: true,
            onSuccess: done,
            onFinish: () => setLoading(false),
        });

    function readOlder() {
        if (loading) return;
        setLoading(true);
        read(last.current_page + 1);
    }

    /** After a save the first page is new already; an entry may belong to an older one. */
    function refreshOlder(number = 2) {
        if (number <= last.current_page) read(number, () => refreshOlder(number + 1));
    }

    return { entries: flatten(pages), hasOlder: last.next_page_url !== null, loading, readOlder, refreshOlder };
}

export type Timeline = ReturnType<typeof useTimeline>;
