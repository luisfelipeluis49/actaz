/** Where the assistant's parts are on screen, for the ones that travel to or from each other. */
import type { Group } from './runFacts';
import { groupOf } from './runFacts';
import type { AssistantState } from './state';
import type { AgentRun } from './types';

export const PANEL_ID = 'ax-assistant-panel';

const find = (selector: string) => document.querySelector<HTMLElement>(selector);

/** The control in the top bar that the panel grows out of. */
export const pillButton = () => find('[data-assistant="pill"]');

/** The composer that answers a call for the cursor: the panel's, or the one of an Assistente page. */
export const mainComposer = () => find('[data-assistant="composer"]');

/** Escape in an open list only closes the list, so nothing around it may fold. */
export const isFromList = (target: EventTarget) => (target as Element).tagName === 'SELECT';

/** The cards of the panel, the list page and one conversation remember their folding apart. */
export type Place = 'panel' | 'page' | 'session';

export const cardKey = (place: Place, run: AgentRun) => `${place}:${run.id}`;

/**
 * Whether a card is unfolded: as the person left it, or by what it needs. A card waits unfolded for
 * a decision, and so do the tasks this window started and the one that ended last.
 */
export function isUnfolded(state: AssistantState, run: AgentRun, place: Place): boolean {
    const chosen = state.choices[cardKey(place, run)];
    if (chosen !== undefined) return chosen;
    if (place === 'session') return true;
    const byGroup: Record<Group, boolean> = {
        waiting: true,
        working: state.own.includes(run.id),
        finished: state.spotlight === run.id,
    };
    return byGroup[groupOf(run)];
}
