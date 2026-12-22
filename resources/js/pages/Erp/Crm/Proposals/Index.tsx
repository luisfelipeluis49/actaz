import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';

import { CrmIcon } from '../../../../components/crm/icons';
import { NewProposalDialog, type TemplateChoice } from '../../../../components/crm/proposals/NewProposalDialog';
import { ProposalList, proposalsOf } from '../../../../components/crm/proposals/ProposalList';
import {
    minimumPath,
    type Opportunity,
    type PricingOptions,
    proposalPath,
    templatePath,
    type Version,
} from '../../../../components/crm/proposals/types';
import { Button, EmptyState, Menu } from '../../../../components/ui';
import { proposalListText as text, proposalText } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props extends PricingOptions {
    firm: { name: string };
    opportunity: Opportunity;
    templates: TemplateChoice[];
    versions: Version[];
    can_manage: boolean;
    can_manage_settings: boolean;
}

function Actions({
    canManage,
    canManageSettings,
    onNew,
}: Record<'canManage' | 'canManageSettings', boolean> & { onNew: () => void }) {
    return (
        <>
            {canManageSettings && (
                <Menu
                    label={text.settings}
                    trigger={<Button variant="secondary">{text.settings}</Button>}
                    items={[
                        { label: text.templates, href: templatePath },
                        { label: text.feeTable, href: minimumPath },
                    ]}
                />
            )}
            {canManage && <Button onClick={onNew}>{text.start}</Button>}
        </>
    );
}

function Summary({ opportunity, proposals }: { opportunity: Opportunity; proposals: Version[][] }) {
    const having = (status: Version['status']) => proposals.filter(([latest]) => latest.status === status).length;
    return (
        <p>
            <Link
                href={`/erp/crm/contacts/${opportunity.contact_id}`}
                className="ax-focus-ring rounded-sm font-medium text-foreground underline underline-offset-2"
            >
                {opportunity.title}
            </Link>
            {`: ${text.summary(proposals.length, having('draft'), having('sent'))}`}
        </p>
    );
}

export default function Index(props: Props) {
    const { firm, opportunity, templates, versions, can_manage, can_manage_settings } = props;
    const [starting, setStarting] = useState(false);
    const proposals = proposalsOf(versions);
    const permissions = { canManage: can_manage, canManageSettings: can_manage_settings };
    return (
        <ErpLayout
            firmName={firm.name}
            title={proposalText.title}
            description={<Summary opportunity={opportunity} proposals={proposals} />}
            actions={<Actions {...permissions} onNew={() => setStarting(true)} />}
        >
            <Head title={proposalText.title} />
            {proposals.length > 0 ? (
                <ProposalList proposals={proposals} base={proposalPath(opportunity.id)} />
            ) : (
                <EmptyState icon={<CrmIcon name="documentos" className="size-5" />} title={text.none}>
                    {can_manage ? text.noneHint : text.noneIssued}
                </EmptyState>
            )}
            {can_manage && (
                <NewProposalDialog
                    open={starting}
                    onClose={() => setStarting(false)}
                    opportunity={opportunity}
                    templates={templates}
                    options={props}
                />
            )}
        </ErpLayout>
    );
}
