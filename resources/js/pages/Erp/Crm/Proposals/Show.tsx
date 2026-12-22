import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';

import type { DocumentProps } from '../../../../components/crm/proposals/document-rows';
import { IssuedActions } from '../../../../components/crm/proposals/IssuedActions';
import { type Audit, IssuedAside, type IssuedStatus } from '../../../../components/crm/proposals/IssuedAside';
import { IssuedDocument } from '../../../../components/crm/proposals/IssuedDocument';
import { numberOf, type Opportunity, proposalPath } from '../../../../components/crm/proposals/types';
import { Reveal } from '../../../../components/motion';
import { Notice } from '../../../../components/ui';
import { issuedText as text, proposalListText, proposalText } from '../../../../i18n/proposals';
import { formatDateBR } from '../../../../i18n/pt-BR';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props extends DocumentProps {
    firm: { name: string };
    opportunity: Opportunity;
    audit: Audit | null;
    can_manage: boolean;
    can_revise: boolean;
}

function Story({ proposal, opportunity }: Pick<Props, 'proposal' | 'opportunity'>) {
    const on = (date: string | null) => (date ? formatDateBR(date) : '');
    const dates = { sent: on(proposal.sent_on), valid: on(proposal.valid_until), resolved: on(proposal.resolved_on) };
    return (
        <p>
            {text.story(proposal.version, proposal.status as IssuedStatus, dates)}
            <Link
                href={proposalPath(opportunity.id)}
                className="ax-focus-ring rounded-sm font-medium text-foreground underline underline-offset-2"
            >
                {opportunity.title}
            </Link>
        </p>
    );
}

export default function Show({ firm, opportunity, audit, can_manage, can_revise, ...document }: Props) {
    const { proposal } = document;
    const [refusal, setRefusal] = useState('');
    const number = numberOf(proposal);
    const title = proposalListText.numbered(number);
    return (
        <ErpLayout
            firmName={firm.name}
            title={title}
            description={<Story proposal={proposal} opportunity={opportunity} />}
            actions={
                <IssuedActions
                    number={number}
                    href={`${proposalPath(opportunity.id)}/${proposal.id}`}
                    canAnswer={can_manage && proposal.status === 'sent'}
                    canRevise={can_revise}
                    onRefused={setRefusal}
                />
            }
        >
            <Head title={title} />
            <div className="space-y-4">
                {refusal && (
                    <Reveal>
                        <Notice tone="danger" role="alert">
                            {refusal}
                        </Notice>
                    </Reveal>
                )}
                {proposal.status === 'accepted' && <Notice tone="success">{proposalText.contract}</Notice>}
                <div className="grid items-start gap-6 xl:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
                    <IssuedDocument {...document} />
                    <IssuedAside proposal={proposal} audit={audit} />
                </div>
            </div>
        </ErpLayout>
    );
}
