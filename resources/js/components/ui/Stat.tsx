import { Link } from '@inertiajs/react';
import { type ReactNode, useId } from 'react';

import { cn } from './cn';

export type StatTone = 'neutral' | 'danger' | 'warning' | 'success';

const VALUE_TONES: Record<StatTone, string> = {
    neutral: 'text-foreground',
    danger: 'text-danger-emphasis',
    warning: 'text-warning-emphasis',
    success: 'text-success-emphasis',
};

export type StatProps = {
    label: ReactNode;
    /** Makes the label a heading, for a tile that stands on its own instead of under a section title. */
    as?: 'span' | 'h2' | 'h3';
    /** Already formatted: "7", "31h20", "R$ 184,3 mil". */
    value: ReactNode;
    /** One line that puts the number in context. */
    hint?: ReactNode;
    /** Only when the number itself is good or bad news. */
    tone?: StatTone;
    /** The screen that explains the number; the whole tile becomes the link. */
    href?: string;
    className?: string;
    /** A small chart under the number. */
    children?: ReactNode;
    /** What the chart shows, in words, for assistive technology. */
    details?: string;
};

/** `group/stat`: a chart inside may show more while the tile has the pointer or the focus. */
const TILE =
    'group/stat flex h-full min-w-0 flex-col rounded-card border border-border bg-surface px-5 py-4 shadow-elev-1';

type Inside = Pick<StatProps, 'label' | 'as' | 'value' | 'hint' | 'tone' | 'children' | 'details'> & {
    detailsId: string;
};

function StatInside({
    label,
    as: LabelTag = 'span',
    value,
    hint,
    tone = 'neutral',
    children,
    details,
    detailsId,
}: Inside) {
    return (
        <>
            <LabelTag className="text-[0.8125rem] font-normal text-foreground-muted">{label}</LabelTag>
            <span
                className={cn(
                    'mt-1.5 text-[clamp(1.5rem,1rem+1vw,2rem)] leading-none font-semibold tracking-tight whitespace-nowrap tabular-nums',
                    VALUE_TONES[tone],
                )}
            >
                {value}
            </span>
            {hint && <span className="mt-2 text-xs text-foreground-muted">{hint}</span>}
            {children && <span className="mt-auto block pt-3">{children}</span>}
            {details && (
                <span id={detailsId} hidden>
                    {details}
                </span>
            )}
        </>
    );
}

/** One number that matters, on a solid tile. Put them in a `grid gap-4 sm:grid-cols-2 xl:grid-cols-4`. */
export function Stat({ href, className, ...inside }: StatProps) {
    const detailsId = useId();
    const content = <StatInside {...inside} detailsId={detailsId} />;
    if (!href) return <div className={cn(TILE, className)}>{content}</div>;
    return (
        <Link
            href={href}
            aria-describedby={inside.details ? detailsId : undefined}
            className={cn(
                TILE,
                'ax-focus-ring transition duration-200 ease-standard hover:-translate-y-0.5 hover:shadow-elev-2',
                className,
            )}
        >
            {content}
        </Link>
    );
}
