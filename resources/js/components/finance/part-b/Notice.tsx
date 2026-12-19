import type { ReactNode } from 'react';

import { cn } from '../../ui';

export type NoticeTone = 'success' | 'danger' | 'warning' | 'info' | 'neutral';

const TONES: Record<NoticeTone, string> = {
    success: 'border-success/40 bg-success-subtle text-success-emphasis',
    danger: 'border-danger/40 bg-danger-subtle text-danger-emphasis',
    warning: 'border-warning/40 bg-warning-subtle text-warning-emphasis',
    info: 'border-info/40 bg-info-subtle text-info-emphasis',
    neutral: 'border-border bg-surface-subtle text-foreground',
};

/** Solid status banner for flash messages, validation summaries and inline warnings. */
export function Notice({
    tone = 'neutral',
    role,
    className,
    children,
}: {
    tone?: NoticeTone;
    role?: 'status' | 'alert' | 'note';
    className?: string;
    children: ReactNode;
}) {
    return (
        <div role={role} className={cn('rounded-control border px-4 py-3 text-sm', TONES[tone], className)}>
            {children}
        </div>
    );
}

/** Serif page heading used by Finance/Timesheets screens. */
export function PageTitle({ children, className, id }: { children: ReactNode; className?: string; id?: string }) {
    return (
        <h1 id={id} className={cn('font-serif text-3xl leading-tight text-foreground', className)}>
            {children}
        </h1>
    );
}

/** Small uppercase section label used inside cards. */
export function SectionLabel({ children, className }: { children: ReactNode; className?: string }) {
    return (
        <h3 className={cn('text-xs font-semibold tracking-wide text-foreground-muted uppercase', className)}>
            {children}
        </h3>
    );
}
