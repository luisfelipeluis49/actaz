import { Head, Link } from '@inertiajs/react';

import { SectionCard, textLink } from '../../../components/adm/AdmUi';
import { DeletionSection } from '../../../components/adm/lgpd/DeletionSection';
import {
    CorrectionSection,
    ExportSection,
    ResponseSection,
    RevokeSection,
    VerifySection,
} from '../../../components/adm/lgpd/RequestSections';
import type { DeletionPreview, EventView, LgpdContact, LgpdRequestDetail } from '../../../components/adm/lgpd/types';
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

function RequestHeader({ request, contact }: { request: LgpdRequestDetail; contact: LgpdContact | null }) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
                <Link href="/adm/lgpd" className={`${textLink} text-sm`}>
                    ← Voltar para Solicitações LGPD
                </Link>
                <h2 className="mt-1 font-serif text-2xl text-foreground">
                    Solicitação #{request.id} — {lgpdText.requestTypes[request.request_type] ?? request.request_type}
                </h2>
                <p className="mt-1 text-sm text-foreground-muted">
                    Titular: {contact?.name ?? 'Eliminado/anonimizado'} · Canal:{' '}
                    {lgpdText.channels[request.channel] ?? request.channel} · Recebida em{' '}
                    {formatDateBr(request.received_on)} · Prazo legal: {formatDateBr(request.due_on)}
                </p>
            </div>
            <div className="flex items-center gap-2">
                {request.is_overdue && <Badge tone="danger">{lgpdText.overdueBadge}</Badge>}
                <Badge>{lgpdText.statuses[request.status] ?? request.status}</Badge>
            </div>
        </div>
    );
}

function EventHistory({ events }: { events: EventView[] }) {
    return (
        <SectionCard title="Histórico imutável">
            <ul className="divide-y divide-border text-sm">
                {events.map((ev) => (
                    <li key={ev.id} className="flex flex-wrap items-center justify-between gap-2 py-2.5">
                        <div>
                            <span className="font-medium text-foreground">{ev.event_type}</span>
                            {ev.from_status && ev.to_status && (
                                <span className="ml-2 text-foreground-muted">
                                    ({ev.from_status} → {ev.to_status})
                                </span>
                            )}
                            {ev.summary && <p className="text-xs text-foreground-muted">{ev.summary}</p>}
                        </div>
                        <span className="text-xs text-foreground-muted tabular-nums">
                            {new Date(ev.created_at * 1000).toLocaleString('pt-BR')}
                        </span>
                    </li>
                ))}
            </ul>
        </SectionCard>
    );
}

function ActionSections({
    request,
    contact,
    preview,
}: Omit<Props, 'firm' | 'events' | 'deletion_preview'> & { preview: DeletionPreview | null }) {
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
        <ErpLayout firmName={firm.name} title={`Solicitação LGPD #${request.id}`}>
            <Head title={`Solicitação LGPD #${request.id}`} />
            <div className="space-y-6">
                <RequestHeader request={request} contact={contact} />
                <ActionSections request={request} contact={contact} preview={deletion_preview} />
                <EventHistory events={events} />
            </div>
        </ErpLayout>
    );
}
