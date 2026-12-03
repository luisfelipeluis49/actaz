/** A stagnation alert row (`AlertRow` in `src/http/handlers/law/stagnation_alerts.rs`). */
export interface StagnationAlertRow {
    id: number;
    legal_case_id: number;
    case_title: string;
    case_number: string | null;
    practice_area: string | null;
    responsible_name: string | null;
    last_movement_on: string;
    days_without_movement: number;
    threshold_days: number;
    status: string;
    /** `threshold` (#31) or a statutory kind (#106). */
    kind: string;
    stage: string | null;
    legal_date: string | null;
    dismissed_reason: string | null;
    dismissed_until: string | null;
    can_dismiss: boolean;
}
