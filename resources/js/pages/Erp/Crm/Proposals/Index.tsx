import { Link } from '@inertiajs/react';
import {
    linkClass,
    minimumPath,
    proposalPath,
    templatePath,
    type Opportunity,
    type PricingOptions,
    type Version,
} from '../../../../components/crm/ProposalFields';
import { ProposalStartForm, VersionHistory } from '../../../../components/crm/ProposalStart';
import { proposalText as text } from '../../../../i18n/proposals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props extends PricingOptions {
    firm: { name: string };
    opportunity: Opportunity;
    templates: { id: number; name: string }[];
    versions: Version[];
    can_manage: boolean;
    can_manage_settings: boolean;
}

function SettingsNav() {
    return (
        <nav aria-label={text.title} className="flex flex-wrap gap-4 text-sm">
            <Link href={templatePath} className={linkClass}>
                {text.templates}
            </Link>
            <Link href={minimumPath} className={linkClass}>
                {text.feeTable}
            </Link>
        </nav>
    );
}

export default function Index(props: Props) {
    const { firm, opportunity, templates, versions, can_manage, can_manage_settings } = props;
    const base = proposalPath(opportunity.id);
    return (
        <ErpLayout compact firmName={firm.name} title={text.title}>
            <div className="mx-auto max-w-6xl space-y-5">
                <div className="flex flex-wrap items-baseline justify-between gap-3">
                    <Link href={`/erp/crm/contacts/${opportunity.contact_id}`} className={linkClass}>
                        {opportunity.title}
                    </Link>
                    {can_manage_settings && <SettingsNav />}
                </div>
                {can_manage && (
                    <ProposalStartForm opportunity={opportunity} templates={templates} options={props} base={base} />
                )}
                <VersionHistory versions={versions} base={base} />
            </div>
        </ErpLayout>
    );
}
