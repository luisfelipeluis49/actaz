export interface HearingView {
    id: number;
    legal_case_id: number;
    case_title: string | null;
    case_number: string | null;
    hearing_type: string;
    mode: string;
    status: string;
    /** Local (America/Sao_Paulo) day, `YYYY-MM-DD`. */
    date: string;
    start_time: string;
    end_time: string | null;
    starts_local: string;
    ends_local: string | null;
    location: string | null;
    link: string | null;
    outcome_notes: string | null;
    responsible_user_id: number | null;
    responsible_name: string | null;
}

export interface ExaminationView {
    id: number;
    legal_case_id: number;
    case_title: string | null;
    case_number: string | null;
    expert_name: string;
    specialty: string | null;
    appointment_order_date: string | null;
    examination_date: string | null;
    examination_time: string | null;
    examination_local: string | null;
    examination_place: string | null;
    report_due_on: string | null;
    assistant_expert_name: string | null;
    fee_cents: number | null;
    currency: string;
    status: string;
    notes: string | null;
    responsible_user_id: number | null;
    responsible_name: string | null;
}

export interface MemberOption {
    id: number;
    name: string;
}

export interface CaseOption {
    id: number;
    title: string;
    case_number: string | null;
}

export interface DerivedRule {
    code: string;
    title: string;
    legal_basis: string;
    trigger_event: string;
    length: number;
}

/** A deadline counted back from a hearing (#103, F4). */
export interface HearingRule {
    code: string;
    title: string;
    legal_basis: string;
    actor: string;
    hearing_type: string;
    length: number;
}

export interface CourtEventsSection {
    hearings: HearingView[];
    examinations: ExaminationView[];
    derived_rules: DerivedRule[];
    hearing_rules?: HearingRule[];
    can_manage: boolean;
    can_create_deadlines: boolean;
    /** The rules above are the ones of the CPC: in a criminal case they are not on offer (#519). */
    criminal?: boolean;
}
