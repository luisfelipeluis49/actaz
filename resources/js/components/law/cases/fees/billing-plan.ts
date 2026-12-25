import { nextMonthlyDue } from '../../../finance/part-b/dates';
import { centsInput, parseBrlCents } from '../../../finance/part-b/money';

/** How a case bills its agreed fee (#519, ADR 0099). Months are `yyyy-mm`. */
export type BillingPlan = {
    /** 0 while nobody has saved one. */
    revision: number;
    /** The case has or had a fee of this kind. */
    bills_months: boolean;
    bills_instalments: boolean;
    /** The fees in force; `null` without one. */
    monthly_cents: string | null;
    fixed_cents: string | null;
    agreed_month: string | null;
    first_month: string | null;
    last_month: string | null;
    /** The month in which the case was closed. */
    closed_in: string | null;
    pauses: { from_month: string; to_month: string | null }[];
    /** On an invoice or charged by a fee event, as `billed` of an instalment. */
    billed_months: string[];
    instalments: {
        id: number;
        number: number;
        total: number;
        due_on: string;
        amount_cents: string;
        billed: boolean;
    }[];
    /** Typed by a person. */
    charged_before_cents: string;
    /** What is charged of the fixed fee in force. */
    billed_cents: string;
    left_cents: string | null;
    missing: MissingFee[];
    /** The version that does not say whether it replaces the fee before it. */
    unanswered_version: number | null;
    /** What a fee event can stand for. */
    open_sources: FeeSource[];
};

export type MissingFee =
    | 'sem_cobranca'
    | 'cobranca_diferente'
    | 'sem_resposta'
    | 'fora_do_periodo'
    | 'parcelas_substituidas';

export type FeeSource = { target: string; description: string; due_on: string | null; amount_cents: string };

export type InstalmentInput = { due_on: string; amount_brl: string };
export type PauseInput = { from_month: string; to_month: string };
export type PlanInput = {
    revision: number;
    first_month: string;
    last_month: string;
    pauses: PauseInput[];
    /** The open instalments that the form took over, so that a newer change is noticed. */
    open_instalments: number[];
    instalments: InstalmentInput[];
    charged_before_brl: string;
};

/** `2027-03` → `03/2027`. */
export const monthPt = (month: string) => month.slice(0, 7).split('-').reverse().join('/');

/** The form as the plan stands: only the instalments that are on no invoice can change. */
export function planInput(plan: BillingPlan): PlanInput {
    const open = plan.instalments.filter(({ billed }) => !billed);
    const typed = open.map((part) => ({ due_on: part.due_on, amount_brl: centsInput(part.amount_cents) }));
    const first = plan.fixed_cents !== null && typed.length === 0 && BigInt(plan.left_cents ?? '0') > 0n;
    return {
        revision: plan.revision,
        first_month: plan.first_month ?? '',
        last_month: plan.last_month ?? '',
        pauses: plan.pauses.map((pause) => ({ from_month: pause.from_month, to_month: pause.to_month ?? '' })),
        open_instalments: open.map(({ id }) => id),
        instalments: first ? [{ due_on: '', amount_brl: centsInput(plan.left_cents ?? '0') }] : typed,
        charged_before_brl: centsInput(plan.charged_before_cents),
    };
}

/** What the open instalments must add up to, with the amount already charged as it is typed now. */
export function leftCents(plan: BillingPlan, chargedBefore: string): bigint {
    const charged = BigInt(parseBrlCents(chargedBefore) ?? '0') + BigInt(plan.billed_cents);
    const left = BigInt(plan.fixed_cents ?? '0') - charged;
    return left > 0n ? left : 0n;
}

export const typedCents = (parts: InstalmentInput[]) =>
    parts.reduce((total, part) => total + BigInt(parseBrlCents(part.amount_brl) ?? '0'), 0n);

/** Equal monthly instalments; the cents left over go to the first one. */
export function divide(total: bigint, count: number, firstDue: string): InstalmentInput[] {
    const each = total / BigInt(count);
    const parts: InstalmentInput[] = [];
    let due = firstDue;
    for (let index = 0; index < count; index += 1) {
        const cents = index === 0 ? each + (total % BigInt(count)) : each;
        parts.push({ due_on: due, amount_brl: centsInput(cents.toString()) });
        due = nextMonthlyDue(due);
    }
    return parts;
}
