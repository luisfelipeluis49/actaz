import { Link } from '@inertiajs/react';

import { Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '@/components/ui';

import type { FeeSource } from './billing-plan';
import { CancelEventForm, ReclassifyForm, TransitionForm } from './EventForms';
import { EventTarget } from './EventTarget';
import { datePt, type FeeEvent, type FeeEventRecord, type FeeTitle, stages } from './types';
import { Money } from './ui';

const TITLES_URL = '/erp/financeiro/titulos?kind=receber';

const DESTINATIONS: Record<string, string> = {
    honorarios_sucumbencia: 'Receita do escritório',
    sucumbencia_devida_advogado: 'Devido ao advogado',
    sucumbencia_pendente_rateio: 'Pendente de rateio',
    honorarios_exito: 'Honorários de êxito',
};

const TITLE_STATUS: Record<string, string> = { quitado: 'Quitado', parcial: 'Parcial', cancelado: 'Cancelado' };

function eventKindLabel(kind: string): string {
    if (kind === 'sucumbencia') return 'Sucumbência';
    if (kind === 'exito') return 'Honorários de êxito';
    return 'Honorários contratuais';
}

function TitleRow({ title }: { title: FeeTitle }) {
    return (
        <TableRow>
            <TableCell>
                <Link className="ax-focus-ring rounded-control font-medium underline" href={TITLES_URL}>
                    {title.finance_title_id}
                </Link>
            </TableCell>
            <TableCell>{DESTINATIONS[title.category_code] ?? 'Honorários contratuais'}</TableCell>
            <TableCell>
                <Money cents={title.amount_cents} />
            </TableCell>
            <TableCell>
                <Money cents={title.paid_cents} />
            </TableCell>
            <TableCell>{TITLE_STATUS[title.status] ?? 'Em aberto'}</TableCell>
        </TableRow>
    );
}

function EventTitles({ event }: { event: FeeEventRecord }) {
    return (
        <Table
            caption={`Títulos vinculados ao evento de honorários ${event.id}`}
            captionHidden
            className="min-w-[42rem]"
            wrapperClassName="mt-3"
        >
            <TableHead>
                <tr>
                    <TableHeaderCell>Título</TableHeaderCell>
                    <TableHeaderCell>Destinação</TableHeaderCell>
                    <TableHeaderCell>Valor</TableHeaderCell>
                    <TableHeaderCell>Recebido</TableHeaderCell>
                    <TableHeaderCell>Situação</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {event.titles
                    .filter((title) => title.is_current)
                    .map((title) => (
                        <TitleRow key={title.id} title={title} />
                    ))}
            </TableBody>
        </Table>
    );
}

function StageHistory({ history }: { history: FeeEvent['history'] }) {
    return (
        <ol
            aria-label="Histórico das etapas"
            className="mt-3 space-y-1 border-l-2 border-border pl-4 text-sm text-foreground"
        >
            {history.map((step) => (
                <li key={step.id}>
                    {step.from_stage ? `${stages[step.from_stage] ?? step.from_stage} → ` : ''}
                    {stages[step.to_stage] ?? step.to_stage} · {datePt(step.transitioned_on)}
                    {step.evidence_reference ? ` · ${step.evidence_reference}` : ''}
                </li>
            ))}
        </ol>
    );
}

const hasSettledPendingSplit = (event: FeeEventRecord) =>
    event.titles.some(
        (title) =>
            title.is_current && title.category_code === 'sucumbencia_pendente_rateio' && title.status === 'quitado',
    );

interface ActionsProps {
    caseId: number;
    event: FeeEventRecord;
    canManage: boolean;
    canCancel: boolean;
}

function EventActions({ caseId, event, canManage, canCancel }: ActionsProps) {
    return (
        <>
            {event.stage === 'a_receber' && (
                <p className="mt-3 text-sm text-foreground-muted">
                    Baixe cada título em{' '}
                    <Link
                        className="ax-focus-ring rounded-control font-medium text-foreground underline"
                        href={TITLES_URL}
                    >
                        Financeiro · Títulos a receber
                    </Link>
                    . O evento será realizado quando todos estiverem quitados.
                </p>
            )}
            {canManage && event.stage === 'previsao_condicional' && (
                <TransitionForm caseId={caseId} eventId={event.id} stage="a_receber" />
            )}
            {canManage && event.stage === 'receita_realizada' && hasSettledPendingSplit(event) && (
                <ReclassifyForm caseId={caseId} eventId={event.id} />
            )}
            {canCancel && ['previsao_condicional', 'a_receber'].includes(event.stage) && (
                <CancelEventForm caseId={caseId} eventId={event.id} />
            )}
        </>
    );
}

/** One fee event: stage, amount, stage history, current receivable titles and the allowed transitions. */
export default function EventCard({
    caseId,
    item,
    sources,
    canManage,
    canCancel,
}: Omit<ActionsProps, 'event'> & { item: FeeEvent; sources: FeeSource[] | null }) {
    const { event, history } = item;
    return (
        <article className="rounded-card border border-border bg-surface p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 className="font-semibold text-foreground">{eventKindLabel(event.event_kind)}</h3>
                <span className="text-sm font-medium text-foreground">
                    {stages[event.stage]} · <Money cents={event.amount_cents} />
                </span>
            </div>
            <p className="mt-1 text-sm text-foreground-muted">
                Processo: {event.case_reference} · Reconhecido em {datePt(event.recognition_on)}
                {event.receivable_title_id ? ` · Título ${event.receivable_title_id}` : ''}
            </p>
            {sources && <EventTarget caseId={caseId} event={event} sources={sources} canManage={canManage} />}
            <StageHistory history={history} />
            {event.titles.length > 0 && <EventTitles event={event} />}
            <EventActions caseId={caseId} event={event} canManage={canManage} canCancel={canCancel} />
        </article>
    );
}
