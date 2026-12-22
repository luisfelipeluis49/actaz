import type { ReactNode } from 'react';

import { cn } from './cn';

/** A list with nothing in it: says why, and what to do next. */
export function EmptyState({
    title,
    icon,
    action,
    className,
    children,
}: {
    title?: ReactNode;
    /** A 20 px line icon of what the list holds. */
    icon?: ReactNode;
    action?: ReactNode;
    className?: string;
    children?: ReactNode;
}) {
    return (
        <div
            className={cn(
                'flex flex-col items-center gap-3 rounded-card border border-border bg-surface px-6 py-12 text-center shadow-elev-1',
                className,
            )}
        >
            {icon && (
                <span
                    aria-hidden="true"
                    className="grid size-11 place-items-center rounded-full bg-surface-subtle text-foreground-muted"
                >
                    {icon}
                </span>
            )}
            <div className="max-w-md space-y-1">
                {title && <p className="font-semibold text-foreground">{title}</p>}
                {children && <div className="text-sm leading-relaxed text-foreground-muted">{children}</div>}
            </div>
            {action}
        </div>
    );
}
