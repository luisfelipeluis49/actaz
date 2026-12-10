import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import CaseStatusBadge from '../../../../components/erp/CaseStatusBadge';
import CaseConfidentialityPanel, { type Confidentiality } from '../../../../components/law/CaseConfidentialityPanel';
import CasePortalPanel, { type PortalPublicationRow } from '../../../../components/law/CasePortalPanel';
import CaseDocumentRequirements, {
    type CaseContactOption,
    type CaseVaultOption,
    type DocumentRequirementView,
    type ExpectedKindOption,
} from '../../../../components/law/CaseDocumentRequirements';
import CaseCourtEvents from '../../../../components/hearings/CaseCourtEvents';
import CaseMovements from '../../../../components/law/CaseMovements';
import CaseOutcomePanel from '../../../../components/law/CaseOutcomePanel';
import CaseStallPeriods from '../../../../components/stagnation/CaseStallPeriods';
import StfLawyersNote from '../../../../components/law/StfLawyersNote';
import { PublicationReviewWarning } from '../../../../components/deadlines/PublicationReviews';
import {
    activityLabels,
    caseFieldLabels,
    caseInstanceLabels,
    casePhaseLabels,
    caseStatusLabels,
    caseTypeLabels,
    deadlineKindLabels,
    formatIsoDateBR,
    formatTimestampBR,
    labelFor,
    taskStatusLabels,
} from '../../../../i18n/cases';
import { formatCurrencyBRL } from '../../../../i18n/pt-BR';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CaseView {
    id: number;
    case_type: string;
    title: string;
    status: string;
    case_number: string | null;
    court: string | null;
    court_unit: string | null;
    district: string | null;
    state: string | null;
    instance: string | null;
    phase: string | null;
    practice_area: string | null;
    subject: string | null;
    opposing_party: string | null;
    cause_value_cents: number | null;
    opened_on: string | null;
    closed_on: string | null;
    description: string | null;
    outcome: string | null;
    outcome_at: string | null;
    outcome_amount: string | null;
    revision: number;
}

interface DeadlineRow {
    id: number;
    title: string;
    kind: string;
    soft_deadline: string;
    fatal_deadline: string;
    completed_at: string | null;
    cancelled_at: string | null;
    publication_review_id: number | null;
    portal_visible: boolean;
}

interface TaskRow {
    id: number;
    title: string;
    status: string;
    area: string;
    due_on: string | null;
    assignee_name: string | null;
}

interface ActivityRow {
    id: number;
    action: string;
    user_name: string | null;
    metadata: { fields?: string[]; from?: string; to?: string } & Record<string, unknown>;
    created_at: string;
}

interface Props {
    firm: { id: number; name: string };
    can_manage: boolean;
    can_log_expenses: boolean;
    can_view_fees: boolean;
    can_validate_documents: boolean;
    ai_validation_enabled: boolean;
    document_expected_kinds: ExpectedKindOption[];
    document_requirements: DocumentRequirementView[];
    case_contacts: CaseContactOption[];
    case_vault_documents: CaseVaultOption[];
    practice_areas: { value: string; label: string }[];
    legal_case: CaseView;
    client: {
        id: number;
        name: string;
        email: string | null;
        phone: string | null;
    } | null;
    responsible: { id: number; name: string } | null;
    deadlines: DeadlineRow[];
    tasks: TaskRow[];
    activity: ActivityRow[];
    confidentiality: Confidentiality;
    can_manage_portal: boolean;
    portal_enabled: boolean;
    portal_status_summary: string | null;
    portal_publications: PortalPublicationRow[];
}

function Section({ title, id, children }: { title: string; id: string; children: ReactNode }) {
    return (
        <section aria-labelledby={id} className="rounded-xl border border-slate-200 bg-white p-6">
            <h2 id={id} className="mb-4 text-base font-semibold text-slate-900">
                {title}
            </h2>
            {children}
        </section>
    );
}

function Detail({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">{label}</dt>
            <dd className="mt-1 text-sm text-slate-900">{children}</dd>
        </div>
    );
}

function describeActivity(row: ActivityRow): string {
    if (row.action === 'legal_case.status_changed' && row.metadata.from && row.metadata.to) {
        return `${labelFor(caseStatusLabels, row.metadata.from)} → ${labelFor(caseStatusLabels, row.metadata.to)}`;
    }
    if (row.action === 'legal_case.updated' && Array.isArray(row.metadata.fields)) {
        return `Campos alterados: ${row.metadata.fields.map((field) => caseFieldLabels[field] ?? field).join(', ')}`;
    }
    return '';
}

