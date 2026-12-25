import type { ReactNode } from 'react';

import { cn } from '@/components/ui';

/** One kind of thing the client may see of a case, with how many of them they do. */
export default function PortalGroup({
    title,
    shown,
    className,
    children,
}: {
    title: string;
    /** How many of them the client sees. */
    shown: string;
    className?: string;
    children: ReactNode;
}) {
    return (
        <div className={cn('min-w-0', className)}>
            <h3 className="flex flex-wrap items-baseline justify-between gap-x-4 border-b border-border pb-2 text-[0.8125rem] font-semibold text-foreground">
                {title}
                <span className="font-normal text-foreground-muted">{shown}</span>
            </h3>
            <ul className="divide-y divide-border">{children}</ul>
        </div>
    );
}
