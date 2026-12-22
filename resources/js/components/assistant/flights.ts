/**
 * A new card grows out of what was pressed, wherever that is: the composer, a button on the page, a
 * line of the command menu. `grow` of the kit cannot do it, because the list would cut the card on
 * its way in. So a body flies over everything from the pressed control's box and look to the card's,
 * and the real card, already in its place, shows as it lands.
 */
import { canAnimate, FADE_IN, grow, TEMPO } from '../motion';
import { exitLayer, ghostOf } from '../motion/copies';
import { px, whenDone } from '../motion/tempo';
import { EDGE_PX } from './keepInSight';

/** What a control looked like and where it was, taken before the update that changes or removes it. */
type Picture = { box: DOMRect; radius: string; look: HTMLElement };

export type Origin = HTMLElement | null | undefined;

function cornerOf(element: Element, box: DOMRect): string {
    const radius = Number.parseFloat(getComputedStyle(element).borderTopLeftRadius) || 0;
    return px(Math.min(radius, box.height / 2));
}

function pictureOf(origin: Origin): Picture | null {
    if (!origin || !canAnimate()) return null;
    const box = origin.getBoundingClientRect();
    if (box.width === 0) return null;
    const look = ghostOf(origin);
    /* Words that are just giving way to others would be in it twice. */
    for (const leaving of look.querySelectorAll('[inert]')) leaving.remove();
    return { box, radius: cornerOf(origin, box), look };
}

/** The pictures that wait for what will come out of them, and the cards on their way. */
export function createFlights() {
    const waiting = new Map<string, Picture>();
    const flying = new Map<string, Promise<void>>();
    const take = (name: string): Picture | null => {
        const picture = waiting.get(name) ?? null;
        waiting.delete(name);
        return picture;
    };
    return {
        /** Remembers what was pressed. What comes out of it is drawn in the update that follows. */
        leave: (name: string, origin: Origin) => {
            const picture = pictureOf(origin);
            if (!picture) return;
            waiting.set(name, picture);
            /* A line of a menu goes away with it; a button stays where it is. */
            if (origin?.matches('[role="option"]')) origin.style.visibility = 'hidden';
        },
        /** Flies a card in, if something was pressed for it. Call it before the browser paints the card. */
        arrive: (name: string, card: HTMLElement) => {
            const picture = take(name);
            if (picture)
                flying.set(
                    name,
                    land(card, picture).then(() => void flying.delete(name)),
                );
        },
        /** What a card shows must not change on its way: news about it wait for this. */
        landed: (name: string) => flying.get(name) ?? Promise.resolve(),
        /** Opens a surface out of what was pressed for it, or of `home`, which stays where it is. */
        open: (name: string, surface: HTMLElement, home: Origin) => growFrom(surface, take(name) ?? pictureOf(home)),
    };
}

export type Flights = ReturnType<typeof createFlights>;

/** The kit grows a surface out of an element, so the picture is put back for as long as that takes. */
function growFrom(surface: HTMLElement, picture: Picture | null) {
    if (!picture) return grow(surface, { from: null });
    const { box, look } = picture;
    const place = document.createElement('div');
    Object.assign(place.style, {
        position: 'fixed',
        left: px(box.left),
        top: px(box.top),
        width: px(box.width),
        height: px(box.height),
    });
    place.append(look);
    document.body.append(place);
    grow(surface, { from: look, keep: true });
    place.remove();
}

/** Scrolls the card's list so the card is in sight; returns how far the card still travels with it. */
function bringIntoSight(card: HTMLElement, box: DOMRect): number {
    const scroller = card.closest<HTMLElement>('[data-morph-scroll]');
    if (!scroller) return 0;
    const frame = scroller.getBoundingClientRect();
    const above = box.top - frame.top - EDGE_PX;
    const below = Math.min(box.bottom - frame.bottom + EDGE_PX, above);
    const wanted = above < 0 ? above : Math.max(0, below);
    const target = Math.max(0, Math.min(scroller.scrollTop + wanted, scroller.scrollHeight - scroller.clientHeight));
    const distance = target - scroller.scrollTop;
    if (Math.abs(distance) > 1) scroller.scrollTo({ top: target, behavior: 'smooth' });
    return distance;
}

/** The card as it will stand, at its final size inside a body that is still growing. */
function lookOf(card: HTMLElement, box: DOMRect): HTMLElement {
    const look = ghostOf(card);
    look.classList.remove('ax-ghost');
    look.classList.add('ax-flight-card');
    look.style.width = px(box.width);
    look.style.height = px(box.height);
    return look;
}

function reveal(parts: Element[]) {
    parts.forEach((part, i) =>
        part.animate(
            [
                { opacity: 0, transform: 'translateY(8px)' },
                { opacity: 1, transform: 'none' },
            ],
            { ...FADE_IN, delay: 100 + Math.min(i, 6) * 28, fill: 'backwards' },
        ),
    );
}

/** Flies from the picture into the card. */
function land(card: HTMLElement, { box, radius, look }: Picture): Promise<void> {
    const end = card.getBoundingClientRect();
    const top = end.top - bringIntoSight(card, end);
    const body = document.createElement('div');
    body.className = 'ax-flight';
    const arriving = lookOf(card, end);
    body.append(arriving, look);
    const layer = exitLayer();
    layer.append(body);
    card.dataset.flying = '';
    const place = (at: Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>) => ({
        left: px(at.left),
        top: px(at.top),
        width: px(at.width),
        height: px(at.height),
    });
    const travel = body.animate(
        [
            { ...place(box), borderRadius: radius, boxShadow: 'var(--shadow-elev-2)' },
            {
                ...place({ left: end.left, top, width: end.width, height: end.height }),
                borderRadius: cornerOf(card, end),
                boxShadow: getComputedStyle(card).boxShadow,
            },
        ],
        { ...TEMPO.surface, fill: 'forwards' },
    );
    look.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 150, easing: 'ease-out', fill: 'forwards' });
    reveal(Array.from(arriving.children));
    return new Promise((landed) =>
        whenDone([travel], () => {
            delete card.dataset.flying;
            layer.remove();
            landed();
        }),
    );
}
