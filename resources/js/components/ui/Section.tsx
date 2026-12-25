import { Link } from '@inertiajs/react';
import { type ReactNode, useId } from 'react';

import { cn } from './cn';

export type SectionProps = {
    title: ReactNode;
    description?: ReactNode;
    /** On the title's right: a "ver todos" link or one small button. */
    actions?: ReactNode;
    /**
     * `card` (default) for text, forms and lists. `plain` puts the title straight on the page, for
     * content that already is a card: a table, a row of tiles.
     */
    variant?: 'card' | 'plain';
    as?: 'h2' | 'h3';
    /** Id of the heading, when something else points to it. */
    id?: string;
    className?: string;
    children?: ReactNode;
};

type HeaderProps = Pick<SectionProps, 'title' | 'description' | 'actions' | 'as'> & { headingId: string };

function SectionHeader({ title, description, actions, as: Heading = 'h2', headingId }: HeaderProps) {
    return (
        <div
            className={cn(
                'mb-4 flex flex-wrap justify-between gap-x-4 gap-y-2',
                description ? 'items-start' : 'items-center',
            )}
        >
            <div className="min-w-0">
                <Heading id={headingId} className="text-[1.0625rem] leading-snug font-semibold text-foreground">
                    {title}
                </Heading>
                {description && (
                    <div className="mt-1 max-w-2xl text-sm leading-relaxed text-foreground-muted">{description}</div>
                )}
            </div>
            {actions && <div className="flex max-w-full shrink-0 flex-wrap items-center gap-2">{actions}</div>}
        </div>
    );
}

/** A titled part of a screen, named by its heading for assistive technology. */
export function Section({ variant = 'card', id, className, children, ...header }: SectionProps) {
    const ownId = useId();
    const headingId = id ?? ownId;
    const card = variant === 'card' && 'rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1';
    return (
        <section
            aria-labelledby={headingId}
            data-surface={variant === 'card' ? 'solid' : undefined}
            className={cn('min-w-0', card, className)}
        >
            <SectionHeader {...header} headingId={headingId} />
            {children}
        </section>
    );
}

/** The quiet "Ver todos" on a section's title row: the screen that has the rest. */
export function SectionLink({ href, children }: { href: string; children: ReactNode }) {
    return (
        <Link
            href={href}
            className="ax-focus-ring rounded-control text-[0.8125rem] leading-6 font-medium text-accent underline decoration-transparent underline-offset-4 transition-colors hover:decoration-current"
        >
            {children}
        </Link>
    );
}
