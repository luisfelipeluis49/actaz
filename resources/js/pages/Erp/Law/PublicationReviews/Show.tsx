import { Head, Link, useForm, usePage } from '@inertiajs/react';
import { useEffect, useState, type FormEvent, type ReactNode } from 'react';
import CalculationTrail, {
    formatPlainDateBR,
    type Calculation,
} from '../../../../components/deadlines/CalculationTrail';
import { publicationReviewStrings } from '../../../../components/deadlines/PublicationReviews';
import { formatDateBR } from '../../../../i18n/pt-BR';
import ErpLayout from '../../../../layouts/ErpLayout';

interface ReviewView {
    id: number;
    kind: 'cancelled' | 'changed';
    status: 'pending' | 'kept' | 'recalculated' | 'cancelled';
    fatal_deadline_before: string;
    fatal_deadline_after: string | null;
    trigger_date_after: string | null;
    decision_reason: string | null;
    decided_by_name: string | null;
    decided_at: string | null;
    flagged_at: string;
}

interface DeadlineView {
    id: number;
    title: string;
    kind: string;
    trigger_kind: string | null;
    trigger_date: string | null;
    length: number | null;
    unit: string | null;
    soft_deadline: string;
    fatal_deadline: string;
    assignee_name: string | null;
    is_open: boolean;
    completed: boolean;
    cancelled: boolean;
    can_recalculate: boolean;
    calculation: Calculation | null;
}

interface Props {
    firm: { id: number; name: string };
    review: ReviewView;
    deadline: DeadlineView;
    publication: {
        id: number;
        tribunal: string;
        availability_date: string;
        publication_date: string | null;
        cancelled: boolean;
        cancelled_on: string | null;
        cancellation_reason: string | null;
    };
    legal_case: { id: number; title: string; case_number: string | null };
    tasks: { id: number; title: string; status: string; due_on: string | null }[];
    suggested_trigger_date: string | null;
    /** #107 (G5): the date counted from a correction, shown for the lawyer to choose. */
    correction: {
        trigger_date: string;
        from_new_availability: boolean;
        fatal_deadline: string | null;
        calculation: Calculation | null;
        error: string | null;
    } | null;
    can_decide: boolean;
}

type Preview = { ready: false } | { ready: true; error: string } | { ready: true; calculation: Calculation };

const STATUS_LABEL: Record<ReviewView['status'], string> = {
    pending: 'Pendente de decisão',
    kept: 'Prazo mantido',
    recalculated: 'Prazo recalculado',
    cancelled: 'Prazo cancelado',
};

const TRIGGER_LABEL: Record<string, string> = {
    availability: 'Disponibilização no Diário',
    publication: 'Publicação',
    intimation: 'Intimação',
    tacit_electronic: 'Envio da intimação eletrônica',
    manual: 'Dia do começo informado',
};

const UNIT_LABEL: Record<string, string> = {
    business_days: 'dias úteis',
    days: 'dias corridos',
    months: 'meses',
    years: 'anos',
};

const TASK_STATUS_LABEL: Record<string, string> = {
    todo: 'A fazer',
    in_progress: 'Em andamento',
    done: 'Concluída',
};

const inputClass =
    'mt-1 block w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600 aria-[invalid=true]:border-red-500';
const primaryButton =
    'rounded-md bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600';

function errorProps(id: string, error?: string) {
    return { 'aria-invalid': Boolean(error), 'aria-describedby': error ? `${id}-error` : undefined };
}

function FieldError({ id, error }: { id: string; error?: string }) {
    return error ? (
        <p id={`${id}-error`} className="mt-1 text-sm text-red-700">
            {error}
        </p>
    ) : null;
}

function Card({ id, title, children }: { id: string; title: string; children: ReactNode }) {
    return (
        <section aria-labelledby={id} className="rounded-xl border border-slate-200 bg-white p-6">
            <h2 id={id} className="mb-4 text-base font-semibold text-slate-900">
                {title}
            </h2>
            {children}
        </section>
    );
}

function Detail({ term, children }: { term: string; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">{term}</dt>
            <dd className="mt-0.5 text-sm text-slate-900">{children}</dd>
        </div>
    );
}

