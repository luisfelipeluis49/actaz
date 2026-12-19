import type { InertiaFormProps } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { proposalText as text } from '../../i18n/proposals';
import {
    type Assessment,
    ClauseFields,
    Errors,
    FeeFields,
    FeeResult,
    type Finding,
    LiveFees,
    type Opportunity,
    panelClass,
    type Parties,
    type PricingOptions,
    primaryClass,
    ReferenceFields,
    type Terms,
    type Version,
} from './ProposalFields';

export type EditForm = InertiaFormProps<{ terms: Terms }>;
export type SendForm = InertiaFormProps<{ digest: string; confirmations: string[] }>;

const headingClass = 'font-serif text-xl leading-tight text-foreground';

type EditPanelProps = {
    edit: EditForm;
    busy: boolean;
    opportunity: Opportunity;
    proposal: Version;
    options: PricingOptions;
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

export function EditPanel({ edit, busy, opportunity, proposal, options, onSubmit }: EditPanelProps) {
    const terms = edit.data.terms;
    const change = (next: Terms) => edit.setData('terms', next);
    return (
        <form className={panelClass} onSubmit={onSubmit} aria-labelledby="edit-proposal-heading">
            <h2 id="edit-proposal-heading" className={headingClass}>
                {opportunity.title} · {text.version} {proposal.version}
            </h2>
            <p className="text-sm text-foreground-muted">{text.privacy}</p>
            <ClauseFields terms={terms} onChange={change} />
            <FeeFields fee={terms.fee} area={opportunity.practice_area} onChange={(fee) => change({ ...terms, fee })} />
            <ReferenceFields
                value={terms}
                options={options}
                onChange={(reference) => change({ ...terms, ...reference })}
            />
            <Errors errors={edit.errors} />
            <button type="submit" disabled={busy} className={primaryClass}>
                {text.save}
            </button>
        </form>
    );
}

function PartyList({ parties }: { parties: Parties }) {
    const rows = [
        [text.client, parties.client],
        [text.firm, parties.firm],
        [text.lawyer, [parties.lawyer, parties.oab ?? text.missingOab].filter(Boolean).join(' · ')],
    ];
    return (
        <dl className="grid gap-2 text-sm">
            {rows.map(([label, value]) => (
                <div key={label}>
                    <dt className="font-semibold">{label}</dt>
                    <dd>{value}</dd>
                </div>
            ))}
        </dl>
    );
}

function WarningConfirm({ finding, send }: { finding: Finding; send: SendForm }) {
    const confirmations = send.data.confirmations;
    return (
        <label className="mt-2 flex items-center gap-2 text-sm font-medium">
            <input
                type="checkbox"
                className="ax-focus-ring size-4 accent-primary"
                checked={confirmations.includes(finding.code)}
                onChange={(e) =>
                    send.setData(
                        'confirmations',
                        e.target.checked
                            ? [...confirmations, finding.code]
                            : confirmations.filter((code) => code !== finding.code),
                    )
                }
            />
            {text.confirmed}
        </label>
    );
}

type ReviewProps = {
    edit: EditForm;
    send: SendForm;
    opportunityId: number;
    review: { parties: Parties; assessment: Assessment };
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

function AssessmentView({ edit, send, opportunityId, review }: Omit<ReviewProps, 'onSubmit'>) {
    if (!edit.isDirty) {
        return (
            <FeeResult assessment={review.assessment}>
                {(finding) => finding.severity === 'WARN' && <WarningConfirm finding={finding} send={send} />}
            </FeeResult>
        );
    }
    const { fee, service_uf, minimum_id } = edit.data.terms;
    return (
        <>
            <p role="status" className="text-sm font-medium">
                {text.saveFirst}
            </p>
            <LiveFees opportunityId={opportunityId} fee={fee} service_uf={service_uf} minimum_id={minimum_id} />
        </>
    );
}

/** Review and send: parties, the saved assessment (or a live one while edits are unsaved) and confirmations. */
export function ReviewPanel(props: ReviewProps) {
    const { edit, send, review } = props;
    const findings = review.assessment.findings;
    const warnings = findings.filter((finding) => finding.severity === 'WARN');
    const blocked = findings.some((finding) => finding.severity === 'BLOCK');
    const unconfirmed = warnings.length !== send.data.confirmations.length;
    return (
        <form onSubmit={props.onSubmit} className={panelClass} aria-labelledby="review-proposal-heading">
            <h2 id="review-proposal-heading" className={headingClass}>
                {text.review}
            </h2>
            <PartyList parties={review.parties} />
            <AssessmentView {...props} />
            <Errors errors={send.errors} />
            <p className="text-sm text-foreground-muted">{text.sendingNote}</p>
            <button
                className={primaryClass}
                type="submit"
                disabled={blocked || edit.isDirty || edit.processing || send.processing || unconfirmed}
            >
                {text.send}
            </button>
        </form>
    );
}
