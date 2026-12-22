import { Link } from '@inertiajs/react';
import { type ReactNode, useLayoutEffect, useRef } from 'react';

import { enliven, Lively, Reveal } from '../motion';
import { cn, DateBlock } from '../ui';

/** Opens a row's room: the chevron turns as what it holds slides out under the row. */
export function RoomToggle({
    open,
    onToggle,
    room,
    label,
}: {
    open: boolean;
    onToggle: () => void;
    /** Id of the room, for assistive technology. */
    room: string;
    /** What is in there and of which row: "Memória de cálculo de Réplica". */
    label: string;
}) {
    return (
        <button
            type="button"
            aria-expanded={open}
            aria-controls={open ? room : undefined}
            aria-label={label}
            title={label}
            onClick={onToggle}
            className="ax-focus-ring inline-flex size-8 cursor-pointer items-center justify-center rounded-pill text-foreground-muted transition-colors hover:bg-foreground/7 hover:text-foreground aria-expanded:bg-foreground/7 aria-expanded:text-foreground"
        >
            <svg
                aria-hidden="true"
                viewBox="0 0 24 24"
                className={cn('size-4 transition-transform duration-300 ease-standard', open && 'rotate-180')}
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
                strokeLinejoin="round"
            >
                <path d="m6 9.5 6 6 6-6" />
            </svg>
        </button>
    );
}

export type RowDate = {
    /** `yyyy-mm-dd`; without one the block stays empty. */
    day: string | null;
    tone?: 'neutral' | 'warning' | 'danger';
    /** The whole date in words, for whoever cannot see the block: "Prazo fatal: 10/02/2027". */
    label: string;
};

/** The day that starts a row, read out with its year and what it stands for. */
export function RowDay({ day, tone, label }: RowDate) {
    return (
        <span className="shrink-0">
            <span className="sr-only">{label}</span>
            <span aria-hidden="true">{day ? <DateBlock date={day} tone={tone} /> : <NoDay />}</span>
        </span>
    );
}

function NoDay() {
    return (
        <span className="grid h-[2.6875rem] w-11 place-items-center rounded-control border border-dashed border-border-strong text-foreground-muted">
            –
        </span>
    );
}

const NAME =
    'ax-focus-ring rounded-control text-left text-sm font-semibold text-foreground after:absolute after:inset-0';

type DatedRowProps = {
    id?: string;
    date: RowDate;
    name: ReactNode;
    /** The record's page. The whole row leads there. */
    href?: string;
    /** Instead of a page: what a press on the row opens. */
    onOpen?: () => void;
    /** A quiet word after the name: the kind of record. */
    kind?: ReactNode;
    /** The quiet line under the name. Its own links need `relative z-10`. */
    detail?: ReactNode;
    /** Facts in fixed columns, so they line up from row to row. */
    children?: ReactNode;
    /** Controls at the end, above the row's own link. */
    end?: ReactNode;
    /** What the row opened, under it. */
    room?: { id: string; label: string; content: ReactNode } | false | null;
};

/** Cards of rows under each other: they join, leave and slide as what they hold changes. */
export function DatedGroups({ children, className = 'space-y-5' }: { children: ReactNode; className?: string }) {
    const ref = useRef<HTMLDivElement>(null);
    /* The rows' own lists start watching later, in an effect. So a card is already back where it was
       when a row of it leaves, and the row fades exactly where the person last saw it. */
    useLayoutEffect(() => {
        if (!ref.current || typeof document.getAnimations !== 'function') return undefined;
        return enliven(ref.current);
    }, []);
    return (
        <div ref={ref} className={cn('relative', className)}>
            {children}
        </div>
    );
}

/** The list the rows stand in. Positioned, so rows are measured against it while its card is on the move. */
export function DatedRows({ children, className }: { children: ReactNode; className?: string }) {
    return <Lively className={cn('relative divide-y divide-border', className)}>{children}</Lively>;
}

/** One record about a date, as on Início: the day, what it is, its facts, and what can be done with it. */
export function DatedRow({ id, date, name, href, onOpen, kind, detail, children, end, room }: DatedRowProps) {
    return (
        <li id={id} className="scroll-mt-24 list-none">
            <div className="relative flex flex-wrap items-center gap-x-4 gap-y-2 py-3 before:pointer-events-none before:absolute before:inset-x-[-0.625rem] before:inset-y-1 before:rounded-control before:bg-foreground/5 before:opacity-0 before:transition-opacity hover:before:opacity-100">
                <RowDay {...date} />
                <div className="min-w-0 flex-1 basis-56">
                    <p className="leading-5">
                        <RowName href={href} onOpen={onOpen}>
                            {name}
                        </RowName>
                        {kind && (
                            <>
                                {' '}
                                <span className="ml-1 text-xs whitespace-nowrap text-foreground-muted">{kind}</span>
                            </>
                        )}
                    </p>
                    {detail && <div className="mt-0.5 text-xs text-foreground-muted">{detail}</div>}
                </div>
                {children}
                {end && <div className="relative z-10 flex shrink-0 items-center gap-1">{end}</div>}
            </div>
            {room && (
                <Reveal id={room.id} role="group" aria-label={room.label} className="pt-1 pb-5 lg:pl-15">
                    {room.content}
                </Reveal>
            )}
        </li>
    );
}

function RowName({ href, onOpen, children }: Pick<DatedRowProps, 'href' | 'onOpen'> & { children: ReactNode }) {
    if (href) {
        return (
            <Link href={href} className={NAME}>
                {children}
            </Link>
        );
    }
    if (onOpen) {
        return (
            <button type="button" onClick={onOpen} className={cn(NAME, 'cursor-pointer')}>
                {children}
            </button>
        );
    }
    return <span className="text-sm font-semibold text-foreground">{children}</span>;
}
