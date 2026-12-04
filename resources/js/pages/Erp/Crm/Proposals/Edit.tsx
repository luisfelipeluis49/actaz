import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import {
    ClauseFields,
    Errors,
    FeeFields,
    FeeResult,
    LiveFees,
    ReferenceFields,
    linkClass,
    panelClass,
    primaryClass,
    proposalPath,
    type Assessment,
    type Opportunity,
    type Parties,
    type PricingOptions,
    type Terms,
    type Version,
} from '../../../../components/crm/ProposalFields';
import { proposalText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props extends PricingOptions {
    firm: { name: string };
    opportunity: Opportunity;
    proposal: Version;
    terms: Terms;
    review: { parties: Parties; assessment: Assessment };
    digest: string;
}

export default function Edit(props: Props) {
    return <Editor key={props.digest} {...props} />;
}

function Editor(props: Props) {
    const { firm, opportunity, proposal, terms, review, digest } = props;
    const base = proposalPath(opportunity.id);
    const href = `${base}/${proposal.id}`;
    const edit = useForm({ terms });
    const send = useForm({ digest, confirmations: [] as string[] });
    const findings = review.assessment.findings;
    const warnings = findings.filter((finding) => finding.severity === 'WARN');
    const blocked = findings.some((finding) => finding.severity === 'BLOCK');
    const change = (next: Terms) => edit.setData('terms', next);
    function save(e: FormEvent<HTMLFormElement>) {
        e.preventDefault();
        edit.patch(href, { preserveScroll: true });
    }
    function issue(e: FormEvent<HTMLFormElement>) {
        e.preventDefault();
        send.post(`${href}/enviar`, { preserveScroll: true });
    }
    return (
        <ErpLayout compact firmName={firm.name} title={text.edit}>
            <div className="mx-auto max-w-6xl space-y-4">
                <Link href={base} className={linkClass}>
                    {text.back}
                </Link>
                <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)]">
                    <form className={panelClass} onSubmit={save} aria-labelledby="edit-proposal-heading">
                        <h2 id="edit-proposal-heading" className="text-lg font-semibold">
                            {opportunity.title} · {text.version} {proposal.version}
                        </h2>
                        <p className="text-sm text-slate-700">{text.privacy}</p>
                        <ClauseFields terms={edit.data.terms} onChange={change} />
                        <FeeFields
                            fee={edit.data.terms.fee}
                            area={opportunity.practice_area}
                            onChange={(fee) => change({ ...edit.data.terms, fee })}
                        />
                        <ReferenceFields
                            value={edit.data.terms}
                            options={props}
                            onChange={(reference) => change({ ...edit.data.terms, ...reference })}
                        />
                        <Errors errors={edit.errors} />
                        <button type="submit" disabled={edit.processing || send.processing} className={primaryClass}>
                            {text.save}
                        </button>
                    </form>
                    <form onSubmit={issue} className={panelClass} aria-labelledby="review-proposal-heading">
                        <h2 id="review-proposal-heading" className="text-lg font-semibold">
                            {text.review}
                        </h2>
                        <dl className="grid gap-2 text-sm">
                            <div>
                                <dt className="font-semibold">{text.client}</dt>
                                <dd>{review.parties.client}</dd>
                            </div>
                            <div>
                                <dt className="font-semibold">{text.firm}</dt>
                                <dd>{review.parties.firm}</dd>
                            </div>
                            <div>
                                <dt className="font-semibold">{text.lawyer}</dt>
                                <dd>
                                    {[review.parties.lawyer, review.parties.oab ?? text.missingOab]
                                        .filter(Boolean)
                                        .join(' · ')}
                                </dd>
                            </div>
                        </dl>
                        {edit.isDirty ? (
                            <>
                                <p role="status" className="text-sm font-medium">
                                    {text.saveFirst}
                                </p>
                                <LiveFees
                                    opportunityId={opportunity.id}
                                    fee={edit.data.terms.fee}
                                    service_uf={edit.data.terms.service_uf}
                                    minimum_id={edit.data.terms.minimum_id}
                                />
                            </>
                        ) : (
                            <FeeResult assessment={review.assessment}>
                                {(finding) =>
                                    finding.severity === 'WARN' && (
                                        <label className="mt-2 flex items-center gap-2 text-sm font-medium">
                                            <input
                                                type="checkbox"
                                                checked={send.data.confirmations.includes(finding.code)}
                                                onChange={(e) =>
                                                    send.setData(
                                                        'confirmations',
                                                        e.target.checked
                                                            ? [...send.data.confirmations, finding.code]
                                                            : send.data.confirmations.filter(
                                                                  (code) => code !== finding.code,
                                                              ),
                                                    )
                                                }
                                            />
                                            {text.confirmed}
                                        </label>
                                    )
                                }
                            </FeeResult>
                        )}
                        <Errors errors={send.errors} />
                        <p className="text-sm text-slate-700">{text.sendingNote}</p>
                        <button
                            className={primaryClass}
                            type="submit"
                            disabled={
                                blocked ||
                                edit.isDirty ||
                                edit.processing ||
                                send.processing ||
                                warnings.length !== send.data.confirmations.length
                            }
                        >
                            {text.send}
                        </button>
                    </form>
                </div>
            </div>
        </ErpLayout>
    );
}
