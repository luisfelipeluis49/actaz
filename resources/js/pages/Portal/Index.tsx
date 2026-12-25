import { Link } from '@inertiajs/react';

import { CaseMeta } from '../../components/portal/CaseMeta';
import { Badge, buttonClasses, Card } from '../../components/ui';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface PortalCaseSummary {
    id: number;
    title: string;
    case_number: string | null;
    status_label: string;
    court: string | null;
    portal_status_summary: string | null;
    open_requests_count: number;
}

interface Props {
    firm: { name: string };
    contact_name: string;
    cases: PortalCaseSummary[];
}

/** One case in the list: a solid card (scrolling list). */
function CaseItem({ item }: { item: PortalCaseSummary }) {
    return (
        <Card as="article" className="p-5">
            <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="space-y-1">
                    <h2 className="font-serif text-xl leading-tight text-foreground">{item.title}</h2>
                    <CaseMeta
                        caseNumber={item.case_number}
                        court={item.court}
                        statusLabel={item.status_label}
                        className="text-xs"
                    />
                </div>
                <div className="flex flex-wrap items-center gap-3">
                    {item.open_requests_count > 0 && (
                        <Badge tone="warning">{portalStrings.cases.openRequests(item.open_requests_count)}</Badge>
                    )}
                    <Link href={`/portal/processos/${item.id}`} className={buttonClasses('primary')}>
                        {portalStrings.cases.viewDetails}
                    </Link>
                </div>
            </div>
            {item.portal_status_summary && (
                <p className="mt-3 rounded-control bg-surface-subtle px-3 py-2 text-sm text-foreground">
                    {item.portal_status_summary}
                </p>
            )}
        </Card>
    );
}

export default function PortalIndex({ firm, contact_name, cases }: Props) {
    return (
        <PortalLayout title={portalStrings.cases.title} firmName={firm.name} authenticated contactName={contact_name}>
            <div className="space-y-6">
                <div>
                    <p className="text-sm text-foreground-muted">
                        {portalStrings.cases.welcome} {contact_name}
                    </p>
                    <h1 className="mt-1 font-serif text-3xl leading-tight text-foreground">
                        {portalStrings.cases.title}
                    </h1>
                </div>
                {cases.length === 0 ? (
                    <Card className="p-6 text-sm text-foreground-muted">{portalStrings.cases.empty}</Card>
                ) : (
                    <ul className="space-y-4">
                        {cases.map((item) => (
                            <li key={item.id}>
                                <CaseItem item={item} />
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        </PortalLayout>
    );
}