export default function PublicationReviewShow({
    firm,
    review,
    deadline,
    publication,
    legal_case,
    tasks,
    suggested_trigger_date,
    correction,
    can_decide,
}: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const caseLabel = legal_case.case_number ?? legal_case.title;

    return (
        <ErpLayout firmName={firm.name} title="Revisão de prazo">
            <Head title="Revisão de prazo — ActaZ" />

            <p className="mb-4 text-sm">
                <Link
                    href="/erp/juridico/prazos"
                    className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                >
                    ← Voltar para Prazos
                </Link>
            </p>

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <div
                role={review.status === 'pending' ? 'alert' : undefined}
                className={`mb-6 rounded-xl border p-5 ${
                    review.status === 'pending' ? 'border-red-300 bg-red-50' : 'border-slate-200 bg-white'
                }`}
            >
                <p className="text-base font-semibold text-slate-900">
                    {review.status === 'pending'
                        ? publicationReviewStrings.kind[review.kind]
                        : STATUS_LABEL[review.status]}
                </p>
                <p className="mt-1 text-sm text-slate-700">
                    {review.kind === 'cancelled'
                        ? publicationReviewStrings.cancelledBanner
                        : publicationReviewStrings.changedBanner}
                </p>
                <p className="mt-1 text-sm text-slate-700">
                    Detectado em {formatDateBR(review.flagged_at)}. Nenhuma data foi alterada automaticamente.
                </p>
                {review.status !== 'pending' && (
                    <p className="mt-2 text-sm text-slate-700">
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
                )}
            </div>

            <div className="grid gap-6 lg:grid-cols-2">
                <Card id="deadline-title" title="Prazo">
                    <dl className="grid gap-4 sm:grid-cols-2">
                        <Detail term="Prazo">{deadline.title}</Detail>
                        <Detail term="Processo">
                            <Link
                                href={`/erp/juridico/cases/${legal_case.id}`}
                                className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                            >
                                {caseLabel}
                            </Link>
                        </Detail>
                        <Detail term="Prazo fatal">
                            <span className="font-semibold tabular-nums">
                                {formatPlainDateBR(deadline.fatal_deadline)}
                            </span>
                        </Detail>
                        <Detail term="Prazo interno">{formatPlainDateBR(deadline.soft_deadline)}</Detail>
                        <Detail term="Regra">
                            {deadline.length && deadline.unit
                                ? `${deadline.length} ${UNIT_LABEL[deadline.unit] ?? deadline.unit}`
                                : '—'}
                        </Detail>
                        <Detail term="Marco inicial">
                            {deadline.trigger_kind
                                ? (TRIGGER_LABEL[deadline.trigger_kind] ?? deadline.trigger_kind)
                                : '—'}
                            {deadline.trigger_date && ` — ${formatPlainDateBR(deadline.trigger_date)}`}
                        </Detail>
                        <Detail term="Responsável">{deadline.assignee_name ?? '—'}</Detail>
                        <Detail term="Situação">
                            {deadline.cancelled ? 'Cancelado' : deadline.completed ? 'Cumprido' : 'Em aberto'}
                        </Detail>
                    </dl>
                    {deadline.calculation && (
                        <details className="mt-4">
                            <summary className="cursor-pointer text-xs font-medium text-indigo-700 focus-visible:outline-2 focus-visible:outline-indigo-600">
                                Memória de cálculo atual
                            </summary>
                            <div className="mt-2">
                                <CalculationTrail calculation={deadline.calculation} />
                            </div>
                        </details>
                    )}
                </Card>

                <Card id="publication-title" title="Publicação de origem">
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
                        <Link
                            href={`/erp/juridico/publicacoes/${publication.id}`}
                            className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                        >
                            Ver o texto atual da publicação
                        </Link>
                    </p>
                </Card>

                <Card id="tasks-title" title="Tarefas abertas do processo">
                    <p className="mb-3 text-sm text-slate-600">
                        As tarefas não são alteradas automaticamente. Confira se alguma depende desta publicação.
                    </p>
                    {tasks.length === 0 ? (
                        <p className="text-sm text-slate-600">Nenhuma tarefa aberta neste processo.</p>
                    ) : (
                        <ul className="divide-y divide-slate-100 text-sm">
                            {tasks.map((task) => (
                                <li key={task.id} className="py-2">
                                    <span className="font-medium text-slate-900">{task.title}</span>{' '}
                                    <span className="text-slate-600">
                                        — {TASK_STATUS_LABEL[task.status] ?? task.status}
                                        {task.due_on && `, vence em ${formatPlainDateBR(task.due_on)}`}
                                    </span>
                                </li>
                            ))}
                        </ul>
                    )}
                </Card>

                {correction && (
                    <Card id="correction-title" title={publicationReviewStrings.correctionTitle}>
                        <dl className="grid gap-4 sm:grid-cols-2">
                            <Detail term={publicationReviewStrings.correctionOriginal}>
                                <span className="font-semibold tabular-nums">
                                    {formatPlainDateBR(deadline.fatal_deadline)}
                                </span>
                            </Detail>
                            <Detail term={publicationReviewStrings.correctionAlternative}>
                                <span className="tabular-nums">
                                    {correction.fatal_deadline ? formatPlainDateBR(correction.fatal_deadline) : '—'}
                                </span>
                            </Detail>
                        </dl>
                        <p className="mt-3 text-sm text-slate-600">
                            {correction.from_new_availability
                                ? publicationReviewStrings.correctionFromAvailability(
                                      formatPlainDateBR(correction.trigger_date),
                                  )
                                : publicationReviewStrings.correctionFromDetection(
                                      formatPlainDateBR(correction.trigger_date),
                                  )}
                        </p>
                        <p className="mt-2 text-sm text-slate-600">{publicationReviewStrings.useCorrection}</p>
                        {correction.error && <p className="mt-2 text-sm text-red-700">{correction.error}</p>}
                        {correction.calculation && (
                            <details className="mt-3">
                                <summary className="cursor-pointer text-xs font-medium text-indigo-700 focus-visible:outline-2 focus-visible:outline-indigo-600">
                                    Memória de cálculo a partir da retificação
                                </summary>
                                <div className="mt-2">
                                    <CalculationTrail calculation={correction.calculation} />
                                </div>
                            </details>
                        )}
                    </Card>
                )}

                {review.status === 'pending' && can_decide && (
                    <Card id="decision-title" title="Decisão">
                        <DecisionForm
                            review={review}
                            deadline={deadline}
                            suggestedTriggerDate={suggested_trigger_date}
                        />
                    </Card>
                )}
                {review.status === 'pending' && !can_decide && (
                    <Card id="decision-title" title="Decisão">
                        <p className="text-sm text-slate-600">
                            Apenas quem pode gerenciar processos decide esta revisão.
                        </p>
                    </Card>
                )}
            </div>
        </ErpLayout>
    );
}

