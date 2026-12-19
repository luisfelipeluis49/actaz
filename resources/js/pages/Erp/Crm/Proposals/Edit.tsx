import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import {
    linkClass,
    proposalPath,
    type Assessment,
    type Opportunity,
    type Parties,
    type PricingOptions,
    type Terms,
    type Version,
} from '../../../../components/crm/ProposalFields';
import { EditPanel, ReviewPanel } from '../../../../components/crm/ProposalReview';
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

function submitWith(e: FormEvent<HTMLFormElement>, action: () => void) {
    e.preventDefault();
    action();
}

function Editor(props: Props) {
    const { firm, opportunity, proposal, terms, review, digest } = props;
    const base = proposalPath(opportunity.id);
    const href = `${base}/${proposal.id}`;
    const edit = useForm({ terms });
    const send = useForm({ digest, confirmations: [] as string[] });
    const save = (e: FormEvent<HTMLFormElement>) => submitWith(e, () => edit.patch(href, { preserveScroll: true }));
    const issue = (e: FormEvent<HTMLFormElement>) =>
        submitWith(e, () => send.post(`${href}/enviar`, { preserveScroll: true }));
    return (
        <ErpLayout compact firmName={firm.name} title={text.edit}>
            <div className="mx-auto max-w-6xl space-y-4">
                <Link href={base} className={linkClass}>
                    {text.back}
                </Link>
                <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)]">
                    <EditPanel
                        edit={edit}
                        busy={edit.processing || send.processing}
                        opportunity={opportunity}
                        proposal={proposal}
                        options={props}
                        onSubmit={save}
                    />
                    <ReviewPanel
                        edit={edit}
                        send={send}
                        opportunityId={opportunity.id}
                        review={review}
                        onSubmit={issue}
                    />
                </div>
            </div>
        </ErpLayout>
    );
}
