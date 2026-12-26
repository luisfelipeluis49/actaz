import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';

import { SectionCard, textLink } from '../../../components/adm/AdmUi';
import { PageFlash } from '../../../components/PageFlash';
import { DeletionSection } from '../../../components/adm/lgpd/DeletionSection';
import {
    AnswerAfterDecision,
    CorrectionSection,
    ExportSection,
    InterimSection,
    ResponseSection,
    RevokeSection,
    useAnswer,
    VerifySection,
} from '../../../components/adm/lgpd/RequestSections';
import type {
    DeletionPreview,
    EventView,
    LgpdContact,
    LgpdRequestDetail,
    RestrictedCount,
} from '../../../components/adm/lgpd/types';
import { Lively } from '../../../components/motion';
import { Badge } from '../../../components/ui';
import { formatDateBr, lgpdEventLabel, lgpdText } from '../../../i18n/lgpd';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    request: LgpdRequestDetail;
    contact: LgpdContact | null;
    events: EventView[];
    deletion_preview: DeletionPreview | null;
    restricted_records?: RestrictedCount[] | null;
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
                {request.awaits_answer && <Badge tone="warning">{lgpdText.answerMissing.badge}</Badge>}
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
                            <span className="font-medium text-foreground">{lgpdEventLabel(ev.event_type)}</span>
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

type Actions = {
    request: LgpdRequestDetail;
    contact: LgpdContact | null;
    preview: DeletionPreview | null;
    leftOut: RestrictedCount[] | null;
};

const OPEN = ['recebida', 'em_analise'];

/** The deletion decision and the answer share the choice, so the ready answer always says what will happen. */
function DeletionActions({ request, preview }: Pick<Actions, 'request' | 'preview'>) {
    const [decision, setDecision] = useState(preview?.can_erase_completely ? 'atendida' : 'negada_parcial');
    const answer = useAnswer(request, decision);
    const open = OPEN.includes(request.status);
    const choice = { decision, onDecision: setDecision, typedAnswer: answer.typed };
    return (
        <>
            <DeletionSection request={request} preview={preview} choice={choice} decided={!open} />
            {open ? (
                <>
                    <AnswerAfterDecision request={request} answer={answer} />
                    <InterimSection request={request} />
                </>
            ) : (
                <ResponseSection request={request} answer={answer} />
            )}
        </>
    );
}

function AnswerSection({ request }: Pick<Actions, 'request'>) {
    return <ResponseSection request={request} answer={useAnswer(request)} />;
}

function ActionSections({ request, contact, preview, leftOut }: Actions) {
    const type = request.request_type;
    const isExportType = type === 'acesso' || type === 'portabilidade';
    const isDeletionType = type === 'eliminacao' || type === 'anonimizacao_bloqueio_eliminacao';
    if (request.status === 'identidade_pendente') return <VerifySection request={request} />;
    return (
        <>
            {isExportType && <ExportSection request={request} leftOut={leftOut} />}
            {type === 'correcao' && <CorrectionSection request={request} contact={contact} />}
            {type === 'revogacao_consentimento' && <RevokeSection request={request} />}
            {isDeletionType ? (
                <DeletionActions request={request} preview={preview} />
            ) : (
                <AnswerSection request={request} />
            )}
        </>
    );
}

export default function LgpdRequestShow(props: Props) {
    const { firm, request, contact, events, deletion_preview, restricted_records = null } = props;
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
                <ActionSections
                    request={request}
                    contact={contact}
                    preview={deletion_preview}
                    leftOut={restricted_records}
                />
                <EventHistory events={events} />
            </div>
        </ErpLayout>
    );
}
