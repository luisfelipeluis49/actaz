import { Link } from '@inertiajs/react';
import { type ReactNode, useRef } from 'react';

import { sharedTrail, Thumb, type ThumbTrail } from '../motion/Thumb';
import { cn } from './cn';

const TRACK = 'inline-flex h-10 max-w-full items-center gap-0.5 overflow-x-auto rounded-pill bg-foreground/7 p-1';
const ITEM =
    'ax-focus-ring relative inline-flex h-8 shrink-0 cursor-pointer items-center justify-center rounded-pill px-3.5 text-sm font-medium whitespace-nowrap transition-colors';

function look(current: boolean) {
    return cn(ITEM, current ? 'text-foreground' : 'text-foreground-muted hover:text-foreground');
}

function Content({ current, trail, children }: { current: boolean; trail: ThumbTrail; children: ReactNode }) {
    return (
        <>
            {current && <Thumb trail={trail} className="ax-pill-clear absolute inset-0 rounded-pill" />}
            <span className="relative z-1 inline-flex items-center gap-2">{children}</span>
        </>
    );
}

export type SegmentedOption<T extends string> = {
    value: T;
    label: ReactNode;
    /** Name for assistive technology when the label is only an icon. */
    name?: string;
};

/** One choice among two to five, all in sight: a period, list or board. The mark glides to the choice. */
export function Segmented<T extends string>({
    label,
    value,
    options,
    onChange,
    className,
}: {
    label: string;
    value: T;
    options: SegmentedOption<T>[];
    onChange: (value: T) => void;
    className?: string;
}) {
    const trail: ThumbTrail = useRef(null);
    return (
        <div role="group" aria-label={label} className={cn(TRACK, className)}>
            {options.map((option) => (
                <button
                    key={option.value}
                    type="button"
                    aria-pressed={option.value === value}
                    aria-label={option.name}
                    title={option.name}
                    onClick={() => onChange(option.value)}
                    className={look(option.value === value)}
                >
                    <Content current={option.value === value} trail={trail}>
                        {option.label}
                    </Content>
                </button>
            ))}
        </div>
    );
}

/** The same control when each option is a page of its own, so every view keeps its address. */
export function SegmentedLinks({
    label,
    items,
    name,
    preserveScroll = true,
    className,
}: {
    label: string;
    items: { href: string; label: ReactNode; current: boolean }[];
    /** Keeps the mark travelling across page visits. Unique per control: "agenda-view". */
    name: string;
    preserveScroll?: boolean;
    className?: string;
}) {
    const trail = sharedTrail(name);
    return (
        <nav aria-label={label} className={cn(TRACK, className)}>
            {items.map((item) => (
                <Link
                    key={item.href}
                    href={item.href}
                    preserveScroll={preserveScroll}
                    aria-current={item.current ? 'page' : undefined}
                    className={look(item.current)}
                >
                    <Content current={item.current} trail={trail}>
                        {item.label}
                    </Content>
                </Link>
            ))}
        </nav>
    );
}
