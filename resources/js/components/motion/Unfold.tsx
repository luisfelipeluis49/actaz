import { type ReactNode, type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

import { cn, focusFirst } from '../ui/cn';
import { grow, land, type Lifted, lift } from './surface';
import { px, TEMPO } from './tempo';

export type UnfoldProps = {
    /** The control that turns into the panel. Spread the props on a button. */
    trigger: (props: { onClick: () => void; 'aria-expanded': false }) => ReactNode;
    /** The panel's content; `close` folds it back into the control. */
    children: (close: () => void) => ReactNode;
    /** Controlled state, when something else opens or closes it too. */
    open?: boolean;
    onOpenChange?: (open: boolean) => void;
    /** Look of the panel (surface, padding). Defaults to a solid card. */
    className?: string;
    /** Names the panel for assistive technology. */
    label: string;
};

type Leaving = { lifted: Lifted | null; height: number; hadFocus: boolean } | null;

/** The open state. It hands a copy of itself to `leaving` as it goes. */
function Panel({
    label,
    className,
    leaving,
    children,
}: {
    label: string;
    className?: string;
    leaving: RefObject<Leaving>;
    children: ReactNode;
}) {
    const ref = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const panel = ref.current;
        if (!panel) return undefined;
        grow(panel);
        focusFirst(panel);
        return () => {
            const hadFocus = panel.contains(document.activeElement);
            leaving.current = { lifted: lift(panel), height: panel.offsetHeight, hadFocus };
        };
    }, [leaving]);
    return (
        <div
            ref={ref}
            role="group"
            aria-label={label}
            tabIndex={-1}
            className={cn('relative w-full outline-none', className)}
        >
            <div data-morph className="p-5">
                {children}
            </div>
        </div>
    );
}

function useOpen({ open, onOpenChange }: Pick<UnfoldProps, 'open' | 'onOpenChange'>) {
    const [inner, setInner] = useState(false);
    const set = useCallback(
        (next: boolean) => {
            setInner(next);
            onOpenChange?.(next);
        },
        [onOpenChange],
    );
    return [open ?? inner, set] as const;
}

/** The panel's copy lands in the control that is back in its place, and the page closes the room. */
function useLanding(box: RefObject<HTMLDivElement | null>, leaving: RefObject<Leaving>, open: boolean) {
    useLayoutEffect(() => {
        const element = box.current;
        const last = leaving.current;
        if (open || !element || !last) return;
        leaving.current = null;
        const control = element.querySelector<HTMLElement>('button, a[href], [role="button"]');
        if (last.hadFocus) control?.focus({ preventScroll: true });
        if (!last.lifted) return;
        const veil = control?.animate([{ opacity: 0 }, { opacity: 0 }], { duration: 1, fill: 'forwards' });
        land(last.lifted, control, () => veil?.cancel());
        element.animate([{ height: px(last.height) }, { height: px(element.offsetHeight) }], TEMPO.fold);
    }, [box, leaving, open]);
}

/**
 * A button that becomes the form it opens, in place, and is a button again when the form is done
 * (#391). For forms and panels inside the page; a modal gets the same movement from `Dialog`.
 */
export function Unfold({
    trigger,
    children,
    label,
    className = 'rounded-card bg-surface shadow-elev-1',
    ...state
}: UnfoldProps) {
    const [open, setOpen] = useOpen(state);
    const box = useRef<HTMLDivElement>(null);
    const leaving = useRef<Leaving>(null);
    useLanding(box, leaving, open);
    /* Gone while open (another page, a removed row): there is no control to land in, so no copy stays. */
    useEffect(() => () => leaving.current?.lifted?.layer.remove(), []);
    return (
        <div ref={box}>
            {open ? (
                <Panel label={label} className={className} leaving={leaving}>
                    {children(() => setOpen(false))}
                </Panel>
            ) : (
                trigger({ onClick: () => setOpen(true), 'aria-expanded': false })
            )}
        </div>
    );
}
