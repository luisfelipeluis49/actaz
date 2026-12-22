/** Things that travel on this module's screens: a copy flies while the real one waits out of sight. */
import { TEMPO } from '../motion';
import { land, lift } from '../motion/surface';

/** Keeps an element out of sight while its copy is on the way. Returns how to show it. */
export function veil(element: HTMLElement): () => void {
    const hidden = element.animate([{ opacity: 0 }, { opacity: 0 }], { duration: 1, fill: 'forwards' });
    return () => hidden.cancel();
}

/** A line has no surface of its own: the dialog's paper is gone by the time the copy lands on it. */
function shedPaper(copy: HTMLElement) {
    const { backgroundColor, boxShadow, borderColor } = getComputedStyle(copy);
    const paper = { backgroundColor, boxShadow, borderColor };
    const bare = { backgroundColor: 'transparent', boxShadow: '0 0 0 0 transparent', borderColor: 'transparent' };
    copy.animate([{ ...paper }, { ...paper, offset: 0.2 }, { ...bare, offset: 0.55 }, bare], {
        duration: TEMPO.fold.duration,
        fill: 'forwards',
    });
}

/** The dialog around a saved form turns into the line that the form has become. */
export function becomeLine(form: HTMLElement | null, line: HTMLElement | null, close: () => void): void {
    const dialog = form?.closest('dialog');
    const lifted = line && dialog ? lift(dialog) : null;
    if (!lifted || !line || !dialog) return close();
    // Already closed when React lets it go, so it does not fold into its button as well.
    dialog.close();
    // The list makes a new line slide in; here the dialog brings it, so it must be at its place already.
    for (const arrival of line.getAnimations()) arrival.finish();
    land(lifted, line, veil(line));
    shedPaper(lifted.copy);
    close();
}
