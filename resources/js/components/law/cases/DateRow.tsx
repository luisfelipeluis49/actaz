import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { cn, DateBlock } from '@/components/ui';

const NAME = 'text-sm font-semibold text-foreground';
const WASH =
    'before:pointer-events-none before:absolute before:inset-x-[-0.625rem] before:inset-y-1 before:rounded-control before:bg-foreground/5 before:opacity-0 before:transition-opacity hover:before:opacity-100';

/** A row whose record has no date yet keeps the column of dates straight. */
function NoDate() {
    return (
        <span className="grid h-[2.6875rem] w-11 shrink-0 place-items-center rounded-control border border-dashed border-border-strong text-foreground-muted">
            –
        </span>
    );
}

export type DateRowProps = {
    /** `yyyy-mm-dd`, drawn as a day at the start of the row. */
    date: string | null;
    tone?: 'neutral' | 'warning' | 'danger';
    title: ReactNode;
    /** The record's page. The whole row leads there. */
    href?: string;
    /** The quiet line under the title: the date in full and what it stands for. */
    detail?: ReactNode;
    /** Its state, and what can be done with it. */
    end?: ReactNode;
};

/** One record of the case about a day: a deadline, a task, a hearing. The block of the day is decorative: `detail` says it in full. */
export default function DateRow({ date, tone, title, href, detail, end }: DateRowProps) {
    return (
        <li className={cn('relative flex flex-wrap items-center gap-x-3.5 gap-y-2 py-3', href && WASH)}>
            <span aria-hidden="true">{date ? <DateBlock date={date} tone={tone} /> : <NoDate />}</span>
            <div className="min-w-0 flex-1 basis-48">
                {href ? (
                    <Link
                        href={href}
                        className={cn('ax-focus-ring rounded-control after:absolute after:inset-0', NAME)}
                    >
                        {title}
                    </Link>
                ) : (
                    <p className={NAME}>{title}</p>
                )}
                {detail && <div className="mt-0.5 text-xs text-foreground-muted">{detail}</div>}
            </div>
            {end && <div className="relative z-10 flex shrink-0 items-center gap-2">{end}</div>}
        </li>
    );
}
