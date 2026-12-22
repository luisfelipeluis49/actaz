import { canAnimate, FADE_IN } from '../motion';

/** Words that somebody else put in the field come into focus; what the person types is just there. */
export function fillIn(field: HTMLElement | null): void {
    if (field && canAnimate()) field.animate([{ color: 'transparent' }, {}], FADE_IN);
}
