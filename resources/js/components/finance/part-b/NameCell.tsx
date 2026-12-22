import type { ReactNode } from 'react';

import { cn } from '../../ui';

/**
 * A cell that takes its share of the room the others leave, and cuts long words there. A row on its
 * way out is an inert copy whose cells have widths of their own.
 */
export const FLEXIBLE = 'max-w-0 in-[[inert]]:max-w-none';

/** The name of a row: what the line is about, and one muted line with its context. */
export function NameCell({ share = 'w-full', children }: { share?: string; children: ReactNode }) {
    return (
        <th scope="row" className={cn('px-4 py-3 text-left align-middle font-normal', share, FLEXIBLE)}>
            {children}
        </th>
    );
}
