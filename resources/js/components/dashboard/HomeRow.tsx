import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { cn } from '../ui';

/** One record in a list of Início: the whole row opens it, and its name becomes the page's title. */
export function HomeRow({
    href,
    title,
    lead,
    detail,
    badge,
    quiet,
}: {
    href: string;
    title: ReactNode;
    /** Before the title: a date block, or the mark of something new. */
    lead?: ReactNode;
    /** One quiet line under the title. */
    detail?: ReactNode;
    badge?: ReactNode;
    /** Nothing new here, so the title does not call for attention. */
    quiet?: boolean;
}) {
    return (
        <li className="relative flex items-center gap-3.5 py-3 before:absolute before:inset-x-[-0.625rem] before:inset-y-1 before:rounded-control before:bg-foreground/5 before:opacity-0 before:transition-opacity hover:before:opacity-100">
            {lead}
            <div className="min-w-0 flex-1">
                <Link
                    href={href}
                    className={cn(
                        'ax-focus-ring rounded-control text-sm text-foreground after:absolute after:inset-0',
                        quiet ? 'font-normal' : 'font-semibold',
                    )}
                >
                    {title}
                </Link>
                {detail && <p className="mt-0.5 text-xs text-foreground-muted">{detail}</p>}
            </div>
            {badge}
        </li>
    );
}

/** A list with nothing in it, inside its own card: one sentence and, when there is one, the next step. */
export function QuietEmpty({ children, action }: { children: ReactNode; action?: ReactNode }) {
    return (
        <div className="flex flex-col items-center gap-3 py-8 text-center text-sm text-foreground-muted">
            <p>{children}</p>
            {action}
        </div>
    );
}
