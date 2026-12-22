import { type ReactNode, useId } from 'react';

import { Swap } from '../motion';
import { cn } from '../ui';
import { DatedRows } from './DatedRow';

const TONES = {
    warning: { frame: 'border-warning/40', head: 'bg-warning-subtle text-warning-emphasis' },
    danger: { frame: 'border-danger/30', head: 'bg-danger-subtle text-danger-emphasis' },
};

/** Decisions that wait for a person, above the work they change: what happened, then one row for each. */
export function DecisionSection({
    tone,
    title,
    count,
    intro,
    children,
}: {
    tone: keyof typeof TONES;
    title: string;
    count: number;
    intro: string;
    children: ReactNode;
}) {
    const heading = useId();
    return (
        <section
            aria-labelledby={heading}
            data-surface="solid"
            className={cn('overflow-hidden rounded-card border bg-surface shadow-elev-1', TONES[tone].frame)}
        >
            <div className={cn('flex items-start gap-3 px-5 py-4', TONES[tone].head)}>
                <AttentionIcon className="mt-0.5 size-5 shrink-0" />
                <div className="min-w-0">
                    <h2 id={heading} className="text-[1.0625rem] leading-snug font-semibold">
                        {title} (<Swap value={count}>{count}</Swap>)
                    </h2>
                    <p className="mt-1 max-w-3xl text-sm leading-relaxed text-pretty">{intro}</p>
                </div>
            </div>
            <DatedRows className="mx-5 text-foreground">{children}</DatedRows>
        </section>
    );
}

export function AttentionIcon({ className = 'size-3.5 shrink-0' }: { className?: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={className}
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="M12 9.2v4m0 3.3v.1M10.4 4 2.9 17.2A1.9 1.9 0 0 0 4.5 20h15a1.9 1.9 0 0 0 1.6-2.8L13.6 4a1.9 1.9 0 0 0-3.2 0Z" />
        </svg>
    );
}
