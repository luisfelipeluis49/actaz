import { type HTMLAttributes, type ReactNode, type RefObject, useLayoutEffect, useRef } from 'react';

import { closeRoom, followHeight, makeRoom } from './flow';

type BoxProps = HTMLAttributes<HTMLDivElement> & { children: ReactNode };

/** Opens an element's room in the page as it mounts and closes it as it goes. */
export function useRoom(ref: RefObject<HTMLElement | null>): void {
    useLayoutEffect(() => {
        const element = ref.current;
        if (!element) return undefined;
        makeRoom(element);
        return () => closeRoom(element);
    }, [ref]);
}

/**
 * A part of the page that comes and goes: `{open && <Reveal>…</Reveal>}`. Its room opens as it
 * mounts and closes as it unmounts, so what follows slides. Use `Unfold` when a button turns into
 * the panel.
 */
export function Reveal({ children, ...rest }: BoxProps) {
    const ref = useRef<HTMLDivElement>(null);
    useRoom(ref);
    return (
        <div ref={ref} {...rest}>
            {children}
        </div>
    );
}

/** A box whose height follows its content smoothly: steps of a form, tabs, a card that folds. */
export function SmoothHeight({ children, ...rest }: BoxProps) {
    const frame = useRef<HTMLDivElement>(null);
    const content = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        if (!frame.current || !content.current) return undefined;
        return followHeight(frame.current, content.current);
    }, []);
    return (
        <div ref={frame} {...rest}>
            <div ref={content}>{children}</div>
        </div>
    );
}
