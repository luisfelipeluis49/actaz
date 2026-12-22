import { type ReactNode, type RefObject, useEffect, useLayoutEffect, useRef } from 'react';

import { arrive, SmoothHeight, Thumb, type ThumbTrail } from '../motion';
import { cn } from '../ui';
import { FILL_HEIGHT, useFillHeight } from './useFillHeight';

/** A list and what is open in it, side by side in the height of the window; each part scrolls by itself. */
export function SplitView({ list, children }: { list: ReactNode; children: ReactNode }) {
    const ref = useRef<HTMLDivElement>(null);
    useFillHeight(ref);
    return (
        <div
            ref={ref}
            data-surface="solid"
            className={cn(
                FILL_HEIGHT,
                'grid overflow-hidden rounded-card border border-border bg-surface text-foreground shadow-elev-1 max-lg:h-auto lg:grid-cols-[minmax(17rem,1fr)_minmax(0,2fr)]',
            )}
        >
            <div className="isolate min-h-0 overflow-y-auto border-border p-2 max-lg:max-h-80 max-lg:border-b lg:border-r">
                {list}
            </div>
            <div className="flex min-h-0 min-w-0 flex-col">{children}</div>
        </div>
    );
}

/** The look of a row of that list, whether it is a link or a button. */
export const splitRow =
    'group ax-focus-ring relative flex w-full cursor-pointer items-center gap-3 rounded-control px-3 py-2.5 text-left';

type SplitRowProps = {
    current: boolean;
    /** One per list: the mark of what is open travels from row to row. */
    trail: ThumbTrail;
    lead: ReactNode;
    title: string;
    note: ReactNode;
    time?: string;
    /** What this row still needs from someone. */
    mark?: ReactNode;
};

export function SplitRow({ current, trail, lead, title, note, time, mark }: SplitRowProps) {
    return (
        <>
            {current && (
                <Thumb
                    trail={trail}
                    className="absolute inset-0 rounded-control border border-border bg-surface-subtle"
                />
            )}
            {/* Above the mark, which passes over other rows on its way. */}
            <span className="relative z-10 shrink-0">{lead}</span>
            <span className="relative z-10 min-w-0 flex-1">
                <span className="flex items-baseline justify-between gap-3">
                    <span
                        className={cn(
                            'truncate text-sm font-medium text-foreground',
                            !current && 'group-hover:underline',
                        )}
                    >
                        {title}
                    </span>
                    <span className="shrink-0 text-xs text-foreground-muted tabular-nums">{time}</span>
                </span>
                <span className="mt-0.5 flex min-h-5 items-center justify-between gap-2">
                    <span className="truncate text-xs text-foreground-muted">{note}</span>
                    {mark}
                </span>
            </span>
        </>
    );
}

type DetailProps = {
    /** What is open; another one comes in where the last one was. */
    id: number;
    label: string;
    header: ReactNode;
    footer?: ReactNode;
    /** What can be done differs from one to the next, so the footer comes in with the rest. */
    ownFooter?: boolean;
    /** It opens at its end and stays there as it grows: a conversation. */
    fromEnd?: boolean;
    /** For a form, which is another one for each `id`: once the page has settled, all of it comes in. */
    settled?: RefObject<boolean>;
    children: ReactNode;
};

function Arriving({ settled, children }: { settled: RefObject<boolean>; children: ReactNode }) {
    const ref = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        if (settled.current && ref.current) arrive(ref.current);
    }, [settled]);
    return <div ref={ref}>{children}</div>;
}

/** The part that scrolls. From its end, the layout itself does it: no script has to chase the last message. */
function Body({ label, fromEnd, children }: Pick<DetailProps, 'label' | 'fromEnd' | 'children'>) {
    return (
        <div
            tabIndex={fromEnd ? 0 : undefined}
            role={fromEnd ? 'group' : undefined}
            aria-label={fromEnd ? label : undefined}
            className={cn(
                'ax-focus-ring min-h-0 flex-1 overflow-y-auto p-5',
                fromEnd && 'flex flex-col-reverse max-lg:max-h-[32rem]',
            )}
        >
            {children}
        </div>
    );
}

/** What is open, between a header and the actions, which stay where they are. */
export function SplitDetail(props: DetailProps) {
    const { id, label, header, footer, ownFooter = false, fromEnd = false, settled: whole, children } = props;
    const ref = useRef<HTMLElement>(null);
    const settled = useRef(false);
    useEffect(() => {
        settled.current = true;
    }, []);
    useLayoutEffect(() => {
        if (whole?.current && ref.current) arrive(ref.current);
    }, [whole]);
    return (
        <section ref={ref} aria-label={label} className="flex min-h-0 flex-1 flex-col">
            <header className="border-b border-border px-5 py-4">
                <Arriving key={id} settled={settled}>
                    {header}
                </Arriving>
            </header>
            <Body label={label} fromEnd={fromEnd}>
                <Arriving key={id} settled={settled}>
                    {children}
                </Arriving>
            </Body>
            {footer && (
                <footer className="border-t border-border px-5 py-4">
                    <SmoothHeight>
                        <Arriving key={ownFooter ? id : 'same'} settled={settled}>
                            {footer}
                        </Arriving>
                    </SmoothHeight>
                </footer>
            )}
        </section>
    );
}