export default function Show({
    firm,
    can_manage,
    can_log_expenses,
    can_view_fees,
    can_validate_documents,
    ai_validation_enabled,
    document_expected_kinds,
    document_requirements,
    case_contacts,
    case_vault_documents,
    practice_areas,
    legal_case,
    client,
    responsible,
    deadlines,
    tasks,
    activity,
    confidentiality,
    can_manage_portal,
    portal_enabled,
    portal_status_summary,
    portal_publications,
}: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const areaLabels = Object.fromEntries(practice_areas.map((area) => [area.value, area.label]));
    const judicial = legal_case.case_type === 'judicial';
    const today = new Intl.DateTimeFormat('en-CA', {
        timeZone: 'America/Sao_Paulo',
    }).format(new Date());

    return (
        <ErpLayout firmName={firm.name} title={legal_case.title}>
            <Head title={`${legal_case.title} — ActaZ`} />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <div className="mb-6 flex flex-wrap items-center justify-between gap-3">
                <div className="flex flex-wrap items-center gap-3 text-sm text-slate-600">
                    <CaseStatusBadge status={legal_case.status} />
                    <span>{labelFor(caseTypeLabels, legal_case.case_type)}</span>
                    {judicial && <span className="font-mono">{legal_case.case_number ?? 'Sem número CNJ'}</span>}
                </div>
                <div className="flex gap-2">
                    <Link
                        href="/erp/juridico/processos"
                        className="rounded-lg border border-slate-300 bg-white px-4 py-2 text-sm text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                    >
                        Voltar à lista
                    </Link>
                    {can_manage && (
                        <Link
                            href={`/erp/juridico/cases/${legal_case.id}/editar`}
                            className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                        >
                            Editar
                        </Link>
                    )}
                </div>
            </div>

            <nav aria-label="Abas do processo" className="mb-6 flex gap-2 overflow-x-auto border-b border-slate-200">
                <Link
                    href={`/erp/juridico/cases/${legal_case.id}`}
                    aria-current="page"
                    className="whitespace-nowrap border-b-2 border-slate-900 px-4 py-3 text-sm font-medium"
                >
                    Processo
                </Link>
                {can_log_expenses && (
                    <Link
                        href={`/erp/juridico/cases/${legal_case.id}/despesas`}
                        className="whitespace-nowrap border-b-2 border-transparent px-4 py-3 text-sm text-slate-600 hover:border-slate-300"
                    >
                        Despesas
                    </Link>
                )}
                {can_view_fees && (
                    <Link
                        href={`/erp/juridico/cases/${legal_case.id}/honorarios`}
                        className="whitespace-nowrap border-b-2 border-transparent px-4 py-3 text-sm text-slate-600 hover:border-slate-300"
                    >
                        Honorários
                    </Link>
                )}
            </nav>

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    <Section title="Resumo" id="case-summary">
                        <dl className="grid gap-4 sm:grid-cols-2">
                            {judicial ? (
                                <>
                                    <Detail label="Tribunal">{legal_case.court ?? '—'}</Detail>
                                    <Detail label="Vara / órgão julgador">{legal_case.court_unit ?? '—'}</Detail>
                                    <Detail label="Comarca / foro">
                                        {[legal_case.district, legal_case.state].filter(Boolean).join(' / ') || '—'}
                                    </Detail>
                                    <Detail label="Instância">
                                        {labelFor(caseInstanceLabels, legal_case.instance)}
                                    </Detail>
                                    <Detail label="Fase">{labelFor(casePhaseLabels, legal_case.phase)}</Detail>
                                </>
                            ) : (
                                <Detail label="Assunto">{legal_case.subject ?? '—'}</Detail>
                            )}
                            <Detail label="Área de atuação">{labelFor(areaLabels, legal_case.practice_area)}</Detail>
                            <Detail label={judicial ? 'Valor da causa' : 'Valor envolvido'}>
                                {legal_case.cause_value_cents === null
                                    ? '—'
                                    : formatCurrencyBRL(legal_case.cause_value_cents)}
                            </Detail>
                            <Detail label="Responsável">{responsible?.name ?? '—'}</Detail>
                            <Detail label="Abertura">{formatIsoDateBR(legal_case.opened_on)}</Detail>
                            <Detail label="Encerramento">{formatIsoDateBR(legal_case.closed_on)}</Detail>
                        </dl>
                        {legal_case.description && (
                            <div className="mt-4 border-t border-slate-100 pt-4">
                                <h3 className="text-xs font-medium uppercase tracking-wider text-slate-500">
                                    Descrição / observações
                                </h3>
                                <p className="mt-1 whitespace-pre-line text-sm text-slate-900">
                                    {legal_case.description}
                                </p>
                            </div>
                        )}
                    </Section>

                    <Section title="Prazos" id="case-deadlines">
                        {deadlines.length === 0 ? (
                            <p className="text-sm text-slate-600">Nenhum prazo vinculado a este caso.</p>
                        ) : (
                            <div className="overflow-x-auto">
                                <table className="min-w-full divide-y divide-slate-200 text-sm">
                                    <thead className="text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                                        <tr>
                                            <th scope="col" className="py-2 pr-4">
                                                Prazo
                                            </th>
                                            <th scope="col" className="py-2 pr-4">
                                                Tipo
                                            </th>
                                            <th scope="col" className="py-2 pr-4">
                                                Prazo interno
                                            </th>
                                            <th scope="col" className="py-2 pr-4">
                                                Prazo fatal
                                            </th>
                                            <th scope="col" className="py-2">
                                                Situação
                                            </th>
                                        </tr>
                                    </thead>
                                    <tbody className="divide-y divide-slate-100">
                                        {deadlines.map((deadline) => {
                                            const overdue =
                                                !deadline.completed_at &&
                                                !deadline.cancelled_at &&
                                                deadline.fatal_deadline < today;
                                            return (
                                                <tr key={deadline.id}>
                                                    <td className="py-2 pr-4 font-medium text-slate-900">
                                                        {deadline.title}
                                                        <PublicationReviewWarning
                                                            reviewId={deadline.publication_review_id}
                                                        />
                                                    </td>
                                                    <td className="py-2 pr-4 text-slate-700">
                                                        {labelFor(deadlineKindLabels, deadline.kind)}
                                                    </td>
                                                    <td className="py-2 pr-4 text-slate-700">
                                                        {formatIsoDateBR(deadline.soft_deadline)}
                                                    </td>
                                                    <td className="py-2 pr-4 font-medium text-slate-900">
                                                        {formatIsoDateBR(deadline.fatal_deadline)}
                                                    </td>
                                                    <td className="py-2">
                                                        {deadline.cancelled_at ? (
                                                            <span className="text-slate-500">Cancelado</span>
                                                        ) : deadline.completed_at ? (
                                                            <span className="text-emerald-700">Cumprido</span>
                                                        ) : overdue ? (
                                                            <span className="font-medium text-red-700">Vencido</span>
                                                        ) : (
                                                            <span className="text-slate-700">Em aberto</span>
                                                        )}
                                                    </td>
                                                </tr>
                                            );
                                        })}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </Section>

                    <Section title="Tarefas" id="case-tasks">
                        {tasks.length === 0 ? (
                            <p className="text-sm text-slate-600">Nenhuma tarefa vinculada a este caso.</p>
                        ) : (
                            <ul className="divide-y divide-slate-100">
                                {tasks.map((task) => (
                                    <li
                                        key={task.id}
                                        className="flex flex-wrap items-center justify-between gap-2 py-2 text-sm"
                                    >
                                        <span className="font-medium text-slate-900">{task.title}</span>
                                        <span className="text-slate-600">
                                            {labelFor(taskStatusLabels, task.status)}
                                            {' · '}
                                            {task.due_on
                                                ? `Vence em ${formatIsoDateBR(task.due_on)}`
                                                : 'Sem vencimento'}
                                            {task.assignee_name ? ` · ${task.assignee_name}` : ''}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Section>

                    <StfLawyersNote caseNumber={legal_case.case_number} />
                    <CaseDocumentRequirements
                        caseId={legal_case.id}
                        canValidate={can_validate_documents}
                        aiEnabled={ai_validation_enabled}
                        expectedKinds={document_expected_kinds}
                        requirements={document_requirements}
                        contacts={case_contacts}
                        vaultDocuments={case_vault_documents}
                    />
                    <CaseCourtEvents caseId={legal_case.id} />
                    {judicial && <CaseMovements caseId={legal_case.id} />}
                    {judicial && <CaseStallPeriods caseId={legal_case.id} />}
                    <CaseOutcomePanel caseId={legal_case.id} legalCase={legal_case} canManage={can_manage} />
                </div>

                <div className="space-y-6">
                    <CaseConfidentialityPanel caseId={legal_case.id} confidentiality={confidentiality} />
                    <CasePortalPanel
                        caseId={legal_case.id}
                        isSealed={confidentiality.is_sealed}
                        canManagePortal={can_manage_portal}
                        portalEnabled={portal_enabled}
                        portalStatusSummary={portal_status_summary}
                        deadlines={deadlines}
                        publications={portal_publications}
                        requirements={document_requirements}
                    />
                    <Section title="Cliente e partes" id="case-parties">
                        <dl className="space-y-4">
                            <Detail label="Cliente">
                                {client ? (
                                    <>
                                        <span className="font-medium">{client.name}</span>
                                        {client.email && <span className="block text-slate-600">{client.email}</span>}
                                        {client.phone && <span className="block text-slate-600">{client.phone}</span>}
                                    </>
                                ) : (
                                    'Não vinculado'
                                )}
                            </Detail>
                            <Detail label="Parte contrária">{legal_case.opposing_party ?? '—'}</Detail>
                        </dl>
                    </Section>

                    <Section title="Histórico" id="case-activity">
                        {activity.length === 0 ? (
                            <p className="text-sm text-slate-600">Nenhuma atividade registrada.</p>
                        ) : (
                            <ol className="space-y-3">
                                {activity.map((row) => (
                                    <li key={row.id} className="border-l-2 border-slate-200 pl-3 text-sm">
                                        <p className="font-medium text-slate-900">
                                            {activityLabels[row.action] ?? row.action}
                                        </p>
                                        {describeActivity(row) && (
                                            <p className="text-slate-600">{describeActivity(row)}</p>
                                        )}
                                        <p className="text-xs text-slate-500">
                                            <time dateTime={row.created_at}>{formatTimestampBR(row.created_at)}</time>
                                            {row.user_name ? ` · ${row.user_name}` : ''}
                                        </p>
                                    </li>
                                ))}
                            </ol>
                        )}
                    </Section>
                </div>
            </div>
        </ErpLayout>
    );
}
