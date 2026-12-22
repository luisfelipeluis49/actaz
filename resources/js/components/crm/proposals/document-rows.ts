import { formatCurrencyBRL, formatDateBR } from '../../../i18n/pt-BR';
import { feeModes, proposalStatuses, proposalText as text } from '../../../i18n/proposals';
import type { Parties, Terms, Version } from './types';

export interface DocumentProps {
    proposal: Version;
    terms: Terms;
    parties: Parties;
    contractual_cents: number | null;
}

/** `null`: this proposal has nothing to say about it. */
export type Row = readonly [label: string, value: string | number | null];

const percentage = new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 2 });
const money = (cents: number | null, when = true) => (when && cents !== null ? formatCurrencyBRL(cents) : null);
const percent = (bps: number | null, when: boolean) =>
    when && bps !== null ? `${percentage.format(bps / 100)}%` : null;
const yesNo = (answer: boolean | null) => (answer ? text.yes : text.no);

export const partyRows = ({ parties }: DocumentProps, between = ' · '): Row[] => [
    [text.client, parties.client],
    [text.firm, parties.firm],
    [text.lawyer, [parties.lawyer, parties.oab].filter(Boolean).join(between)],
];

export function progressRows({ proposal }: DocumentProps): Row[] {
    const on = (date: string | null) => date && formatDateBR(date);
    const resolved = (status: Version['status']) => (proposal.status === status ? on(proposal.resolved_on) : null);
    return [
        [text.status, proposalStatuses[proposal.status]],
        [text.sentOn, on(proposal.sent_on)],
        [text.validUntil, on(proposal.valid_until)],
        [text.acceptedOn, resolved('accepted')],
        [text.rejectedOn, resolved('rejected')],
    ];
}

export const serviceRows = ({ terms }: DocumentProps): Row[] => [
    [text.object, terms.object],
    [text.scope, terms.scope === 'all' ? text.allInstances : terms.instance],
];

export function feeRows({ terms: { fee } }: DocumentProps): Row[] {
    const success = fee.mode === 'exito' || fee.mode === 'hibrido';
    const claim = fee.mode === 'percentual_sobre_valor_causa';
    return [
        [text.mode, fee.mode && feeModes[fee.mode]],
        [text.fixedAmount, money(fee.fixed_cents, fee.mode === 'fixo' || fee.mode === 'hibrido')],
        [text.hourlyRate, money(fee.fixed_cents, fee.mode === 'por_hora')],
        [text.monthlyRate, money(fee.fixed_cents, fee.mode === 'mensal_partido')],
        [text.hours, fee.mode === 'por_hora' ? fee.units : null],
        [text.months, fee.mode === 'mensal_partido' ? fee.units : null],
        [text.claimAmount, money(fee.claim_cents, claim)],
        [text.percentage, percent(fee.percentage_bps, claim)],
        [text.successPercentage, percent(fee.percentage_bps, success)],
        [text.successMoney, success ? text.yes : null],
    ];
}

export const totalRow = ({ contractual_cents }: DocumentProps): Row => [text.estimated, money(contractual_cents)];

export const clauseRows = ({ terms }: DocumentProps): Row[] => [
    [text.payment, terms.payment],
    [text.expenses, yesNo(terms.expenses_included)],
    [text.courtCosts, yesNo(terms.court_costs_included)],
    [text.settlement, terms.settlement],
    [text.sucumbencia, terms.sucumbencia],
    [text.adjustment, terms.adjustment_termination],
];
