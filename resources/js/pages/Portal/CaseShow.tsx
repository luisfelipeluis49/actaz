import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { CaseMeta } from '../../components/portal/CaseMeta';
import { type ReleasedFileView, ReleasedFiles } from '../../components/portal/ReleasedFiles';
import { DocumentRequestCard, type DocumentRequestView } from '../../components/portal/DocumentRequestCard';
import PortalActExplanations, {
    type PortalCaseActExplanationView,
} from '../../components/portal/PortalActExplanations';
import { Card, CardTitle } from '../../components/ui';
import { formatIsoDateBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface PortalCaseSummary {
    id: number;
    title: string;
    case_number: string | null;
    status_label: string;
    court: string | null;
    portal_status_summary: string | null;
}

interface MovementView {
    id: number;
    availability_date: string;
    summary: string;
}

interface DeadlineView {
    id: number;
    title: string;
    kind_label: string;
    soft_deadline: string;
    fatal_deadline: string;
    status_label: string;
}

interface Props {
    firm: { name: string };
    contact_name: string;
    legal_case: PortalCaseSummary;
    movements: MovementView[];
    act_explanations?: PortalCaseActExplanationView[];
    deadlines: DeadlineView[];
    document_requests: DocumentRequestView[];
    /** What the firm released to the client, newest first. */
    documents: ReleasedFileView[];
}

/** One solid content section with a heading and an empty state. */
function CaseSection({ title, empty, children }: { title: string; empty: string | null; children: ReactNode }) {
    return (
        <Card as="section" className="p-5">
            <CardTitle as="h2">{title}</CardTitle>
            {empty ? <p className="mt-2 text-sm text-foreground-muted">{empty}</p> : children}
        </Card>
    );
}

function CaseHeader({ legalCase }: { legalCase: PortalCaseSummary }) {
    return (
        <div>
            <Link
                href="/portal"
                className="ax-focus-ring rounded-control text-sm font-medium text-foreground underline underline-offset-2 hover:no-underline"
            >
                ← {portalStrings.cases.backToCases}
            </Link>
            <h1 className="mt-2 font-serif text-3xl leading-tight text-foreground">{legalCase.title}</h1>
            <CaseMeta
                caseNumber={legalCase.case_number}
                court={legalCase.court}
                statusLabel={legalCase.status_label}
                className="mt-1 text-sm"
            />
        </div>
    );
}

function DeadlineList({ deadlines }: { deadlines: DeadlineView[] }) {
    return (
        <ul className="mt-3 divide-y divide-border">
            {deadlines.map((d) => (
                <li key={d.id} className="flex flex-wrap items-center justify-between gap-2 py-2.5 text-sm">
                    <div>
                        <p className="font-medium text-foreground">{d.title}</p>
                        <p className="text-xs text-foreground-muted">{d.kind_label}</p>
                    </div>
                    <div className="text-right text-xs text-foreground">
                        <p>
                            {portalStrings.cases.fatalDeadline}:{' '}
                            <strong className="tabular-nums">{formatIsoDateBR(d.fatal_deadline)}</strong>
                        </p>
                        <p className="text-foreground-muted">{d.status_label}</p>
                    </div>
                </li>
            ))}
        </ul>
    );
}

function MovementList({ movements }: { movements: MovementView[] }) {
    return (
        <ul className="mt-3 space-y-3">
            {movements.map((m) => (
                <li key={m.id} className="rounded-control bg-surface-subtle p-3 text-sm">
                    <p className="text-xs font-medium text-foreground-muted tabular-nums">
                        {formatIsoDateBR(m.availability_date)}
                    </p>
                    <p className="mt-1 text-foreground">{m.summary}</p>
                </li>
            ))}
        </ul>
    );
}

function DocumentsSection({ files }: { files: ReleasedFileView[] }) {
    const strings = portalStrings.cases;
    return (
        <CaseSection title={strings.documentsHeading} empty={files.length === 0 ? strings.documentsEmpty : null}>
            <ReleasedFiles files={files} />
        </CaseSection>
    );
}

function RequestList({ requests }: { requests: DocumentRequestView[] }) {
    return (
        <ul className="mt-3 space-y-3">
            {requests.map((req) => (
                <DocumentRequestCard key={req.id} req={req} />
            ))}
        </ul>
    );
}

export default function PortalCaseShow(props: Props) {
    const { firm, contact_name, legal_case, movements, deadlines, document_requests, documents } = props;
    const strings = portalStrings.cases;
    return (
        <PortalLayout title={legal_case.title} firmName={firm.name} authenticated contactName={contact_name}>
            <div className="space-y-6">
                <CaseHeader legalCase={legal_case} />
                {legal_case.portal_status_summary && (
                    <CaseSection title={strings.summaryHeading} empty={null}>
                        <p className="mt-2 text-sm text-foreground">{legal_case.portal_status_summary}</p>
                    </CaseSection>
                )}
                <PortalActExplanations explanations={props.act_explanations} />
                <DocumentsSection files={documents} />
                <CaseSection
                    title={strings.requestsHeading}
                    empty={document_requests.length === 0 ? strings.requestsEmpty : null}
                >
                    <RequestList requests={document_requests} />
                </CaseSection>
                <CaseSection
                    title={strings.deadlinesHeading}
                    empty={deadlines.length === 0 ? strings.deadlinesEmpty : null}
                >
                    <DeadlineList deadlines={deadlines} />
                </CaseSection>
                <CaseSection
                    title={strings.movementsHeading}
                    empty={movements.length === 0 ? strings.movementsEmpty : null}
                >
                    <MovementList movements={movements} />
                </CaseSection>
            </div>
        </PortalLayout>
    );
}
