import { nextMonthlyDue } from '../../../finance/part-b/dates';
import { centsInput, parseBrlCents } from '../../../finance/part-b/money';
import type { StandingFee } from './types';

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
    /** Who agreed that fixed fee, when it is not the client of the case now. */
    fixed_client: string | null;
    agreed_month: string | null;
    first_month: string | null;
    last_month: string | null;
    /** The month in which the case was closed. */
    closed_in: string | null;
    pauses: { from_month: string; to_month: string | null }[];
    /** The months of which nothing is left to charge. */
    billed_months: string[];
    instalments: {
        id: number;
        number: number;
        total: number;
        due_on: string;
        amount_cents: string;
        /** What nothing charges yet. */
        rest_cents: string;
        /** Who agreed it, when that is not the client of the case now. */
        client: string | null;
        /** `anterior`: of another fee, can only be given up. `cobrada`: whole or in part. `desistida`: given up. */
        hold: 'aberta' | 'anterior' | 'cobrada' | 'desistida';
    }[];
    /** Typed by a person for the fixed fee in force. */
    charged_before_cents: string;
    /** What is charged of the fixed fee in force. */
    billed_cents: string;
    /** What the firm gave up of it. */
    given_up_cents: string;
    left_cents: string | null;
    /** What is left in instalments that the form does not change, because a part of them is charged. */
    kept_cents: string;
    /** What replaced fixed fees left without an instalment, by their version. */
    unplanned: { version: number; amount_cents: string; client: string | null }[];
    /**
     * The fixed fees for which more was charged than their price, with the cents above it. One with a new price that
     * is used up exactly has 0 until somebody saves the plan.
     */
    above_price: { version: number; amount_cents: string; client: string | null }[];
    missing: MissingFee[];
    /** The version that does not say whether it replaces the fee before it. */
    unanswered_version: number | null;
    /** The fees that this version can take the place of. */
    earlier_fees: StandingFee[];
    /** What an amount charged beside the invoices can stand for. */
    open_sources: FeeSource[];
};

export type MissingFee =
    | 'sem_cobranca'
    | 'cobranca_diferente'
    | 'sem_resposta'
    | 'fora_do_periodo'
    | 'parcelas_substituidas'
    | 'fixo_sem_cobranca'
    | 'fixo_ja_cobrado'
    | 'abatimento_desfeito';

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
    /** Instalments of an earlier fee that nobody will charge. */
    given_up: number[];
    /** The versions of `unplanned` that nobody will charge. */
    given_up_rests: number[];
    charged_before_brl: string;
};

/** `2027-03` → `03/2027`. */
export const monthPt = (month: string) => month.slice(0, 7).split('-').reverse().join('/');

/** The form as the plan stands: only the instalments of the fee in force that nothing charges can change. */
export function planInput(plan: BillingPlan): PlanInput {
    const open = plan.instalments.filter(({ hold }) => hold === 'aberta');
    const typed = open.map((part) => ({ due_on: part.due_on, amount_brl: centsInput(part.amount_cents) }));
    const left = leftCents(plan, centsInput(plan.charged_before_cents));
    const first = plan.fixed_cents !== null && typed.length === 0 && left > 0n;
    return {
        revision: plan.revision,
        first_month: plan.first_month ?? '',
        last_month: plan.last_month ?? '',
        pauses: plan.pauses.map((pause) => ({ from_month: pause.from_month, to_month: pause.to_month ?? '' })),
        open_instalments: open.map(({ id }) => id),
        instalments: first ? [{ due_on: '', amount_brl: centsInput(left.toString()) }] : typed,
        given_up: [],
        given_up_rests: [],
        charged_before_brl: centsInput(plan.charged_before_cents),
    };
}

/** What the open instalments must add up to, with the amount already charged as it is typed now. */
export function leftCents(plan: BillingPlan, chargedBefore: string): bigint {
    const parts = [parseBrlCents(chargedBefore) ?? '0', plan.billed_cents, plan.given_up_cents, plan.kept_cents];
    const left = parts.reduce((rest, cents) => rest - BigInt(cents), BigInt(plan.fixed_cents ?? '0'));
    return left > 0n ? left : 0n;
}

/** What the client of the case was charged of the fixed fee in force; `null` when that is nothing. */
export function chargedOfFixed(plan: BillingPlan | null): string | null {
    if (!plan || plan.fixed_cents === null || plan.fixed_client !== null) return null;
    const charged = BigInt(plan.billed_cents) + BigInt(plan.charged_before_cents);
    return charged > 0n ? charged.toString() : null;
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
