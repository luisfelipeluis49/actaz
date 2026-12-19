import { feeModes, proposalStatuses, proposalText as text } from '../../i18n/proposals';
import { formatCurrencyBRL, formatDateBR } from '../../i18n/pt-BR';
import type { Parties, Terms, Version } from './ProposalBase';

export interface DocumentProps {
    proposal: Version;
    terms: Terms;
    parties: Parties;
    contractual_cents: number | null;
}

const percentage = (bps: number) =>
    new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 2 }).format(bps / 100) + '%';

type Row = readonly [string, string | number | null | false | undefined];

const money = (cents: number | null, when: boolean) => (when && cents !== null ? formatCurrencyBRL(cents) : null);
const percent = (bps: number | null, when: boolean) => (when && bps !== null ? percentage(bps) : null);

function statusRows({ proposal, terms, parties }: DocumentProps): Row[] {
    const resolved = (status: Version['status']) =>
        proposal.status === status && proposal.resolved_on ? formatDateBR(proposal.resolved_on) : null;
    return [
        [text.client, parties.client],
        [text.firm, parties.firm],
        [text.lawyer, [parties.lawyer, parties.oab].filter(Boolean).join(' · ')],
        [text.status, proposalStatuses[proposal.status]],
        [text.sentOn, proposal.sent_on && formatDateBR(proposal.sent_on)],
        [text.validUntil, proposal.valid_until && formatDateBR(proposal.valid_until)],
        [text.acceptedOn, resolved('accepted')],
        [text.rejectedOn, resolved('rejected')],
        [text.object, terms.object],
        [text.scope, terms.scope === 'all' ? text.allInstances : terms.instance],
        [text.mode, terms.fee.mode && feeModes[terms.fee.mode]],
    ];
}

function feeRows({ terms: { fee } }: DocumentProps): Row[] {
    const success = fee.mode === 'exito' || fee.mode === 'hibrido';
    const claim = fee.mode === 'percentual_sobre_valor_causa';
    return [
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

function clauseRows({ terms, contractual_cents }: DocumentProps): Row[] {
    return [
        [text.estimated, contractual_cents !== null ? formatCurrencyBRL(contractual_cents) : null],
        [text.payment, terms.payment],
        [text.expenses, terms.expenses_included ? text.yes : text.no],
        [text.courtCosts, terms.court_costs_included ? text.yes : text.no],
        [text.settlement, terms.settlement],
        [text.sucumbencia, terms.sucumbencia],
        [text.adjustment, terms.adjustment_termination],
    ];
}

/** The proposal as a document: solid, legible, print-friendly (two columns on paper). */
export function ProposalDocument(props: DocumentProps) {
    const { proposal } = props;
    const rows = [...statusRows(props), ...feeRows(props), ...clauseRows(props)];
    return (
        <article className="min-w-0 space-y-4 text-foreground [overflow-wrap:anywhere] print:text-black">
            <h2 className="font-serif text-2xl leading-tight">
                {text.proposal} {proposal.series_id ?? proposal.id} · {text.version} {proposal.version}
            </h2>
            <dl className="grid gap-3 sm:grid-cols-2 print:grid-cols-2">
                {rows.map(([label, value]) =>
                    value === null ? null : (
                        <div key={label} className="print:break-inside-avoid">
                            <dt className="font-semibold">{label}</dt>
                            <dd className="whitespace-pre-wrap">{value}</dd>
                        </div>
                    ),
                )}
            </dl>
            {proposal.status === 'accepted' && <p className="font-semibold">{text.contract}</p>}
        </article>
    );
}
