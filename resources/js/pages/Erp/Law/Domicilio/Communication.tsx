import { Head, Link, usePage } from '@inertiajs/react';

import { linkClass } from '../../../../components/deadlines/surface';
import {
    AlertBanner,
    type CommunicationDetails,
    type CompanySummary,
    DetailsSection,
    DocumentsSection,
    LinkSection,
    OpenSection,
    type LinkedDeadline,
    UnreadableDocuments,
} from '../../../../components/domicilio/CommunicationSections';
import { type CommunicationRow } from '../../../../components/domicilio/shared';
import ErpLayout from '../../../../layouts/ErpLayout';
import FlashToast from '../../../../components/FlashToast';

interface Props {
    firm: { id: number; name: string };
    communication: CommunicationRow;
    client: CompanySummary;
    details: CommunicationDetails;
    content: { links: string[]; additional_links: string[] } | null;
    content_unreadable: boolean;
    deadline: LinkedDeadline | null;
    confirmation_text: string;
    open_blockers: string[];
    cases: { id: number; title: string }[];
    publications: { id: number; availability_date: string; tribunal: string }[];
    can_work: boolean;
}

/** One Domicílio communication: metadata, linking, "Abrir teor" behind a blocking confirmation (J3), J4 task. */
export default function DomicilioCommunication(props: Props) {
    const { firm, communication: c, client, details, content, deadline, can_work } = props;
    const errors = usePage<{ errors: Record<string, string> }>().props.errors ?? {};
    return (
        <ErpLayout
            firmName={firm.name}
            title={`${c.type_label} — ${client.legal_name}`}
            lead={
                <Link href={`/erp/juridico/domicilio/${client.id}`} className={linkClass}>
                    ← {client.legal_name}
                </Link>
            }
        >
            <Head title={`${c.type_label} — Domicílio — ActaZ`} />
            <FlashToast />
            <AlertBanner c={c} canWork={can_work} taskError={errors.task} />
            <DetailsSection c={c} client={client} details={details} deadline={deadline} />
            {content && <DocumentsSection content={content} />}
            {props.content_unreadable && <UnreadableDocuments />}
            {!c.opened_at && (
                <OpenSection
                    id={c.id}
                    blockers={props.open_blockers}
                    confirmationText={props.confirmation_text}
                    error={errors.confirmed}
                />
            )}
            {can_work && (
                <LinkSection
                    c={c}
                    djenPublicationId={details.djen_publication_id}
                    cases={props.cases}
                    publications={props.publications}
                />
            )}
        </ErpLayout>
    );
}
