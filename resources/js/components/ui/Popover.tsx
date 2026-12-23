import {
    cloneElement,
    type KeyboardEvent,
    type ReactElement,
    type ReactNode,
    type RefObject,
    useEffect,
    useId,
    useRef,
    useState,
} from 'react';

import { useSurface } from '../motion/useSurface';
import { cn, focusFirst } from './cn';
import { useFloat } from './float';
import { GlassSurface } from './GlassSurface';

export type PopoverProps = {
    /** A single button element; it gets aria-expanded, aria-controls and the toggle handler. */
    trigger: ReactElement<TriggerProps>;
    /** Accessible name of the panel (e.g. "Filtros"). */
    label: string;
    align?: 'start' | 'end';
    /** Shows the panel over dialogs and scrolling boxes, inside the window. For a trigger beside a field. */
    floating?: boolean;
    open?: boolean;
    onOpenChange?: (open: boolean) => void;
    className?: string;
    children: ReactNode;
};

type TriggerProps = {
    onClick?: (event: unknown) => void;
    'aria-expanded'?: boolean;
    'aria-controls'?: string;
    'aria-haspopup'?: 'dialog';
};

function useOpenState(open: boolean | undefined, onOpenChange?: (open: boolean) => void) {
    const [inner, setInner] = useState(false);
    const current = open ?? inner;
    const setOpen = (next: boolean) => {
        if (open === undefined) setInner(next);
        onOpenChange?.(next);
    };
    return [current, setOpen] as const;
}

function useOutsideClose(root: RefObject<HTMLElement | null>, open: boolean, close: () => void) {
    const latest = useRef(close);
    useEffect(() => {
        latest.current = close;
    });
    useEffect(() => {
        if (!open) return undefined;
        const onPointerDown = (event: Event) => {
            if (!root.current?.contains(event.target as Node)) latest.current();
        };
        document.addEventListener('pointerdown', onPointerDown);
        return () => document.removeEventListener('pointerdown', onPointerDown);
    }, [root, open]);
}

function useFocusOnOpen(panel: RefObject<HTMLElement | null>, open: boolean) {
    useEffect(() => {
        if (open && panel.current) focusFirst(panel.current);
    }, [panel, open]);
}

function withTriggerProps(trigger: ReactElement<TriggerProps>, open: boolean, panelId: string, toggle: () => void) {
    return cloneElement(trigger, {
        'aria-expanded': open,
        'aria-controls': panelId,
        'aria-haspopup': 'dialog',
        onClick: (event: unknown) => {
            trigger.props.onClick?.(event);
            toggle();
        },
    });
}

type PanelProps = Pick<PopoverProps, 'label' | 'align' | 'floating' | 'className' | 'children'> & {
    id: string;
    panelRef: RefObject<HTMLElement | null>;
};

/** The trigger stays in sight above the panel that hangs from it. */
const fromTrigger = (panel: HTMLElement) => ({
    from: panel.parentElement?.querySelector<HTMLElement>(`[aria-controls="${panel.id}"]`),
    keep: true,
});

function PopoverPanel({ id, panelRef, label, align, floating = false, className, children }: PanelProps) {
    const side = align === 'end' ? 'right-0' : 'left-0';
    useFloat(panelRef, floating);
    useSurface(panelRef, fromTrigger);
    return (
        <GlassSurface
            ref={panelRef}
            id={id}
            role="dialog"
            aria-label={label}
            tabIndex={-1}
            level="frosted"
            radius={12}
            className={cn('absolute top-full z-40 mt-2 min-w-64 rounded-card p-4', side, className)}
        >
            <div data-morph>{children}</div>
        </GlassSurface>
    );
}

/**
 * Non-modal floating panel anchored to a trigger, with glass chrome (CSS glass with a solid
 * fallback). Escape closes and returns focus to the trigger; a click outside closes.
 * Focus moves into the panel on open; Tab can leave it (non-modal).
 */
export function Popover({ trigger, open, onOpenChange, ...panel }: PopoverProps) {
    const [isOpen, setOpen] = useOpenState(open, onOpenChange);
    const rootRef = useRef<HTMLDivElement>(null);
    const panelRef = useRef<HTMLElement>(null);
    const panelId = `popover-${useId()}`;
    useOutsideClose(rootRef, isOpen, () => setOpen(false));
    useFocusOnOpen(panelRef, isOpen);
    const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
        if (event.key !== 'Escape' || !isOpen) return;
        event.stopPropagation();
        // A dialog around the popover stays open: only the panel closes.
        event.preventDefault();
        setOpen(false);
        rootRef.current?.querySelector<HTMLElement>('[aria-controls]')?.focus();
    };
    return (
        <div ref={rootRef} className="relative inline-block" onKeyDown={onKeyDown}>
            {withTriggerProps(trigger, isOpen, panelId, () => setOpen(!isOpen))}
            {isOpen && <PopoverPanel {...panel} id={panelId} panelRef={panelRef} />}
        </div>
    );
}
