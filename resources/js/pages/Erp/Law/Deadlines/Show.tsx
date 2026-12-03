import { Head, Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';
import CalculationTrail, {
    formatPlainDateBR,
    type Calculation,
} from '../../../../components/deadlines/CalculationTrail';
import WorkflowStatusBadge from '../../../../components/deadlines/WorkflowStatusBadge';
import { formatTimestampBR } from '../../../../i18n/cases';
import {
    WORKFLOW_STATUSES,
    reviewStatusLabels,
    workflowStatusLabels,
    workflowStepHints,
    type WorkflowStatus,
} from '../../../../i18n/deadlineWorkflow';
import ErpLayout from '../../../../layouts/ErpLayout';

interface DeadlineDetail {
    id: number;
    title: string;
    kind: string;
    substantive_nature: 'judicial' | 'extrajudicial' | null;
    legal_case_id: number;
    case_title: string;
    case_number: string | null;
    assignee_id: number | null;
    assignee_name: string | null;
    soft_deadline: string;
    fatal_deadline: string;
    workflow_status: WorkflowStatus;
    /** #91: set when a lawyer cancelled the deadline after a publication review; it is then closed. */
    cancelled_on: string | null;
    calculation: Calculation | null;
}

interface ProofRow {
    id: number;
    protocol_number: string;
    filed_at: string;
    size: number;
    mime: string;
    sha256: string;
    review_status: 'approved' | 'returned' | null;
    reviewed_at: string | null;
    return_reason: string | null;
    uploaded_by_name: string | null;
    reviewed_by_name: string | null;
    download_url: string;
    after_fatal_deadline: boolean;
}

interface Abilities {
    assign: boolean;
    start: boolean;
    file: boolean;
    check: boolean;
    is_filer: boolean;
}

interface Props {
    firm: { id: number; name: string };
    deadline: DeadlineDetail;
    proofs: ProofRow[];
    assignable: { id: number; name: string }[];
    abilities: Abilities;
    today: string;
    warning: string | null;
    max_proof_kilobytes: number;
}

const KIND_LABEL: Record<string, string> = {
    procedural: 'Processual',
    substantive: 'Material',
};

const NATURE_LABEL: Record<string, string> = {
    judicial: 'judicial (ajuizamento)',
    extrajudicial: 'extrajudicial',
};

const inputClass =
    'mt-1 block w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600 aria-[invalid=true]:border-red-500';
const primaryButton =
    'rounded-md bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600';
const secondaryButton =
    'rounded-md border border-slate-300 bg-white px-4 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600';

function describedBy(id: string, error?: string, hint?: boolean): string | undefined {
    const ids = [hint ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean);
    return ids.length > 0 ? ids.join(' ') : undefined;
}

function Field({
    id,
    label,
    error,
    hint,
    children,
}: {
    id: string;
    label: string;
    error?: string;
    hint?: string;
    children: ReactNode;
}) {
    return (
        <div>
            <label htmlFor={id} className="block text-sm font-medium text-slate-700">
                {label}
            </label>
            {children}
            {hint && (
                <p id={`${id}-hint`} className="mt-1 text-xs text-slate-500">
                    {hint}
                </p>
            )}
            {error && (
                <p id={`${id}-error`} className="mt-1 text-sm text-red-700">
                    {error}
                </p>
            )}
        </div>
    );
}

function formatBytes(size: number): string {
    if (size < 1024 * 1024) {
        return `${Math.max(1, Math.round(size / 1024))} KB`;
    }
    return `${(size / (1024 * 1024)).toFixed(1).replace('.', ',')} MB`;
}

/** Current São Paulo time as a `datetime-local` value, used as the input's maximum. */
function nowLocalSaoPaulo(): string {
    const parts = new Intl.DateTimeFormat('en-CA', {
        timeZone: 'America/Sao_Paulo',
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        hourCycle: 'h23',
    }).formatToParts(new Date());
    const get = (type: string) => parts.find((p) => p.type === type)?.value ?? '00';
    return `${get('year')}-${get('month')}-${get('day')}T${get('hour')}:${get('minute')}`;
}

export default function DeadlineShow({
    firm,
    deadline,
    proofs,
    assignable,
    abilities,
    warning,
    max_proof_kilobytes,
}: Props) {
    const page = usePage<{ status?: string; errors?: Record<string, string> }>();
    const toast = typeof page.props.status === 'string' ? page.props.status : null;
    const workflowError = page.props.errors?.workflow;
    const base = `/erp/juridico/prazos/${deadline.id}`;
    const current = WORKFLOW_STATUSES.indexOf(deadline.workflow_status);

    const assignForm = useForm({
        assignee_id: deadline.assignee_id ? String(deadline.assignee_id) : '',
    });
    const startForm = useForm({});
    const fileForm = useForm<{
        proof: File | null;
        protocol_number: string;
        filed_at: string;
    }>({
        proof: null,
        protocol_number: '',
        filed_at: '',
    });
    const checkForm = useForm({ proof_matches: false });
    const returnForm = useForm({ reason: '' });

    const submitAssign = (event: FormEvent) => {
        event.preventDefault();
        assignForm.post(`${base}/atribuicao`, { preserveScroll: true });
    };
    const submitStart = (event: FormEvent) => {
        event.preventDefault();
        startForm.post(`${base}/inicio`, { preserveScroll: true });
    };
    const submitFiling = (event: FormEvent) => {
        event.preventDefault();
        fileForm.post(`${base}/protocolo`, {
            forceFormData: true,
            preserveScroll: true,
        });
    };
    const submitCheck = (event: FormEvent) => {
        event.preventDefault();
        checkForm.post(`${base}/conclusao`, { preserveScroll: true });
    };
    const submitReturn = (event: FormEvent) => {
        event.preventDefault();
        returnForm.post(`${base}/devolucao`, { preserveScroll: true });
    };

    const maxMegabytes = Math.round(max_proof_kilobytes / 1024);

    return (
        <ErpLayout firmName={firm.name} title="Prazo">
            <Head title={`${deadline.title} — Prazo — ActaZ`} />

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
            {warning && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-900"
                >
                    {warning}
                </div>
            )}
            {workflowError && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800"
                >
                    {workflowError}
                </div>
            )}

            <section aria-labelledby="deadline-title" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                <div className="flex flex-wrap items-start justify-between gap-4">
                    <div>
                        <h2 id="deadline-title" className="text-lg font-semibold text-slate-900">
                            {deadline.title}
                        </h2>
                        <p className="text-sm text-slate-500">
                            {KIND_LABEL[deadline.kind] ?? deadline.kind}
                            {deadline.substantive_nature && ` — ${NATURE_LABEL[deadline.substantive_nature]}`}
                        </p>
                        <p className="mt-2 text-sm">
                            <Link
                                href={`/erp/juridico/cases/${deadline.legal_case_id}`}
                                className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                            >
                                {deadline.case_number ?? deadline.case_title}
                            </Link>
                            {deadline.case_number && <span className="text-slate-500"> — {deadline.case_title}</span>}
                        </p>
                    </div>
                    {deadline.cancelled_on ? (
                        <span className="rounded-full bg-slate-200 px-2.5 py-0.5 text-xs font-medium text-slate-800">
                            Cancelado
                        </span>
                    ) : (
                        <WorkflowStatusBadge status={deadline.workflow_status} />
                    )}
                </div>
                <dl className="mt-4 grid gap-4 text-sm sm:grid-cols-3">
                    <div>
                        <dt className="text-slate-500">Prazo fatal</dt>
                        <dd className="font-semibold tabular-nums text-slate-900">
                            {formatPlainDateBR(deadline.fatal_deadline)}
                        </dd>
                    </div>
                    <div>
                        <dt className="text-slate-500">Prazo interno</dt>
                        <dd className="tabular-nums text-slate-900">{formatPlainDateBR(deadline.soft_deadline)}</dd>
                    </div>
                    <div>
                        <dt className="text-slate-500">Responsável</dt>
                        <dd className="text-slate-900">{deadline.assignee_name ?? 'Sem responsável'}</dd>
                    </div>
                </dl>
                {deadline.calculation && (
                    <details className="mt-4">
                        <summary className="cursor-pointer text-xs font-medium text-indigo-700 focus-visible:outline-2 focus-visible:outline-indigo-600">
                            Memória de cálculo
                        </summary>
                        <div className="mt-2 max-w-xl">
                            <CalculationTrail calculation={deadline.calculation} />
                        </div>
                    </details>
                )}
            </section>

            <section aria-labelledby="steps-title" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                <h2 id="steps-title" className="mb-4 text-base font-semibold text-slate-900">
                    Etapas
                </h2>
                <ol className="grid gap-3 sm:grid-cols-5">
                    {WORKFLOW_STATUSES.map((status, index) => {
                        const done = index < current;
                        const active = index === current;
                        return (
                            <li
                                key={status}
                                aria-current={active ? 'step' : undefined}
                                className={`rounded-lg border px-3 py-2 text-sm ${
                                    active
                                        ? 'border-indigo-500 bg-indigo-50 font-semibold text-indigo-900'
                                        : done
                                          ? 'border-emerald-200 bg-emerald-50 text-emerald-900'
                                          : 'border-slate-200 text-slate-500'
                                }`}
                            >
                                <span className="sr-only">
                                    {done ? 'Etapa concluída: ' : active ? 'Etapa atual: ' : 'Próxima etapa: '}
                                </span>
                                {index + 1}. {workflowStatusLabels[status]}
                            </li>
                        );
                    })}
                </ol>
                <p className="mt-3 text-sm text-slate-600">
                    {deadline.cancelled_on
                        ? `Prazo cancelado em ${formatPlainDateBR(deadline.cancelled_on)}, após a revisão da publicação de origem. Não admite mais andamento.`
                        : workflowStepHints[deadline.workflow_status]}
                </p>
            </section>

            <div className="grid gap-6 lg:grid-cols-2">
                {abilities.assign && (
                    <form
                        onSubmit={submitAssign}
                        noValidate
                        aria-labelledby="assign-title"
                        className="space-y-4 rounded-xl border border-slate-200 bg-white p-6"
                    >
                        <h2 id="assign-title" className="text-base font-semibold text-slate-900">
                            {deadline.assignee_id ? 'Reatribuir responsável' : 'Atribuir responsável'}
                        </h2>
                        <Field
                            id="assignee_id"
                            label="Advogado responsável"
                            error={assignForm.errors.assignee_id}
                            hint="Somente advogados ativos, com acesso a este processo."
                        >
                            <select
                                id="assignee_id"
                                value={assignForm.data.assignee_id}
                                onChange={(e) => assignForm.setData('assignee_id', e.target.value)}
                                aria-invalid={Boolean(assignForm.errors.assignee_id)}
                                aria-describedby={describedBy('assignee_id', assignForm.errors.assignee_id, true)}
                                className={inputClass}
                            >
                                <option value="">Selecione…</option>
                                {assignable.map((member) => (
                                    <option key={member.id} value={member.id}>
                                        {member.name}
                                    </option>
                                ))}
                            </select>
                        </Field>
                        <button type="submit" disabled={assignForm.processing} className={primaryButton}>
                            Salvar responsável
                        </button>
                    </form>
                )}

                {abilities.start && (
                    <form
                        onSubmit={submitStart}
                        aria-labelledby="start-title"
                        className="space-y-4 rounded-xl border border-slate-200 bg-white p-6"
                    >
                        <h2 id="start-title" className="text-base font-semibold text-slate-900">
                            Iniciar trabalho
                        </h2>
                        <p className="text-sm text-slate-600">Você é o responsável por este prazo.</p>
                        <button type="submit" disabled={startForm.processing} className={primaryButton}>
                            Iniciar trabalho
                        </button>
                    </form>
                )}

                {abilities.file && (
                    <form
                        onSubmit={submitFiling}
                        noValidate
                        encType="multipart/form-data"
                        aria-labelledby="filing-title"
                        className="space-y-4 rounded-xl border border-slate-200 bg-white p-6"
                    >
                        <h2 id="filing-title" className="text-base font-semibold text-slate-900">
                            Registrar protocolo
                        </h2>
                        <Field
                            id="proof"
                            label="Comprovante de protocolo"
                            error={fileForm.errors.proof}
                            hint={`PDF, JPG ou PNG, até ${maxMegabytes} MB.`}
                        >
                            <input
                                id="proof"
                                type="file"
                                accept="application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png"
                                required
                                onChange={(e) => fileForm.setData('proof', e.target.files?.[0] ?? null)}
                                aria-invalid={Boolean(fileForm.errors.proof)}
                                aria-describedby={describedBy('proof', fileForm.errors.proof, true)}
                                className={inputClass}
                            />
                        </Field>
                        <Field id="protocol_number" label="Número do protocolo" error={fileForm.errors.protocol_number}>
                            <input
                                id="protocol_number"
                                type="text"
                                required
                                maxLength={100}
                                value={fileForm.data.protocol_number}
                                onChange={(e) => fileForm.setData('protocol_number', e.target.value)}
                                aria-invalid={Boolean(fileForm.errors.protocol_number)}
                                aria-describedby={describedBy('protocol_number', fileForm.errors.protocol_number)}
                                className={inputClass}
                            />
                        </Field>
                        <Field
                            id="filed_at"
                            label="Data e hora do protocolo"
                            error={fileForm.errors.filed_at}
                            hint="Horário de Brasília. Não pode estar no futuro."
                        >
                            <input
                                id="filed_at"
                                type="datetime-local"
                                required
                                max={nowLocalSaoPaulo()}
                                value={fileForm.data.filed_at}
                                onChange={(e) => fileForm.setData('filed_at', e.target.value)}
                                aria-invalid={Boolean(fileForm.errors.filed_at)}
                                aria-describedby={describedBy('filed_at', fileForm.errors.filed_at, true)}
                                className={inputClass}
                            />
                        </Field>
                        <button type="submit" disabled={fileForm.processing} className={primaryButton}>
                            Registrar protocolo
                        </button>
                    </form>
                )}

                {deadline.workflow_status === 'filed' && abilities.is_filer && (
                    <div
                        role="note"
                        className="rounded-xl border border-violet-200 bg-violet-50 p-6 text-sm text-violet-900"
                    >
                        Você registrou este protocolo. A conferência (dupla checagem) deve ser feita por outra pessoa.
                    </div>
                )}

                {abilities.check && (
                    <section
                        aria-labelledby="check-title"
                        className="space-y-6 rounded-xl border border-slate-200 bg-white p-6"
                    >
                        <h2 id="check-title" className="text-base font-semibold text-slate-900">
                            Dupla checagem
                        </h2>
                        <form onSubmit={submitCheck} noValidate className="space-y-3">
                            <div className="flex items-start gap-2">
                                <input
                                    id="proof_matches"
                                    type="checkbox"
                                    checked={checkForm.data.proof_matches}
                                    onChange={(e) => checkForm.setData('proof_matches', e.target.checked)}
                                    aria-invalid={Boolean(checkForm.errors.proof_matches)}
                                    aria-describedby={describedBy('proof_matches', checkForm.errors.proof_matches)}
                                    className="mt-1 h-4 w-4 rounded border-slate-300 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                />
                                <label htmlFor="proof_matches" className="text-sm text-slate-700">
                                    Conferi o comprovante: o processo, a peça e o protocolo correspondem a este prazo.
                                </label>
                            </div>
                            {checkForm.errors.proof_matches && (
                                <p id="proof_matches-error" className="text-sm text-red-700">
                                    {checkForm.errors.proof_matches}
                                </p>
                            )}
                            <button type="submit" disabled={checkForm.processing} className={primaryButton}>
                                Confirmar e marcar como cumprido
                            </button>
                        </form>
                        <form onSubmit={submitReturn} noValidate className="space-y-3 border-t border-slate-200 pt-4">
                            <Field id="reason" label="Motivo da devolução" error={returnForm.errors.reason}>
                                <textarea
                                    id="reason"
                                    rows={3}
                                    maxLength={1000}
                                    value={returnForm.data.reason}
                                    onChange={(e) => returnForm.setData('reason', e.target.value)}
                                    aria-invalid={Boolean(returnForm.errors.reason)}
                                    aria-describedby={describedBy('reason', returnForm.errors.reason)}
                                    className={inputClass}
                                />
                            </Field>
                            <button type="submit" disabled={returnForm.processing} className={secondaryButton}>
                                Devolver para correção
                            </button>
                        </form>
                    </section>
                )}
            </div>

            <section aria-labelledby="proofs-title" className="mt-6 rounded-xl border border-slate-200 bg-white p-6">
                <h2 id="proofs-title" className="mb-4 text-base font-semibold text-slate-900">
                    Comprovantes de protocolo
                </h2>
                {proofs.length === 0 ? (
                    <p className="text-sm text-slate-500">Nenhum protocolo registrado.</p>
                ) : (
                    <div className="overflow-x-auto">
                        <table className="min-w-full divide-y divide-slate-200 text-sm">
                            <caption className="sr-only">
                                Protocolos registrados, do mais recente ao mais antigo
                            </caption>
                            <thead className="text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                                <tr>
                                    <th scope="col" className="px-3 py-2">
                                        Protocolo
                                    </th>
                                    <th scope="col" className="px-3 py-2">
                                        Data e hora
                                    </th>
                                    <th scope="col" className="px-3 py-2">
                                        Registrado por
                                    </th>
                                    <th scope="col" className="px-3 py-2">
                                        Conferência
                                    </th>
                                    <th scope="col" className="px-3 py-2">
                                        Arquivo
                                    </th>
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-slate-200">
                                {proofs.map((proof) => (
                                    <tr key={proof.id} className="align-top">
                                        <td className="px-3 py-2 font-medium text-slate-900">
                                            {proof.protocol_number}
                                        </td>
                                        <td className="px-3 py-2 tabular-nums text-slate-700">
                                            {formatTimestampBR(proof.filed_at)}
                                            {proof.after_fatal_deadline && (
                                                <span className="ml-2 inline-flex rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-900">
                                                    Após o prazo fatal
                                                </span>
                                            )}
                                        </td>
                                        <td className="px-3 py-2 text-slate-700">{proof.uploaded_by_name ?? '—'}</td>
                                        <td className="px-3 py-2 text-slate-700">
                                            {proof.review_status ? (
                                                <>
                                                    <p>
                                                        {reviewStatusLabels[proof.review_status]}
                                                        {proof.reviewed_by_name && ` por ${proof.reviewed_by_name}`}
                                                        {proof.reviewed_at &&
                                                            ` em ${formatTimestampBR(proof.reviewed_at)}`}
                                                    </p>
                                                    {proof.return_reason && (
                                                        <p className="text-xs text-slate-500">
                                                            Motivo: {proof.return_reason}
                                                        </p>
                                                    )}
                                                </>
                                            ) : (
                                                'Aguardando'
                                            )}
                                        </td>
                                        <td className="px-3 py-2">
                                            <a
                                                href={proof.download_url}
                                                className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                            >
                                                Baixar ({proof.mime === 'application/pdf' ? 'PDF' : 'imagem'},{' '}
                                                {formatBytes(proof.size)})
                                            </a>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </section>
        </ErpLayout>
    );
}
