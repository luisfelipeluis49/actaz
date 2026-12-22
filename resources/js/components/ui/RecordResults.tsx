import { type RefObject, useEffect, useLayoutEffect, useRef } from 'react';

import { followHeight } from '../motion/flow';
import { fold, grow } from '../motion/surface';
import { px } from '../motion/tempo';
import { cn } from './cn';
import { GlassSurface } from './GlassSurface';
import { type RecordOption, splitMatch } from './record-search';

const GAP = 6;
const EDGE = 12;
const MIN_WIDTH = 320;
/** With less room than this under the field, the panel hangs above it when there is more there. */
const ROOM = 300;

/** Under the field or above it, at least as wide, and always inside the window. */
function hang(panel: HTMLElement, field: HTMLElement) {
    const box = field.getBoundingClientRect();
    const width = Math.min(Math.max(box.width, MIN_WIDTH), window.innerWidth - 2 * EDGE);
    const below = window.innerHeight - box.bottom;
    const up = below < ROOM && box.top > below;
    panel.style.width = px(width);
    panel.style.left = px(Math.max(EDGE, Math.min(box.left, window.innerWidth - width - EDGE)));
    panel.style.top = up ? 'auto' : px(box.bottom + GAP);
    panel.style.bottom = up ? px(window.innerHeight - box.top + GAP) : 'auto';
    panel.style.setProperty('--room', px((up ? box.top : below) - GAP - 2 * EDGE));
}

/** The panel grows out of its field, stays under it while the page scrolls and folds back into it. */
function useHanging(ref: RefObject<HTMLElement | null>, anchor: RefObject<HTMLElement | null>) {
    useLayoutEffect(() => {
        const [panel, field] = [ref.current, anchor.current];
        if (!panel || !field) return undefined;
        panel.showPopover?.();
        hang(panel, field);
        grow(panel, { from: field, keep: true });
        const follow = ({ target }: Event) => {
            if (!panel.contains(target as Node)) hang(panel, field);
        };
        document.addEventListener('scroll', follow, { capture: true, passive: true });
        window.addEventListener('resize', follow);
        const content = panel.querySelector<HTMLElement>(':scope > [data-morph]');
        const stop = content ? followHeight(panel, content) : undefined;
        return () => {
            stop?.();
            document.removeEventListener('scroll', follow, { capture: true });
            window.removeEventListener('resize', follow);
            fold(panel);
        };
    }, [ref, anchor]);
}

export function LockIcon({ className }: { className?: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={cn('size-3.5 shrink-0 text-foreground-muted', className)}
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <rect x="5" y="11" width="14" height="9" rx="2.5" />
            <path d="M8 11V8a4 4 0 0 1 8 0v3" />
        </svg>
    );
}

function Marked({ text, typed }: { text: string; typed: string }) {
    const [before, match, after] = splitMatch(text, typed);
    if (!match) return text;
    return (
        <>
            {before}
            <b className="font-bold text-foreground">{match}</b>
            {after}
        </>
    );
}

/** Scrolls the list alone: `scrollIntoView` would also push the panel's content while the panel grows. */
function bringIntoList(item: HTMLElement) {
    const list = item.parentElement as HTMLElement;
    const end = item.offsetTop + item.offsetHeight - list.clientHeight;
    list.scrollTop = Math.min(item.offsetTop, Math.max(end, list.scrollTop));
}

type OptionProps = {
    id: string;
    option: RecordOption;
    typed: string;
    active: boolean;
    onPick: () => void;
    onPoint: () => void;
};

function Option({ id, option, typed, active, onPick, onPoint }: OptionProps) {
    const ref = useRef<HTMLLIElement>(null);
    useEffect(() => {
        if (active && ref.current) bringIntoList(ref.current);
    }, [active]);
    return (
        <li
            ref={ref}
            id={id}
            role="option"
            aria-selected={active}
            onClick={onPick}
            onMouseMove={onPoint}
            className={cn(
                'cursor-pointer rounded-control px-3 py-2 text-sm transition-colors',
                active && 'bg-foreground/7',
            )}
        >
            <span className="flex min-w-0 items-center gap-1.5 font-medium">
                <span className="truncate">
                    <Marked text={option.label} typed={typed} />
                </span>
                {option.is_sealed && (
                    <>
                        <LockIcon />
                        <span className="sr-only">(segredo de justiça)</span>
                    </>
                )}
            </span>
            {option.detail && (
                <span className="mt-0.5 block truncate text-xs text-foreground-muted tabular-nums">
                    <Marked text={option.detail} typed={typed} />
                </span>
            )}
        </li>
    );
}

export type RecordResultsProps = {
    anchor: RefObject<HTMLElement | null>;
    listId: string;
    label: string;
    options: RecordOption[];
    /** The list is not an answer to what was typed yet, only the records used last. */
    recent: boolean;
    /** Letters typed so far; the match is bold. */
    typed: string;
    active: number;
    /** Said instead of the list: nothing found, no access. */
    message: string | null;
    onPick: (option: RecordOption) => void;
    onPoint: (index: number) => void;
};

/** What a `RecordPicker` found, in glass under its field. The focus never leaves the field. */
export function RecordResults(props: RecordResultsProps) {
    const { anchor, listId, label, options, recent, typed, active, message } = props;
    const ref = useRef<HTMLElement>(null);
    useHanging(ref, anchor);
    return (
        <GlassSurface
            ref={ref}
            popover="manual"
            onMouseDown={(event) => event.preventDefault()}
            className="fixed inset-auto m-0 rounded-card p-1.5 text-left font-normal whitespace-normal text-foreground"
        >
            <div data-morph>
                {message && <p className="px-3 py-2.5 text-sm text-foreground-muted">{message}</p>}
                {!message && recent && (
                    <p className="px-3 pt-1.5 pb-1 text-xs font-medium text-foreground-muted">Recentes</p>
                )}
                {!message && (
                    <ul
                        id={listId}
                        role="listbox"
                        aria-label={label}
                        className="relative max-h-[min(24rem,var(--room))] overflow-y-auto"
                    >
                        {options.map((option, i) => (
                            <Option
                                key={option.id}
                                id={`${listId}-${option.id}`}
                                option={option}
                                typed={typed}
                                active={i === active}
                                onPick={() => props.onPick(option)}
                                onPoint={() => props.onPoint(i)}
                            />
                        ))}
                    </ul>
                )}
            </div>
        </GlassSurface>
    );
}