function DecisionForm({
    review,
    deadline,
    suggestedTriggerDate,
}: {
    review: ReviewView;
    deadline: DeadlineView;
    suggestedTriggerDate: string | null;
}) {
    const canRecalculate = deadline.is_open && deadline.can_recalculate;
    // G4/G5 (#107): the form always starts on "keep", so nothing changes unless the lawyer chooses it.
    const form = useForm({
        decision: 'keep',
        trigger_date: suggestedTriggerDate ?? '',
        confirmed_fatal_deadline: '',
        reason: '',
    });
    const { data, setData, errors, processing } = form;
    const [preview, setPreview] = useState<Preview>({ ready: false });

    useEffect(() => {
        if (data.decision !== 'recalculate' || data.trigger_date === '') {
            setPreview({ ready: false });
            return;
        }
        const controller = new AbortController();
        const timer = window.setTimeout(() => {
            fetch(`/erp/juridico/prazos/revisoes-publicacao/${review.id}/calculo?trigger_date=${data.trigger_date}`, {
                headers: { Accept: 'application/json' },
                credentials: 'same-origin',
                signal: controller.signal,
            })
                .then((response) =>
                    response.ok
                        ? (response.json() as Promise<Preview>)
                        : { ready: true as const, error: 'Não foi possível calcular a prévia.' },
                )
                .then(setPreview)
                .catch(() => undefined);
        }, 300);

        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [review.id, data.decision, data.trigger_date]);

    const previewFatal = preview.ready && 'calculation' in preview ? preview.calculation.fatal_date : null;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((current) => ({
            ...current,
            confirmed_fatal_deadline: current.decision === 'recalculate' ? (previewFatal ?? '') : '',
        }));
        form.post(`/erp/juridico/prazos/revisoes-publicacao/${review.id}/decisao`, { preserveScroll: true });
    };

    const submitLabel =
        data.decision === 'recalculate' && previewFatal
            ? `Aplicar novo prazo fatal (${formatPlainDateBR(previewFatal)})`
            : data.decision === 'cancel'
              ? 'Cancelar o prazo'
              : 'Manter o prazo';

    return (
        <form onSubmit={submit} className="space-y-5" noValidate>
            <fieldset aria-describedby={errors.decision ? 'decision-error' : undefined}>
                <legend className="text-sm font-medium text-slate-700">O que fazer com este prazo?</legend>
                <div className="mt-2 space-y-2 text-sm">
                    <label className="flex items-start gap-2">
                        <input
                            type="radio"
                            name="decision"
                            value="keep"
                            checked={data.decision === 'keep'}
                            onChange={() => setData('decision', 'keep')}
                            className="mt-1 focus-visible:outline-2 focus-visible:outline-indigo-600"
                        />
                        <span>
                            <strong>Manter</strong> — nada muda no prazo.
                        </span>
                    </label>
                    <label className={`flex items-start gap-2 ${canRecalculate ? '' : 'text-slate-400'}`}>
                        <input
                            type="radio"
                            name="decision"
                            value="recalculate"
                            disabled={!canRecalculate}
                            checked={data.decision === 'recalculate'}
                            onChange={() => setData('decision', 'recalculate')}
                            className="mt-1 focus-visible:outline-2 focus-visible:outline-indigo-600"
                        />
                        <span>
                            <strong>Recalcular</strong> — mesma regra, com a data do marco inicial que você confirmar.
                            {!deadline.can_recalculate && ' (Indisponível: prazo cadastrado sem os dados do cálculo.)'}
                        </span>
                    </label>
                    <label className={`flex items-start gap-2 ${deadline.is_open ? '' : 'text-slate-400'}`}>
                        <input
                            type="radio"
                            name="decision"
                            value="cancel"
                            disabled={!deadline.is_open}
                            checked={data.decision === 'cancel'}
                            onChange={() => setData('decision', 'cancel')}
                            className="mt-1 focus-visible:outline-2 focus-visible:outline-indigo-600"
                        />
                        <span>
                            <strong>Cancelar</strong> — o prazo deixa de constar como aberto.
                        </span>
                    </label>
                </div>
                <FieldError id="decision" error={errors.decision} />
            </fieldset>

            {data.decision === 'recalculate' && (
                <div className="space-y-4">
                    <div>
                        <label htmlFor="trigger_date" className="block text-sm font-medium text-slate-700">
                            Data do marco inicial ({TRIGGER_LABEL[deadline.trigger_kind ?? ''] ?? 'marco'})
                        </label>
                        <input
                            id="trigger_date"
                            type="date"
                            value={data.trigger_date}
                            onChange={(e) => setData('trigger_date', e.target.value)}
                            className={inputClass}
                            {...errorProps('trigger_date', errors.trigger_date)}
                        />
                        <FieldError id="trigger_date" error={errors.trigger_date} />
                    </div>
                    <section aria-labelledby="preview-title" aria-live="polite">
                        <h3 id="preview-title" className="mb-2 text-sm font-semibold text-slate-900">
                            Novo cálculo
                        </h3>
                        {!preview.ready && <p className="text-sm text-slate-500">Informe a data para calcular.</p>}
                        {preview.ready && 'error' in preview && <p className="text-sm text-red-700">{preview.error}</p>}
                        {preview.ready && 'calculation' in preview && (
                            <>
                                <p className="mb-2 text-sm">
                                    Prazo fatal: {formatPlainDateBR(deadline.fatal_deadline)} →{' '}
                                    <strong className="tabular-nums">
                                        {formatPlainDateBR(preview.calculation.fatal_date)}
                                    </strong>
                                </p>
                                <CalculationTrail calculation={preview.calculation} />
                            </>
                        )}
                    </section>
                </div>
            )}

            <div>
                <label htmlFor="reason" className="block text-sm font-medium text-slate-700">
                    {data.decision === 'cancel' ? 'Motivo do cancelamento' : 'Observação (opcional)'}
                </label>
                <textarea
                    id="reason"
                    rows={3}
                    value={data.reason}
                    maxLength={1000}
                    required={data.decision === 'cancel'}
                    onChange={(e) => setData('reason', e.target.value)}
                    className={inputClass}
                    {...errorProps('reason', errors.reason)}
                />
                <FieldError id="reason" error={errors.reason} />
            </div>

            <button
                type="submit"
                disabled={processing || (data.decision === 'recalculate' && !previewFatal)}
                className={primaryButton}
            >
                {submitLabel}
            </button>
        </form>
    );
}
