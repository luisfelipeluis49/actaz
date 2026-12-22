import type { HTMLAttributes } from 'react';

import { cn } from './cn';

export type BadgeTone = 'neutral' | 'info' | 'success' | 'warning' | 'danger' | 'gold';

const TONES: Record<BadgeTone, string> = {
    neutral: 'bg-neutral-subtle text-neutral-emphasis',
    info: 'bg-info-subtle text-info-emphasis',
    success: 'bg-success-subtle text-success-emphasis',
    warning: 'bg-warning-subtle text-warning-emphasis',
    danger: 'bg-danger-subtle text-danger-emphasis',
    gold: 'bg-gold-subtle text-gold-emphasis',
};

export type BadgeProps = HTMLAttributes<HTMLSpanElement> & {
    tone?: BadgeTone;
    /** A leading dot; decorative, so the text must carry the meaning. */
    dot?: boolean;
};

/** Status label. Every tone meets WCAG AA (≥ 4.5:1) in light and dark themes. */
export function Badge({ tone = 'neutral', dot = false, className, children, ...rest }: BadgeProps) {
    return (
        <span
            {...rest}
            data-tone={tone}
            className={cn(
                'inline-flex items-center gap-1.5 rounded-pill px-2.5 py-0.5 text-xs font-semibold whitespace-nowrap transition-colors duration-300',
                TONES[tone],
                className,
            )}
        >
            {dot && <span aria-hidden="true" className="size-1.5 rounded-full bg-current" />}
            {children}
        </span>
    );
}
