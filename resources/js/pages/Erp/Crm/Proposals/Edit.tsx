import { Head, Link } from '@inertiajs/react';

import { DraftEditor } from '../../../../components/crm/proposals/DraftEditor';
import type { Review } from '../../../../components/crm/proposals/DraftReview';
import {
    numberOf,
    type Opportunity,
    type PricingOptions,
    proposalPath,
    type Terms,
    type Version,
} from '../../../../components/crm/proposals/types';
import { draftText, proposalListText } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props extends PricingOptions {
    firm: { name: string };
    opportunity: Opportunity;
    proposal: Version;
    terms: Terms;
    review: Review;
    digest: string;
}

export default function Edit({ firm, opportunity, proposal, terms, review, digest, ...options }: Props) {
    const title = proposalListText.numbered(numberOf(proposal));
    const description = (
        <p>
            {draftText.draftOf(proposal.version)}
            <Link
                href={proposalPath(opportunity.id)}
                className="ax-focus-ring rounded-sm font-medium text-foreground underline underline-offset-2"
            >
                {opportunity.title}
            </Link>
        </p>
    );
    return (
        <ErpLayout firmName={firm.name} title={title} description={description}>
            <Head title={title} />
            <DraftEditor key={proposal.id} {...{ opportunity, proposal, terms, review, digest, options }} />
        </ErpLayout>
    );
}
