import { Head, Link } from '@inertiajs/react';

import { PageFlash, SectionCard, textLink } from '../../../components/adm/AdmUi';
import { DeletionSection } from '../../../components/adm/lgpd/DeletionSection';
import {
    CorrectionSection,
    ExportSection,
    ResponseSection,
    RevokeSection,
    VerifySection,
} from '../../../components/adm/lgpd/RequestSections';
import type { DeletionPreview, EventView, LgpdContact, LgpdRequestDetail } from '../../../components/adm/lgpd/types';
import { Lively } from '../../../components/motion';
import { Badge } from '../../../components/ui';
import { formatDateBr, lgpdText } from '../../../i18n/lgpd';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    request: LgpdRequestDetail;
    contact: LgpdContact | null;
    events: EventView[];
    deletion_preview: DeletionPreview | null;
}

function BackLink() {
    return (
        <Link href="/adm/lgpd" className={textLink}>
            ← Voltar para Solicitações LGPD
        </Link>
    );
}

function RequestSummary({ request, contact }: { request: LgpdRequestDetail; contact: LgpdContact | null }) {
    return (
        <>
            <p>
                {lgpdText.requestTypes[request.request_type] ?? request.request_type} · Titular:{' '}
                {contact?.name ?? 'Eliminado/anonimizado'} · Canal:{' '}
                {lgpdText.channels[request.channel] ?? request.channel} · Recebida em{' '}
                {formatDateBr(request.received_on)} · Prazo legal: {formatDateBr(request.due_on)}
            </p>
            <span className="mt-2 flex flex-wrap items-center gap-2">
                {request.is_overdue && <Badge tone="danger">{lgpdText.overdueBadge}</Badge>}
                <Badge>{lgpdText.statuses[request.status] ?? request.status}</Badge>
            </span>
        </>
    );
}

const statusLabel = (status: string) => lgpdText.statuses[status] ?? status;

function EventHistory({ events }: { events: EventView[] }) {
    return (
        <SectionCard title="Histórico imutável">
            <Lively as="ul" className="divide-y divide-border text-sm">
                {events.map((ev) => (
                    <li key={ev.id} className="flex flex-wrap items-center justify-between gap-2 py-2.5">
                        <div>
                            <span className="font-medium text-foreground">{ev.event_type}</span>
                            {ev.from_status && ev.to_status && (
                                <span className="ml-2 text-foreground-muted">
                                    ({statusLabel(ev.from_status)} → {statusLabel(ev.to_status)})
                                </span>
                            )}
                            {ev.summary && <p className="text-xs text-foreground-muted">{ev.summary}</p>}
                        </div>
                        <span className="text-xs text-foreground-muted tabular-nums">
                            {new Date(ev.created_at * 1000).toLocaleString('pt-BR', {
                                timeZone: 'America/Sao_Paulo',
                            })}
                        </span>
                    </li>
                ))}
            </Lively>
        </SectionCard>
    );
}

function ActionSections({
    request,
    contact,
    preview,
}: Omit<Props, 'firm' | 'events' | 'deletion_preview'> & {
    preview: DeletionPreview | null;
}) {
    const type = request.request_type;
    const isExportType = type === 'acesso' || type === 'portabilidade';
    const isDeletionType = type === 'eliminacao' || type === 'anonimizacao_bloqueio_eliminacao';
    if (request.status === 'identidade_pendente') return <VerifySection request={request} />;
    return (
        <>
            {isExportType && <ExportSection request={request} />}
            {isDeletionType && <DeletionSection request={request} preview={preview} />}
            {type === 'correcao' && <CorrectionSection request={request} contact={contact} />}
            {type === 'revogacao_consentimento' && <RevokeSection request={request} />}
            <ResponseSection request={request} />
        </>
    );
}

export default function LgpdRequestShow({ firm, request, contact, events, deletion_preview }: Props) {
    return (
        <ErpLayout
            firmName={firm.name}
            title={`Solicitação LGPD #${request.id}`}
            lead={<BackLink />}
            description={<RequestSummary request={request} contact={contact} />}
        >
            <Head title={`Solicitação LGPD #${request.id}`} />
            <div className="space-y-6">
                <PageFlash errors="none" className="" />
                <ActionSections request={request} contact={contact} preview={deletion_preview} />
                <EventHistory events={events} />
            </div>
        </ErpLayout>
    );
}
