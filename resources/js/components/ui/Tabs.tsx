import {
    createContext,
    type HTMLAttributes,
    type KeyboardEvent,
    type ReactNode,
    useContext,
    useId,
    useLayoutEffect,
    useRef,
    useState,
} from 'react';

import { arrive } from '../motion/arrive';
import { Thumb, type ThumbTrail } from '../motion/Thumb';
import { cn } from './cn';
import { GlassSurface } from './GlassSurface';
import { nextRovingIndex } from './keyboard';

type TabsContextValue = {
    value: string;
    select: (value: string) => void;
    baseId: string;
    variant: 'line' | 'glass';
    trail: ThumbTrail;
};

const TabsContext = createContext<TabsContextValue | null>(null);

function useTabs(): TabsContextValue {
    const context = useContext(TabsContext);
    if (!context) throw new Error('Tab components must be used inside <Tabs>.');
    return context;
}

const slug = (value: string) => value.replace(/[^\w-]/g, '_');

export type TabsProps = {
    /** Controlled value; pair with onValueChange. */
    value?: string;
    defaultValue?: string;
    onValueChange?: (value: string) => void;
    /** `line` (solid underline, default) or `glass` (frosted pill bar, for chrome). */
    variant?: 'line' | 'glass';
    className?: string;
    children: ReactNode;
};

/** WAI-ARIA tabs with automatic activation: arrows, Home and End move and select. */
export function Tabs({ value, defaultValue = '', onValueChange, variant = 'line', className, children }: TabsProps) {
    const [inner, setInner] = useState(defaultValue);
    const baseId = useId();
    const trail: ThumbTrail = useRef(null);
    const current = value ?? inner;
    const select = (next: string) => {
        if (value === undefined) setInner(next);
        onValueChange?.(next);
    };
    return (
        <TabsContext.Provider value={{ value: current, select, baseId, variant, trail }}>
            <div className={cn('flex flex-col gap-4', className)}>{children}</div>
        </TabsContext.Provider>
    );
}

function onListKeyDown(event: KeyboardEvent<HTMLElement>) {
    const tabs = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]:not([disabled])'));
    const current = tabs.findIndex((tab) => tab === document.activeElement);
    const next = nextRovingIndex(event.key, Math.max(current, 0), tabs.length);
    if (next === null) return;
    event.preventDefault();
    tabs[next].focus();
    tabs[next].click();
}

/** The tab row. `label` names it for screen readers. */
export function TabList({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
    const { variant } = useTabs();
    const props = { role: 'tablist', 'aria-label': label, onKeyDown: onListKeyDown };
    if (variant === 'glass') {
        return (
            <GlassSurface
                {...props}
                level="frosted"
                radius={999}
                className={cn('inline-flex w-fit gap-1 rounded-pill p-1', className)}
            >
                {children}
            </GlassSurface>
        );
    }
    return (
        <div {...props} className={cn('flex gap-1 overflow-x-auto border-b border-border', className)}>
            {children}
        </div>
    );
}

const TAB_STYLES = { line: 'px-3 py-2.5 -mb-px', glass: 'rounded-pill px-4 py-1.5' };

/** The mark of the selected tab; it travels from one tab to the next. */
const THUMB_STYLES = {
    line: 'absolute inset-x-0 bottom-0 h-0.5 rounded-full bg-primary',
    glass: 'absolute inset-0 rounded-pill bg-surface shadow-elev-1',
};

export function Tab({
    value,
    disabled,
    className,
    children,
}: {
    value: string;
    disabled?: boolean;
    className?: string;
    children: ReactNode;
}) {
    const { value: current, select, baseId, variant, trail } = useTabs();
    const selected = current === value;
    return (
        <button
            type="button"
            role="tab"
            id={`${baseId}-tab-${slug(value)}`}
            aria-selected={selected}
            aria-controls={`${baseId}-panel-${slug(value)}`}
            tabIndex={selected ? 0 : -1}
            disabled={disabled}
            onClick={() => select(value)}
            className={cn(
                'ax-focus-ring relative text-sm font-medium whitespace-nowrap text-foreground-muted transition-colors hover:text-foreground disabled:opacity-50 aria-selected:text-foreground',
                TAB_STYLES[variant],
                className,
            )}
        >
            {selected && <Thumb trail={trail} className={THUMB_STYLES[variant]} />}
            <span className="relative">{children}</span>
        </button>
    );
}

/** A tab's panel: solid content area, focusable so keyboard users reach it after the tab row. */
export function TabPanel({ value, className, children, ...rest }: HTMLAttributes<HTMLDivElement> & { value: string }) {
    const { value: current, baseId } = useTabs();
    const shown = current === value;
    const ref = useRef<HTMLDivElement>(null);
    const wasShown = useRef(shown);
    useLayoutEffect(() => {
        if (shown && !wasShown.current && ref.current) arrive(ref.current);
        wasShown.current = shown;
    }, [shown]);
    return (
        <div
            {...rest}
            ref={ref}
            role="tabpanel"
            id={`${baseId}-panel-${slug(value)}`}
            aria-labelledby={`${baseId}-tab-${slug(value)}`}
            tabIndex={0}
            hidden={!shown}
            className={cn('ax-focus-ring rounded-control', className)}
        >
            {children}
        </div>
    );
}
