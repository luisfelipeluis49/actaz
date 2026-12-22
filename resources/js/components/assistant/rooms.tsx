/**
 * Rooms inside rooms (#394). A card opens as one thing, so what it holds must not open a second
 * time; but a line that joins an open card (a finished action, an answer) opens its own room there.
 * The kit's `Reveal` always animates, so these parts first ask whether they came with their card.
 */
import {
    createContext,
    type HTMLAttributes,
    type ReactNode,
    type RefObject,
    useContext,
    useEffect,
    useLayoutEffect,
    useRef,
    useState,
} from 'react';

import { cascade, closeRoom, makeRoom } from '../motion';
import { copyOf } from '../motion/copies';
import { canAnimate, FADE_IN, FADE_OUT, px, whenDone } from '../motion/tempo';

/** Whether the thing around has been on screen for a moment, and whether it is going away as a whole. */
type Life = { settled: boolean; leaving: boolean };

const LifeContext = createContext<Life>({ settled: true, leaving: false });

/** Starts a life of its own: what is drawn together with it comes along without moving by itself. */
export function useLife(): Life {
    const life = useRef<Life>({ settled: false, leaving: false }).current;
    useLayoutEffect(() => {
        life.leaving = false;
        return () => {
            life.leaving = true;
        };
    }, [life]);
    useEffect(() => {
        life.settled = true;
        return () => {
            life.settled = false;
        };
    }, [life]);
    return life;
}

export function Alive({ life, children }: { life: Life; children: ReactNode }) {
    return <LifeContext.Provider value={life}>{children}</LifeContext.Provider>;
}

type Axis = 'block' | 'inline';

/**
 * Opens an element's room when it joins what is already on screen, and closes it when it goes alone.
 * It is measured one commit later, still before anything is painted: a long answer inside folds itself
 * in the first one, and a room measured too early would open too far and snap back.
 */
export function useJoining(ref: RefObject<HTMLElement | null>, axis: Axis = 'block', build = false): void {
    const around = useContext(LifeContext);
    const [joins, setJoins] = useState(false);
    useLayoutEffect(() => {
        const element = ref.current;
        if (!element) return undefined;
        if (around.settled) setJoins(true);
        return () => {
            if (!around.leaving) closeRoom(element, axis);
        };
    }, [ref, around, axis]);
    useLayoutEffect(() => {
        if (!joins || !ref.current) return;
        makeRoom(ref.current, axis);
        if (build) cascade(ref.current);
    }, [joins, ref, axis, build]);
}

type RoomProps = HTMLAttributes<HTMLElement> & {
    /** `span` inside a line or a button. */
    as?: 'div' | 'span';
    axis?: Axis;
    /** Its parts come in one after another. */
    build?: boolean;
    children: ReactNode;
};

/** A part of a card that comes and goes: `{open && <Room>…</Room>}`. */
export function Room({ as: Tag = 'div', axis = 'block', build = false, children, ...rest }: RoomProps) {
    const ref = useRef<HTMLDivElement>(null);
    const life = useLife();
    useJoining(ref, axis, build);
    return (
        <Tag ref={ref} {...rest}>
            <Alive life={life}>{children}</Alive>
        </Tag>
    );
}

/** Leaves a copy of an element to fade where it was. It stays in the flow, so it moves with its line. */
function part(element: HTMLElement): void {
    if (!canAnimate() || element.offsetWidth === 0) return;
    const { offsetLeft, offsetTop, offsetWidth, offsetHeight } = element;
    const { copy } = copyOf(element);
    Object.assign(copy.style, {
        position: 'absolute',
        margin: '0',
        inset: 'auto',
        left: px(offsetLeft),
        top: px(offsetTop),
        width: px(offsetWidth),
        height: px(offsetHeight),
    });
    /* The control that opens the next thing is already part of it (Morph.tsx). */
    const control = copy.querySelector<HTMLElement>('[data-morph-control]');
    if (control) control.style.visibility = 'hidden';
    element.before(copy);
    whenDone([copy.animate([{ opacity: 1 }, { opacity: 0 }], { ...FADE_OUT, fill: 'forwards' })], () => copy.remove());
}

type PartingProps = HTMLAttributes<HTMLElement> & { as?: 'div' | 'span'; children: ReactNode };

/** What takes the place of another waits until that one is almost gone: two labels never overlap. */
const NEXT = { ...FADE_IN, delay: 90, fill: 'backwards' } as const;

/**
 * Controls that give way to another: they fade in place, and fade in again when they are back. The
 * element around them must be positioned.
 */
export function Parting({ as: Tag = 'div', children, ...rest }: PartingProps) {
    const ref = useRef<HTMLDivElement>(null);
    const around = useContext(LifeContext);
    useLayoutEffect(() => {
        const element = ref.current;
        if (!element) return undefined;
        if (around.settled && canAnimate()) element.animate([{ opacity: 0 }, { opacity: 1 }], NEXT);
        return () => {
            if (!around.leaving) part(element);
        };
    }, [around]);
    return (
        <Tag ref={ref} {...rest}>
            {children}
        </Tag>
    );
}
