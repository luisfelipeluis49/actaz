import type { ReactNode } from 'react';

import { cn } from '../../ui';

export { Notice, type NoticeTone } from '../../ui';

/** Small label of a group inside a card. */
export function SectionLabel({ children, className }: { children: ReactNode; className?: string }) {
    return <h3 className={cn('text-xs font-semibold text-foreground-muted', className)}>{children}</h3>;
}
