import type { followUpCancelReasons, followUpStatuses } from '../../../i18n/crm';

export interface FollowUp {
    id: number;
    opportunity_id: number;
    contact_id: number;
    contact_name: string;
    opportunity_title: string;
    sequence: number;
    due_on: string;
    status: keyof typeof followUpStatuses;
    cancel_reason: keyof typeof followUpCancelReasons | null;
    responsible_member_id: number | null;
    responsible_name: string | null;
    done_at: string | null;
    done_by_name: string | null;
    can_handle: boolean;
}

export const isOpen = ({ status }: FollowUp) => status === 'pending' || status === 'due';
