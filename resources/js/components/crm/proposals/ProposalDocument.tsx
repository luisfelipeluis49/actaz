import { proposalText as text } from '../../../i18n/proposals';
import {
    clauseRows,
    type DocumentProps,
    feeRows,
    partyRows,
    progressRows,
    serviceRows,
    totalRow,
} from './document-rows';
import { numberOf } from './types';

const parts = [partyRows, progressRows, serviceRows, feeRows, (props: DocumentProps) => [totalRow(props)], clauseRows];

/** The proposal on paper: solid, legible, two columns. */
export function ProposalDocument(props: DocumentProps) {
    const { proposal } = props;
    const rows = parts.flatMap((part) => part(props));
    return (
        <article className="min-w-0 space-y-4 text-foreground [overflow-wrap:anywhere] print:text-black">
            <h2 className="font-serif text-2xl leading-tight">
                {text.proposal} {numberOf(proposal)} · {text.version} {proposal.version}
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
