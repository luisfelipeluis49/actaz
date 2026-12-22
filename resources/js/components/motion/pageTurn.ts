/**
 * Page changes (#391). The screen that leaves dissolves over the one that arrives, which builds
 * itself part by part; a link that names its page travels into the page's title. The browser's view
 * transitions do the dissolve, so the shell stays live and usable all along.
 */
import { cascade, PAGE_FIRST_MS } from './cascade';
import { recentPress } from './press';
import { canAnimate } from './tempo';

/** What a visit asks for; a subset of Inertia's visit options. */
type Visit = {
    async?: boolean;
    prefetch?: boolean;
    only?: string[];
    except?: string[];
    preserveState?: unknown;
};

const TITLE = 'ax-title';
/** Longer texts are paragraphs or whole cards, not the name of a page. */
const TITLE_MAX = 90;

let running: ViewTransition | null = null;
let titleTravels = false;
/** The screen in front of the user, and the one Inertia has announced to take its place. */
let shown = '';
let announced = '';

if (typeof document !== 'undefined') {
    document.addEventListener('inertia:beforeUpdate', (event) => {
        announced = (event as CustomEvent<{ page: { component: string } }>).detail.page.component;
    });
}

/** Background work (polls, prefetches, partial reloads) never moves the screen. */
export function movesTheScreen({ async, prefetch, only, except }: Visit): boolean {
    return !async && !prefetch && !only?.length && !except?.length;
}

/** The pressed link, when it is the name of the page it opens. */
function namingLink(): HTMLElement | null {
    const link = recentPress()?.control;
    if (!link?.isConnected || link.tagName !== 'A' || !link.closest('main')) return null;
    const text = link.textContent?.trim() ?? '';
    return text.length > 0 && text.length <= TITLE_MAX ? link : null;
}

function finish(transition: ViewTransition) {
    if (running !== transition) return;
    running = null;
    titleTravels = false;
    delete document.documentElement.dataset.turning;
    document.querySelectorAll<HTMLElement>('main h1').forEach((h1) => h1.style.removeProperty('view-transition-name'));
}

/** A modal that closes with its answer folds into its button instead: that is movement enough. */
const isModalOpen = () => document.querySelector('dialog[open]') !== null;

/** The same screen with new data (a filter, a saved form) stays: its own parts move (soften.ts, rows.ts). */
const stays = ({ preserveState }: Visit) => preserveState === true && announced !== '' && announced === shown;

function turn(transition: ViewTransition, visit: Visit) {
    if (!canAnimate() || isModalOpen() || stays(visit)) return transition.skipTransition();
    running = transition;
    document.documentElement.dataset.turning = '';
    const link = namingLink();
    titleTravels = link !== null;
    link?.style.setProperty('view-transition-name', TITLE);
    const end = () => finish(transition);
    transition.finished.then(end, end);
}

/** Inertia's default options for every visit (resources/js/app.tsx). */
export function visitOptions(_href: string, options: Visit): { viewTransition?: (transition: ViewTransition) => void } {
    const inShell = typeof document !== 'undefined' && document.querySelector('[data-ui-app] main') !== null;
    return inShell && movesTheScreen(options) ? { viewTransition: (transition) => turn(transition, options) } : {};
}

/** A screen that has just been mounted builds itself: title first, then its sections. */
export function enterScreen(screen: HTMLElement, component: string): void {
    shown = component;
    const title = screen.querySelector<HTMLElement>('h1');
    if (titleTravels && title) title.style.setProperty('view-transition-name', TITLE);
    cascade(screen.firstElementChild ?? screen, PAGE_FIRST_MS);
}
