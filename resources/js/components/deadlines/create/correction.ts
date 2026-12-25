import { BACKWARD_TRIGGER, type CreateData, initialCreateData, withFormKind } from './options';

/** The dates in force of the deadline being corrected. */
export interface CurrentDates {
    id: number;
    fatal_deadline: string;
    soft_deadline: string;
    set_by_hand: boolean;
    /** Changes with the dates and the facts. */
    revision: string;
}

/** The stored facts; a deadline from before the engine may lack some. */
export interface StoredFacts {
    title: string;
    kind: string;
    trigger_kind: string | null;
    trigger_date: string | null;
    length: number | null;
    unit: string | null;
    doubled_reason: string | null;
    substantive_nature: string | null;
    recess_rule: string | null;
    /** `null` when it is the court of the case number. */
    court_ref: string | null;
    soft_offset_days: number;
    alternate_trigger_kind: string | null;
    alternate_trigger_date: string | null;
    personal_intimation: boolean;
}

/** The form with what is stored. A missing fact stays empty: its usual value would be a guess. */
export function correctionData(caseId: number, facts: StoredFacts, criminalCount: boolean): CreateData {
    const usual = initialCreateData(caseId);
    const stored: CreateData = {
        ...usual,
        title: facts.title,
        kind: facts.kind,
        trigger_kind: facts.trigger_kind ?? '',
        trigger_date: facts.trigger_date ?? '',
        length: facts.length === null ? '' : String(facts.length),
        unit: facts.unit ?? '',
        doubled_reason: facts.doubled_reason ?? '',
        // Not a guess: the engine reads a deadline stored without a nature as judicial (#98).
        substantive_nature: facts.substantive_nature ?? usual.substantive_nature,
        recess_rule: facts.recess_rule ?? '',
        court_ref: facts.court_ref ?? '',
        soft_offset_days: String(facts.soft_offset_days),
        alternate_trigger_kind: facts.alternate_trigger_kind ?? '',
        alternate_trigger_date: facts.alternate_trigger_date ?? '',
        personal_intimation: facts.personal_intimation,
    };
    return criminalCount ? withoutLength(stored) : stored;
}

/**
 * From the list of civil counts in criminal cases. The length goes when the kind changes: an appeal has 15 business days
 * in the CPC and 5 days in the CPP (art. 593).
 */
const withoutLength = (stored: CreateData) =>
    stored.kind === 'criminal' ? stored : { ...withFormKind(stored, 'criminal'), length: '' };

type Trigger = { value: string; label: string };

/** A deadline counted back from a hearing keeps that count on offer. */
export function storedTriggers(offered: Trigger[], facts: StoredFacts): Trigger[] {
    return facts.trigger_kind === BACKWARD_TRIGGER.value ? [BACKWARD_TRIGGER, ...offered] : offered;
}
