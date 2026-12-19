import { Link } from '@inertiajs/react';

import { formatDateBR } from '../../../i18n/pt-BR';
import { cn } from '../../ui';
import { CalculationDetails, formatPlainDateBR } from '../CalculationTrail';
import { publicationReviewStrings } from '../PublicationReviews';
import { Detail, linkClass, SectionCard } from '../surface';
import {
    type CorrectionView,
    type DeadlineView,
    type PublicationSummary,
    type ReviewView,
    STATUS_LABEL,
    TASK_STATUS_LABEL,
    type TaskSummary,
    TRIGGER_LABEL,
    UNIT_LABEL,
} from './types';

function DecisionSummary({ review }: { review: ReviewView }) {
    return (
        <p className="mt-2 text-sm">
            Decisão de {review.decided_by_name ?? '—'}
            {review.decided_at && <> em {formatDateBR(review.decided_at)}</>}
            {review.fatal_deadline_after && (
                <>
                    {' '}
                    · prazo fatal {formatPlainDateBR(review.fatal_deadline_before)} →{' '}
                    <strong>{formatPlainDateBR(review.fatal_deadline_after)}</strong>
                </>
            )}
            {review.decision_reason && <> · Motivo: {review.decision_reason}</>}
        </p>
    );
}

/** What happened to the source publication, and the decision once taken. Pending reviews are announced as alerts. */
export function ReviewBanner({ review }: { review: ReviewView }) {
    const pending = review.status === 'pending';
    return (
        <div
            role={pending ? 'alert' : undefined}
            className={cn(
                'mb-6 rounded-card border p-5',
                pending
                    ? 'border-danger bg-danger-subtle text-danger-emphasis'
                    : 'border-border bg-surface text-foreground',
            )}
        >
            <p className="text-base font-semibold">
                {pending ? publicationReviewStrings.kind[review.kind] : STATUS_LABEL[review.status]}
            </p>
            <p className="mt-1 text-sm">
                {review.kind === 'cancelled'
                    ? publicationReviewStrings.cancelledBanner
                    : publicationReviewStrings.changedBanner}
            </p>
            <p className="mt-1 text-sm">
                Detectado em {formatDateBR(review.flagged_at)}. Nenhuma data foi alterada automaticamente.
            </p>
            {!pending && <DecisionSummary review={review} />}
        </div>
    );
}

function ruleText(deadline: DeadlineView) {
    return deadline.length && deadline.unit ? `${deadline.length} ${UNIT_LABEL[deadline.unit] ?? deadline.unit}` : '—';
}

function DeadlineDetails({
    deadline,
    caseHref,
    caseLabel,
}: {
    deadline: DeadlineView;
    caseHref: string;
    caseLabel: string;
}) {
    return (
        <dl className="grid gap-4 sm:grid-cols-2">
            <Detail term="Prazo">{deadline.title}</Detail>
            <Detail term="Processo">
                <Link href={caseHref} className={linkClass}>
                    {caseLabel}
                </Link>
            </Detail>
            <Detail term="Prazo fatal">
                <span className="font-semibold tabular-nums">{formatPlainDateBR(deadline.fatal_deadline)}</span>
            </Detail>
            <Detail term="Prazo interno">{formatPlainDateBR(deadline.soft_deadline)}</Detail>
            <Detail term="Regra">{ruleText(deadline)}</Detail>
            <Detail term="Marco inicial">
                {deadline.trigger_kind ? (TRIGGER_LABEL[deadline.trigger_kind] ?? deadline.trigger_kind) : '—'}
                {deadline.trigger_date && ` — ${formatPlainDateBR(deadline.trigger_date)}`}
            </Detail>
            <Detail term="Responsável">{deadline.assignee_name ?? '—'}</Detail>
            <Detail term="Situação">
                {deadline.cancelled ? 'Cancelado' : deadline.completed ? 'Cumprido' : 'Em aberto'}
            </Detail>
        </dl>
    );
}

