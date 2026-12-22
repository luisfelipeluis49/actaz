import { type MouseEvent, type ReactNode, type RefObject, useLayoutEffect, useRef } from 'react';

import { canAnimate, px, TEMPO } from '../../motion/tempo';
import { cn } from '../cn';
import type { SelectOption } from '../Select';
import { useFilterBar } from './FilterBar';

const RING = 'has-[:focus-visible]:outline-2 has-[:focus-visible]:-outline-offset-2 has-[:focus-visible]:outline-ring';
const HAIRLINE =
    'before:absolute before:left-0 before:h-4 before:w-px before:bg-border-strong/60 before:content-[""] -ml-px';

/** The field takes its new width as the choice changes, so what follows slides along. */
function useSmoothWidth(ref: RefObject<HTMLElement | null>, value: string) {
    const last = useRef(0);
    useLayoutEffect(() => {
        const field = ref.current;
        if (!field) return;
        const [before, now] = [last.current, field.offsetWidth];
        last.current = now;
        if (before === 0 || before === now || !canAnimate()) return;
        field.animate([{ width: px(before) }, { width: px(now) }], TEMPO.move);
    }, [ref, value]);
}

/** One choice inside a `FilterGroup`: its name, then what is chosen. */
function Segment({ name, label, children }: { name: string; label: string; children: ReactNode }) {
    const { values, isActive } = useFilterBar();
    const ref = useRef<HTMLLabelElement>(null);
    useSmoothWidth(ref, values[name] ?? '');
    /* The whole segment opens the list, not only the words of the choice. */
    const open = (event: MouseEvent<HTMLLabelElement>) => {
        const field = event.currentTarget.querySelector<HTMLSelectElement | HTMLInputElement>('select, input');
        if (!field || event.target === field) return;
        event.preventDefault();
        field.focus();
        field.showPicker?.();
    };
    return (
        <label
            ref={ref}
            onClick={open}
            data-active={isActive(name) || undefined}
            className={cn(
                'relative flex h-10 max-w-full min-w-0 cursor-pointer items-center gap-2 rounded-[1.25rem] pr-3 pl-4 text-sm whitespace-nowrap transition-colors hover:bg-foreground/5 data-active:bg-primary/8',
                HAIRLINE,
                RING,
            )}
        >
            <span className="text-foreground-muted">{label}</span>
            {children}
        </label>
    );
}

function Chevron() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-3.5 shrink-0 text-foreground-muted"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="m6 9 6 6 6-6" />
        </svg>
    );
}

const BARE = 'min-w-0 border-0 bg-transparent p-0 text-sm text-foreground outline-none';

export type FilterSelectProps = {
    name: string;
    label: string;
    /** Name of "no filter": "Todas", "Qualquer". Leave out when a default is one of the options. */
    empty?: string;
    options: SelectOption[];
};

export function FilterSelect({ name, label, empty, options }: FilterSelectProps) {
    const { values, set, isActive } = useFilterBar();
    return (
        <Segment name={name} label={label}>
            <select
                name={name}
                value={values[name] ?? ''}
                onChange={(event) => set(name, event.target.value)}
                className={cn(
                    BARE,
                    '[field-sizing:content] h-10 max-w-48 cursor-pointer appearance-none text-ellipsis',
                    isActive(name) && 'font-semibold',
                )}
            >
                {empty !== undefined && <option value="">{empty}</option>}
                {options.map((option) => (
                    <option key={option.value} value={option.value} disabled={option.disabled}>
                        {option.label}
                    </option>
                ))}
            </select>
            <Chevron />
        </Segment>
    );
}

export function FilterDate({ name, label, min, max }: { name: string; label: string; min?: string; max?: string }) {
    const { values, set, isActive } = useFilterBar();
    return (
        <Segment name={name} label={label}>
            <input
                type="date"
                name={name}
                value={values[name] ?? ''}
                min={min}
                max={max}
                onChange={(event) => set(name, event.target.value)}
                className={cn(BARE, 'h-10 w-[7.75rem] cursor-pointer tabular-nums', isActive(name) && 'font-semibold')}
            />
        </Segment>
    );
}

/** A yes or no filter: its own pill, on when pressed. */
export function FilterToggle({ name, label, value = 'true' }: { name: string; label: string; value?: string }) {
    const { values, set } = useFilterBar();
    const on = values[name] === value;
    return (
        <button
            type="button"
            aria-pressed={on}
            onClick={() => set(name, on ? '' : value)}
            className={cn(
                'ax-focus-ring ax-pill-clear inline-flex h-10 cursor-pointer items-center gap-2 rounded-pill px-4 text-sm transition-colors',
                on ? 'font-semibold text-foreground' : 'text-foreground-muted hover:text-foreground',
            )}
        >
            <span
                aria-hidden="true"
                className={cn(
                    'size-2 rounded-full transition duration-200',
                    on ? 'scale-100 bg-accent' : 'scale-75 bg-border-strong',
                )}
            />
            {label}
        </button>
    );
}

export function FilterSearch({ name, label, placeholder }: { name: string; label: string; placeholder: string }) {
    const { values, type } = useFilterBar();
    return (
        <label
            className={cn(
                'ax-pill-clear flex h-10 w-full min-w-0 items-center gap-2.5 rounded-pill px-3.5 text-foreground-muted sm:w-72',
                RING,
            )}
        >
            <span className="sr-only">{label}</span>
            <svg
                aria-hidden="true"
                viewBox="0 0 24 24"
                className="size-4 shrink-0"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
            >
                <circle cx="11" cy="11" r="7" />
                <path d="m20 20-3.5-3.5" />
            </svg>
            <input
                type="search"
                name={name}
                value={values[name] ?? ''}
                placeholder={placeholder}
                onChange={(event) => type(name, event.target.value)}
                className={cn(BARE, 'h-10 flex-1 placeholder:text-foreground-muted')}
            />
        </label>
    );
}
