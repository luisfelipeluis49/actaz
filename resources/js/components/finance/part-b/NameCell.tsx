import type { ReactNode } from 'react';

import { cn } from '../../ui';

/**
 * A cell that takes its share of the room the others leave, and cuts long words there. A row on its
 * way out is an inert copy whose cells have widths of their own.
 */
export const FLEXIBLE = 'max-w-0 in-[[inert]]:max-w-none';

type Props = {
    share?: string;
    /** Lets the name give up room on a phone, so that the column after it is in sight. */
    narrow?: boolean;
    children: ReactNode;
};

/**
 * The name of a row: what the line is about, and one muted line with its context. It never gets narrower
 * than a few words: on a phone the table scrolls sideways instead.
 */
export function NameCell({ share = 'w-full', narrow, children }: Props) {
    const least = narrow ? 'min-w-32 sm:min-w-48' : 'min-w-48';
    return (
        <th scope="row" className={cn('px-4 py-3 text-left align-middle font-normal', least, share, FLEXIBLE)}>
            {children}
        </th>
    );
}
