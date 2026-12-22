import type { ReactNode } from 'react';

import { formatTimestampBR } from '../../../i18n/cases';

/** One thing that happened: what, when and by whom, on a line that runs down to the one before it. */
export default function HistoryLine({
    title,
    detail,
    at,
    by,
}: {
    title: ReactNode;
    detail?: ReactNode;
    /** UTC timestamp. */
    at: string;
    by?: string | null;
}) {
    return (
        <li className="relative pb-4 pl-6 before:absolute before:top-2 before:bottom-[-0.5rem] before:left-[0.28125rem] before:w-px before:bg-border last:pb-0 last:before:hidden">
            <span
                aria-hidden="true"
                className="absolute top-1.5 left-0 size-2.5 rounded-full border-2 border-accent bg-surface"
            />
            <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-0.5">
                <p className="text-sm font-medium text-foreground">{title}</p>
                <p className="text-xs text-foreground-muted tabular-nums">
                    {by && `${by} · `}
                    <time dateTime={at}>{formatTimestampBR(at)}</time>
                </p>
            </div>
            {detail && <div className="mt-0.5 text-[0.8125rem] text-foreground-muted">{detail}</div>}
        </li>
    );
}
