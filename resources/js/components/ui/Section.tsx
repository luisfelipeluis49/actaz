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

/** A titled part of a screen, named by its heading for assistive technology. */
export function Section({
    title,
    description,
    actions,
    variant = 'card',
    as: Heading = 'h2',
    id,
    className,
    children,
}: SectionProps) {
    const ownId = useId();
    const headingId = id ?? ownId;
    const card = variant === 'card' && 'rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1';
    return (
        <section
            aria-labelledby={headingId}
            data-surface={variant === 'card' ? 'solid' : undefined}
            className={cn('min-w-0', card, className)}
        >
            <div className="mb-4 flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
                <div className="min-w-0">
                    <Heading id={headingId} className="text-[1.0625rem] leading-snug font-semibold text-foreground">
                        {title}
                    </Heading>
                    {description && (
                        <div className="mt-1 max-w-2xl text-sm leading-relaxed text-foreground-muted">
                            {description}
                        </div>
                    )}
                </div>
                {actions && <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div>}
            </div>
            {children}
        </section>
    );
}
