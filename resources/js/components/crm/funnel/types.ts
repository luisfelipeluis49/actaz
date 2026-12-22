import type { practiceAreas } from '../../../i18n/crm';
import type { ConflictBlock } from '../ConflictResults';

export interface Stage {
    id: number;
    name: string;
    kind: 'open' | 'won' | 'lost';
    lawyer_only: boolean;
}

export interface FunnelCard {
    assistant_membership_id: number | null;
    id: number;
    contact_id: number;
    contact_name: string;
    title: string;
    stage_id: number;
    practice_area: keyof typeof practiceAreas;
    responsible_member_id: number | null;
    responsible_name: string | null;
    age_days: number;
    next_follow_up_on: string | null;
    follow_up_due: boolean;
    required_checklist_pending_count: number;
}

/** Outcomes too old for the board, counted by what the filters can choose. */
export interface OlderOutcomes {
    stage_id: number;
    practice_area: FunnelCard['practice_area'];
    responsible_member_id: number | null;
    count: number;
}

export interface MovePermissions {
    can_move: boolean;
    assistant_member_id: number;
    can_perform_legal_triage: boolean;
}

export type CardConflict = { cardId: number; report: ConflictBlock } | null;
