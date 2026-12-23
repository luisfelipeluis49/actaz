import type { HTMLAttributes, ReactNode } from 'react';

import { cn } from './cn';

export type NoticeTone = 'success' | 'danger' | 'warning' | 'info' | 'neutral';

const TONES: Record<NoticeTone, string> = {
    success: 'border-success/30 bg-success-subtle text-success-emphasis',
    danger: 'border-danger/30 bg-danger-subtle text-danger-emphasis',
    warning: 'border-warning/30 bg-warning-subtle text-warning-emphasis',
    info: 'border-info/30 bg-info-subtle text-info-emphasis',
    neutral: 'border-border bg-surface-subtle text-foreground',
};

const MARKS: Record<Exclude<NoticeTone, 'neutral'>, string> = {
    success: 'm8.5 12.2 2.4 2.4 4.8-5M12 21a9 9 0 1 1 0-18 9 9 0 0 1 0 18Z',
    danger: 'M12 7.8v4.7m0 3.4v.1M12 21a9 9 0 1 1 0-18 9 9 0 0 1 0 18Z',
    warning:
        'M12 9.2v4m0 3.3v.1M10.4 4 2.9 17.2A1.9 1.9 0 0 0 4.5 20h15a1.9 1.9 0 0 0 1.6-2.8L13.6 4a1.9 1.9 0 0 0-3.2 0Z',
    info: 'M12 11.4v4.7m0-8.2v.1M12 21a9 9 0 1 1 0-18 9 9 0 0 1 0 18Z',
};

function Mark({ tone }: { tone: Exclude<NoticeTone, 'neutral'> }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="mt-px size-[1.125rem] shrink-0"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d={MARKS[tone]} />
        </svg>
    );
}

export type NoticeProps = Omit<HTMLAttributes<HTMLDivElement>, 'title'> & {
    tone?: NoticeTone;
    title?: ReactNode;
    /** Makes the title a heading, for a notice that is a part of the page. */
    titleAs?: 'p' | 'h2' | 'h3';
    /** What the reader can do about it: a link or a button. */
    action?: ReactNode;
};

/**
 * Message in the page: the result of an action, a warning, a rule to keep in mind. The words carry
 * the meaning; tone and mark only reinforce it. `role`: "status" for results, "alert" for errors.
 */
export function Notice({
    tone = 'neutral',
    title,
    titleAs: Title = 'p',
    action,
    className,
    children,
    ...rest
}: NoticeProps) {
    return (
        <div
            {...rest}
            className={cn(
                'flex flex-wrap items-start gap-3 rounded-card border px-4 py-3 text-sm sm:flex-nowrap',
                TONES[tone],
                className,
            )}
        >
            {tone !== 'neutral' && <Mark tone={tone} />}
            <div className="min-w-0 flex-1">
                {title && <Title className="font-semibold">{title}</Title>}
                {children}
            </div>
            {/* On a phone the action takes a line of its own, under the words, so they keep the full width. */}
            {action && (
                <div className={cn('shrink-0 max-sm:basis-full', tone !== 'neutral' && 'max-sm:pl-[1.875rem]')}>
                    {action}
                </div>
            )}
        </div>
    );
}
