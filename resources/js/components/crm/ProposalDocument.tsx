import { feeModes, proposalStatuses, proposalText as text } from '../../i18n/proposals';
import { formatCurrencyBRL, formatDateBR } from '../../i18n/pt-BR';
import type { Parties, Terms, Version } from './ProposalFields';

export interface DocumentProps {
    proposal: Version;
    terms: Terms;
    parties: Parties;
    contractual_cents: number | null;
}

const percentage = (bps: number) =>
    new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 2 }).format(bps / 100) + '%';

export function ProposalDocument({ proposal, terms, parties, contractual_cents }: DocumentProps) {
    const { fee } = terms;
    const rows = [
        [text.client, parties.client],
        [text.firm, parties.firm],
        [text.lawyer, [parties.lawyer, parties.oab].filter(Boolean).join(' · ')],
        [text.status, proposalStatuses[proposal.status]],
        [text.sentOn, proposal.sent_on && formatDateBR(proposal.sent_on)],
        [text.validUntil, proposal.valid_until && formatDateBR(proposal.valid_until)],
        [
            text.acceptedOn,
            proposal.status === 'accepted' && proposal.resolved_on ? formatDateBR(proposal.resolved_on) : null,
        ],
        [
            text.rejectedOn,
            proposal.status === 'rejected' && proposal.resolved_on ? formatDateBR(proposal.resolved_on) : null,
        ],
        [text.object, terms.object],
        [text.scope, terms.scope === 'all' ? text.allInstances : terms.instance],
        [text.mode, fee.mode && feeModes[fee.mode]],
        [
            text.fixedAmount,
            (fee.mode === 'fixo' || fee.mode === 'hibrido') && fee.fixed_cents !== null
                ? formatCurrencyBRL(fee.fixed_cents)
                : null,
        ],
        [
            text.hourlyRate,
            fee.mode === 'por_hora' && fee.fixed_cents !== null ? formatCurrencyBRL(fee.fixed_cents) : null,
        ],
        [
            text.monthlyRate,
            fee.mode === 'mensal_partido' && fee.fixed_cents !== null ? formatCurrencyBRL(fee.fixed_cents) : null,
        ],
        [text.hours, fee.mode === 'por_hora' ? fee.units : null],
        [text.months, fee.mode === 'mensal_partido' ? fee.units : null],
        [
            text.claimAmount,
            fee.mode === 'percentual_sobre_valor_causa' && fee.claim_cents !== null
                ? formatCurrencyBRL(fee.claim_cents)
                : null,
        ],
        [
            text.percentage,
            fee.mode === 'percentual_sobre_valor_causa' && fee.percentage_bps !== null
                ? percentage(fee.percentage_bps)
                : null,
        ],
        [
            text.successPercentage,
            (fee.mode === 'exito' || fee.mode === 'hibrido') && fee.percentage_bps !== null
                ? percentage(fee.percentage_bps)
                : null,
        ],
        [text.successMoney, fee.mode === 'exito' || fee.mode === 'hibrido' ? text.yes : null],
        [text.estimated, contractual_cents !== null ? formatCurrencyBRL(contractual_cents) : null],
        [text.payment, terms.payment],
        [text.expenses, terms.expenses_included ? text.yes : text.no],
        [text.courtCosts, terms.court_costs_included ? text.yes : text.no],
        [text.settlement, terms.settlement],
        [text.sucumbencia, terms.sucumbencia],
        [text.adjustment, terms.adjustment_termination],
    ] as const;

    return (
        <article className="min-w-0 space-y-4 [overflow-wrap:anywhere]">
            <h2 className="text-xl font-semibold">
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
