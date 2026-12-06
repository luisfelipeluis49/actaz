import { Link } from '@inertiajs/react';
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

export default function PortalIndex({ firm, contact_name, cases }: Props) {
    return (
        <PortalLayout title={portalStrings.cases.title} firmName={firm.name} authenticated contactName={contact_name}>
            <div className="space-y-6">
                <div>
                    <p className="text-sm text-slate-600">
                        {portalStrings.cases.welcome} {contact_name}
                    </p>
                    <h1 className="mt-1 text-2xl font-semibold text-slate-900">{portalStrings.cases.title}</h1>
                </div>

                {cases.length === 0 ? (
                    <div className="rounded-xl border border-slate-200 bg-white p-6 text-sm text-slate-600 shadow-sm">
                        {portalStrings.cases.empty}
                    </div>
                ) : (
                    <ul className="space-y-4">
                        {cases.map((item) => (
                            <li key={item.id} className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                                <div className="flex flex-wrap items-start justify-between gap-4">
                                    <div className="space-y-1">
                                        <h2 className="text-lg font-semibold text-slate-900">{item.title}</h2>
                                        <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-slate-600">
                                            {item.case_number && (
                                                <span>
                                                    {portalStrings.cases.caseNumberLabel}:{' '}
                                                    <strong className="font-mono">{item.case_number}</strong>
                                                </span>
                                            )}
                                            {item.court && (
                                                <span>
                                                    {portalStrings.cases.courtLabel}: {item.court}
                                                </span>
                                            )}
                                            <span>
                                                {portalStrings.cases.statusLabel}: <strong>{item.status_label}</strong>
                                            </span>
                                        </div>
                                    </div>

                                    <div className="flex items-center gap-3">
                                        {item.open_requests_count > 0 && (
                                            <span className="rounded-full bg-amber-100 px-3 py-1 text-xs font-semibold text-amber-900">
                                                {portalStrings.cases.openRequests(item.open_requests_count)}
                                            </span>
                                        )}
                                        <Link
                                            href={`/portal/processos/${item.id}`}
                                            className="rounded-md bg-slate-900 px-3.5 py-2 text-sm font-semibold text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                                        >
                                            {portalStrings.cases.viewDetails}
                                        </Link>
                                    </div>
                                </div>

                                {item.portal_status_summary && (
                                    <p className="mt-3 rounded-lg bg-slate-50 px-3 py-2 text-sm text-slate-700">
                                        {item.portal_status_summary}
                                    </p>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        </PortalLayout>
    );
}
