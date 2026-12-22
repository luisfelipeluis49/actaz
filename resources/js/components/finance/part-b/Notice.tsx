import type { ReactNode } from 'react';

import { cn } from '../../ui';

export { Notice, type NoticeTone } from '../../ui';

/** Serif page heading used by Finance/Timesheets screens. */
export function PageTitle({ children, className, id }: { children: ReactNode; className?: string; id?: string }) {
    return (
        <h1 id={id} className={cn('font-serif text-3xl leading-tight text-foreground', className)}>
            {children}
        </h1>
    );
}

/** Small label of a group inside a card. */
export function SectionLabel({ children, className }: { children: ReactNode; className?: string }) {
    return <h3 className={cn('text-xs font-semibold text-foreground-muted', className)}>{children}</h3>;
}
