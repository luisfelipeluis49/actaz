import { contactSources } from '../../../i18n/crm';
import type { interactionDirections, interactionKinds } from '../../../i18n/crm-contact';

export type Kind = keyof typeof interactionKinds;
export type Direction = keyof typeof interactionDirections;

/** What everybody who may see the contact knows about an interaction. */
export interface InteractionMetadata {
    kind: Kind;
    occurred_at: string;
    author: string | null;
    channel?: string | null;
}

export interface VisibleInteraction extends InteractionMetadata {
    id: number;
    direction: Direction;
    summary: string | null;
    corrected: boolean;
    corrects_interaction_id: number | null;
    opportunity_id: number | null;
}

export type Interaction = InteractionMetadata | VisibleInteraction;

export interface InteractionPage {
    current_page: number;
    data: Interaction[];
    next_page_url: string | null;
}

export type OpportunityOption = { id: number; title: string };

/** A person, or the channel it came in by. */
export function interactionAuthor(entry: InteractionMetadata) {
    return entry.author ?? (entry.channel ? contactSources[entry.channel] : null);
}

/** A restricted entry has no id: its kind, time and author stand for it. */
export const keyOf = (entry: Interaction) =>
    'id' in entry ? String(entry.id) : `${entry.kind}-${entry.occurred_at}-${entry.author ?? entry.channel}`;