export function DeadlineCard({
    deadline,
    legalCase,
}: {
    deadline: DeadlineView;
    legalCase: { id: number; title: string; case_number: string | null };
}) {
    return (
        <SectionCard id="deadline-title" title="Prazo">
            <DeadlineDetails
                deadline={deadline}
                caseHref={`/erp/juridico/cases/${legalCase.id}`}
                caseLabel={legalCase.case_number ?? legalCase.title}
            />
            {deadline.calculation && (
                <CalculationDetails
                    calculation={deadline.calculation}
                    summary="Memória de cálculo atual"
                    className="mt-4"
                    narrow={false}
                />
            )}
        </SectionCard>
    );
}

export function PublicationCard({ publication }: { publication: PublicationSummary }) {
    return (
        <SectionCard id="publication-title" title="Publicação de origem">
            <dl className="grid gap-4 sm:grid-cols-2">
                <Detail term="Tribunal">{publication.tribunal}</Detail>
                <Detail term="Disponibilização">{formatPlainDateBR(publication.availability_date)}</Detail>
                <Detail term="Publicação">
                    {publication.publication_date ? formatPlainDateBR(publication.publication_date) : '—'}
                </Detail>
                <Detail term="Situação na fonte">{publication.cancelled ? 'Cancelada' : 'Ativa'}</Detail>
                {publication.cancelled && (
                    <Detail term="Motivo do cancelamento">{publication.cancellation_reason ?? '—'}</Detail>
                )}
            </dl>
            <p className="mt-4 text-sm">
                <Link href={`/erp/juridico/publicacoes/${publication.id}`} className={linkClass}>
                    Ver o texto atual da publicação
                </Link>
            </p>
        </SectionCard>
    );
}

export function TasksCard({ tasks }: { tasks: TaskSummary[] }) {
    return (
        <SectionCard id="tasks-title" title="Tarefas abertas do processo">
            <p className="mb-3 text-sm text-foreground-muted">
                As tarefas não são alteradas automaticamente. Confira se alguma depende desta publicação.
            </p>
            {tasks.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhuma tarefa aberta neste processo.</p>
            ) : (
                <ul className="divide-y divide-border text-sm">
                    {tasks.map((task) => (
                        <li key={task.id} className="py-2">
                            <span className="font-medium text-foreground">{task.title}</span>{' '}
                            <span className="text-foreground-muted">
                                — {TASK_STATUS_LABEL[task.status] ?? task.status}
                                {task.due_on && `, vence em ${formatPlainDateBR(task.due_on)}`}
                            </span>
                        </li>
                    ))}
                </ul>
            )}
        </SectionCard>
    );
}

function correctionSource(correction: CorrectionView) {
    const date = formatPlainDateBR(correction.trigger_date);
    return correction.from_new_availability
        ? publicationReviewStrings.correctionFromAvailability(date)
        : publicationReviewStrings.correctionFromDetection(date);
}

export function CorrectionCard({ correction, fatalDeadline }: { correction: CorrectionView; fatalDeadline: string }) {
    return (
        <SectionCard id="correction-title" title={publicationReviewStrings.correctionTitle}>
            <dl className="grid gap-4 sm:grid-cols-2">
                <Detail term={publicationReviewStrings.correctionOriginal}>
                    <span className="font-semibold tabular-nums">{formatPlainDateBR(fatalDeadline)}</span>
                </Detail>
                <Detail term={publicationReviewStrings.correctionAlternative}>
                    <span className="tabular-nums">
                        {correction.fatal_deadline ? formatPlainDateBR(correction.fatal_deadline) : '—'}
                    </span>
                </Detail>
            </dl>
            <p className="mt-3 text-sm text-foreground-muted">{correctionSource(correction)}</p>
            <p className="mt-2 text-sm text-foreground-muted">{publicationReviewStrings.useCorrection}</p>
            {correction.error && <p className="mt-2 text-sm text-danger">{correction.error}</p>}
            {correction.calculation && (
                <CalculationDetails
                    calculation={correction.calculation}
                    summary="Memória de cálculo a partir da retificação"
                    className="mt-3"
                    narrow={false}
                />
            )}
        </SectionCard>
    );
}
