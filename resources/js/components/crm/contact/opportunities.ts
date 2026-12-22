import type { lossReasons, opportunityStatuses, practiceAreas } from '../../../i18n/crm';

export interface ContactOpportunity {
    id: number;
    title: string;
    practice_area: keyof typeof practiceAreas;
    responsible_member_id: number | null;
    assistant_membership_id: number | null;
    responsible_name: string | null;
    status: keyof typeof opportunityStatuses;
    loss_reason: keyof typeof lossReasons | null;
    stage_name: string;
}

export interface Member {
    id: number;
    name: string;
}

export interface AssistantOption extends Member {
    supervisor_membership_id: number;
}
