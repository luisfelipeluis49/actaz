import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatDateBr, lgpdText } from '../../../i18n/lgpd';

interface DeletionCategoryItem {
    category: string;
    label: string;
    action: string;
    action_label: string;
    legal_basis: string | null;
    retained_until: string | null;
    count: number;
}

interface DeletionPreview {
    can_erase_completely: boolean;
    requires_partial_anonymization: boolean;
    categories: DeletionCategoryItem[];
}

interface EventView {
    id: number;
    actor_user_id: number | null;
    actor_kind: string;
    event_type: string;
    from_status: string | null;
    to_status: string | null;
    summary: string | null;
    created_at: number;
}

interface Props {
    firm: { id: number; name: string };
    request: {
        id: number;
        contact_id: number | null;
        request_type: string;
        channel: string;
        received_on: string;
        due_on: string;
        simplified_replied_at: number | null;
        status: string;
        is_overdue: boolean;
        identity_verified_at: number | null;
        identity_verification_method: string | null;
        decision_reason: string | null;
        response_text: string;
        response_sent_at: number | null;
        response_channel: string | null;
        export_status: string | null;
        export_expires_at: number | null;
        export_error_code: string | null;
        correction_task_id: number | null;
        revision: number;
        can_decide_deletion: boolean;
    };
    contact: { id: number; name: string; email: string | null; contact_type: string } | null;
    events: EventView[];
    deletion_preview: DeletionPreview | null;
}

export default function LgpdRequestShow({ firm, request, contact, events, deletion_preview }: Props) {
    const verifyForm = useForm({
        expected_revision: request.revision,
        method: '',
    });

    const exportForm = useForm({
        expected_revision: request.revision,
    });

    const deletionForm = useForm({
        expected_revision: request.revision,
        status: deletion_preview?.can_erase_completely ? 'atendida' : 'negada_parcial',
        reason: request.decision_reason ?? '',
        response_text: request.response_text,
    });

    const correctionForm = useForm({
        expected_revision: request.revision,
        name: contact?.name ?? '',
        email: contact?.email ?? '',
        phone: '',
        note: '',
    });

    const revokeForm = useForm({
        expected_revision: request.revision,
    });

    const responseForm = useForm({
        expected_revision: request.revision,
        response_text: request.response_text,
    });

    const isExportType = request.request_type === 'acesso' || request.request_type === 'portabilidade';
    const isDeletionType =
        request.request_type === 'eliminacao' || request.request_type === 'anonimizacao_bloqueio_eliminacao';

    const submitVerify = (e: FormEvent) => {
        e.preventDefault();
        verifyForm.post(`/adm/lgpd/${request.id}/verificar-identidade`, { preserveScroll: true });
    };

    const submitExport = (e: FormEvent) => {
        e.preventDefault();
        exportForm.post(`/adm/lgpd/${request.id}/exportar`, { preserveScroll: true });
    };

    const submitDeletion = (e: FormEvent) => {
        e.preventDefault();
        deletionForm.post(`/adm/lgpd/${request.id}/decisao-eliminacao`, { preserveScroll: true });
    };

    const submitCorrection = (e: FormEvent) => {
        e.preventDefault();
        correctionForm.post(`/adm/lgpd/${request.id}/correcao`, { preserveScroll: true });
    };

    const submitRevoke = (e: FormEvent) => {
        e.preventDefault();
        revokeForm.post(`/adm/lgpd/${request.id}/revogar-consentimento`, { preserveScroll: true });
    };

    const submitResponse = (e: FormEvent) => {
        e.preventDefault();
        responseForm.post(`/adm/lgpd/${request.id}/resposta`, { preserveScroll: true });
    };

    return (
        <ErpLayout firmName={firm.name} title={`Solicitação LGPD #${request.id}`}>
            <Head title={`Solicitação LGPD #${request.id}`} />

            <div className="space-y-6">
                <div className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <Link href="/adm/lgpd" className="text-sm font-medium text-slate-600 hover:text-slate-900">
                            ← Voltar para Solicitações LGPD
                        </Link>
                        <h1 className="mt-1 text-2xl font-semibold text-slate-900">
                            Solicitação #{request.id} —{' '}
                            {lgpdText.requestTypes[request.request_type] ?? request.request_type}
                        </h1>
                        <p className="mt-1 text-sm text-slate-600">
                            Titular: {contact?.name ?? 'Eliminado/anonimizado'} · Canal:{' '}
                            {lgpdText.channels[request.channel] ?? request.channel} · Recebida em{' '}
                            {formatDateBr(request.received_on)} · Prazo legal: {formatDateBr(request.due_on)}
                        </p>
                    </div>

                    <div className="flex items-center gap-2">
                        {request.is_overdue && (
                            <span className="rounded-full bg-red-100 px-3 py-1 text-xs font-semibold text-red-800">
                                {lgpdText.overdueBadge}
                            </span>
                        )}
                        <span className="rounded-full bg-slate-200 px-3 py-1 text-xs font-semibold text-slate-800">
                            {lgpdText.statuses[request.status] ?? request.status}
                        </span>
                    </div>
                </div>

                {request.status === 'identidade_pendente' && (
                    <section className="rounded-xl border border-amber-200 bg-amber-50 p-5">
                        <h2 className="text-base font-semibold text-amber-950">Verificação de identidade pendente</h2>
                        <p className="mt-1 text-sm text-amber-900">
                            Registre como a identidade do titular foi confirmada antes de liberar exportações, correções
                            ou eliminações.
                        </p>
                        <form onSubmit={submitVerify} className="mt-3 flex flex-wrap items-end gap-3">
                            <div className="flex-1 min-w-[240px]">
                                <label htmlFor="verify-method" className="block text-xs font-medium text-amber-950">
                                    Meio de confirmação
                                </label>
                                <input
                                    id="verify-method"
                                    type="text"
                                    value={verifyForm.data.method}
                                    onChange={(e) => verifyForm.setData('method', e.target.value)}
                                    placeholder="Ex.: Conferência de RG/CPF por videochamada ou e-mail cadastrado"
                                    className="mt-1 w-full rounded-lg border border-amber-300 bg-white px-3 py-2 text-sm"
                                    required
                                />
                            </div>
                            <button
                                type="submit"
                                disabled={verifyForm.processing}
                                className="rounded-lg bg-amber-900 px-4 py-2 text-sm font-medium text-white hover:bg-amber-800"
                            >
                                Confirmar identidade
                            </button>
                        </form>
                    </section>
                )}

                {isExportType && request.status !== 'identidade_pendente' && (
                    <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                        <h2 className="text-base font-semibold text-slate-900">Pacote de exportação (JSON + resumo)</h2>
                        <p className="mt-1 text-sm text-slate-600">
                            Armazenado criptografado no Cofre com validade de 7 dias. Processos em segredo de justiça,
                            credenciais e notas privilegiadas são excluídos automaticamente.
                        </p>
                        <div className="mt-4 flex flex-wrap items-center gap-3">
                            {request.export_status && (
                                <span className="rounded-md bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-800">
                                    {lgpdText.exportStatuses[request.export_status] ?? request.export_status}
                                </span>
                            )}
                            <form onSubmit={submitExport}>
                                <button
                                    type="submit"
                                    disabled={exportForm.processing}
                                    className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                                >
                                    {request.export_status === 'ready' ? 'Gerar novo pacote' : 'Gerar pacote ZIP'}
                                </button>
                            </form>
                            {request.export_status === 'ready' && (
                                <a
                                    href={`/adm/lgpd/${request.id}/exportar/download`}
                                    className="rounded-lg border border-slate-300 bg-white px-4 py-2 text-sm font-medium text-slate-800 hover:bg-slate-50"
                                >
                                    Baixar pacote (ZIP)
                                </a>
                            )}
                        </div>
                    </section>
                )}

                {isDeletionType && request.status !== 'identidade_pendente' && (
                    <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm space-y-4">
                        <h2 className="text-base font-semibold text-slate-900">Matriz de decisão de eliminação</h2>

                        {deletion_preview && (
                            <table className="min-w-full divide-y divide-slate-200 text-sm">
                                <thead className="bg-slate-50 text-left text-xs font-semibold uppercase text-slate-600">
                                    <tr>
                                        <th className="px-3 py-2">Categoria</th>
                                        <th className="px-3 py-2">Ação</th>
                                        <th className="px-3 py-2">Base legal / Prazo</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-slate-200">
                                    {deletion_preview.categories.map((cat) => (
                                        <tr key={cat.category}>
                                            <td className="px-3 py-2 font-medium text-slate-900">
                                                {cat.label} ({cat.count})
                                            </td>
                                            <td className="px-3 py-2 text-slate-700">{cat.action_label}</td>
                                            <td className="px-3 py-2 text-slate-600">
                                                {cat.legal_basis ?? 'Sem retenção legal obrigatória'}
                                                {cat.retained_until ? ` — até ${formatDateBr(cat.retained_until)}` : ''}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        )}

                        {!request.can_decide_deletion ? (
                            <p className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900">
                                Segregação de funções: outro membro com permissão lgpd.gerir deve decidir esta
                                eliminação.
                            </p>
                        ) : (
                            <form onSubmit={submitDeletion} className="space-y-3 pt-2">
                                <div className="grid gap-3 sm:grid-cols-2">
                                    <div>
                                        <label
                                            htmlFor="del-status"
                                            className="block text-xs font-medium text-slate-700"
                                        >
                                            Decisão
                                        </label>
                                        <select
                                            id="del-status"
                                            value={deletionForm.data.status}
                                            onChange={(e) => deletionForm.setData('status', e.target.value)}
                                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                        >
                                            <option value="atendida">Executar eliminação / anonimização</option>
                                            <option value="negada_parcial">Anonimização parcial com retenção</option>
                                            <option value="negada">Recusar integralmente</option>
                                        </select>
                                    </div>
                                    <div>
                                        <label
                                            htmlFor="del-reason"
                                            className="block text-xs font-medium text-slate-700"
                                        >
                                            Motivo legal (obrigatório em retenção/recusa)
                                        </label>
                                        <input
                                            id="del-reason"
                                            type="text"
                                            value={deletionForm.data.reason}
                                            onChange={(e) => deletionForm.setData('reason', e.target.value)}
                                            placeholder="Ex.: Processo em andamento (art. 7º, VI, e art. 16, I, LGPD)"
                                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                        />
                                    </div>
                                </div>
                                <button
                                    type="submit"
                                    disabled={deletionForm.processing}
                                    className="rounded-lg bg-red-700 px-4 py-2 text-sm font-medium text-white hover:bg-red-800"
                                >
                                    Executar decisão de eliminação
                                </button>
                            </form>
                        )}
                    </section>
                )}

                {request.request_type === 'correcao' && request.status !== 'identidade_pendente' && (
                    <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                        <h2 className="text-base font-semibold text-slate-900">Aplicar correção cadastral</h2>
                        <form onSubmit={submitCorrection} className="mt-3 grid gap-3 sm:grid-cols-3">
                            <input
                                type="text"
                                value={correctionForm.data.name}
                                onChange={(e) => correctionForm.setData('name', e.target.value)}
                                placeholder="Nome"
                                className="rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                            <input
                                type="email"
                                value={correctionForm.data.email}
                                onChange={(e) => correctionForm.setData('email', e.target.value)}
                                placeholder="E-mail"
                                className="rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                            <input
                                type="text"
                                value={correctionForm.data.phone}
                                onChange={(e) => correctionForm.setData('phone', e.target.value)}
                                placeholder="Telefone"
                                className="rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                            <div className="sm:col-span-3 flex justify-end">
                                <button
                                    type="submit"
                                    disabled={correctionForm.processing}
                                    className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                                >
                                    Salvar correção e gerar tarefa
                                </button>
                            </div>
                        </form>
                    </section>
                )}

                {request.request_type === 'revogacao_consentimento' && request.status !== 'identidade_pendente' && (
                    <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                        <h2 className="text-base font-semibold text-slate-900">
                            Revogação multicanal de consentimento
                        </h2>
                        <form onSubmit={submitRevoke} className="mt-3">
                            <button
                                type="submit"
                                disabled={revokeForm.processing}
                                className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                            >
                                Revogar consentimentos ativos em todos os canais
                            </button>
                        </form>
                    </section>
                )}

                {request.status !== 'identidade_pendente' && (
                    <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                        <h2 className="text-base font-semibold text-slate-900">Resposta ao titular</h2>
                        <p className="mt-1 text-xs text-slate-500">
                            {request.channel === 'client_portal'
                                ? 'Será exibida diretamente na caixa do Portal do Cliente.'
                                : 'Registre a resposta final para envio manual ao titular.'}
                        </p>
                        <form onSubmit={submitResponse} className="mt-3 space-y-3">
                            <textarea
                                rows={4}
                                value={responseForm.data.response_text}
                                onChange={(e) => responseForm.setData('response_text', e.target.value)}
                                className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                required
                            />
                            <button
                                type="submit"
                                disabled={responseForm.processing}
                                className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                            >
                                Registrar e enviar resposta
                            </button>
                        </form>
                    </section>
                )}

                <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                    <h2 className="text-base font-semibold text-slate-900">Histórico imutável</h2>
                    <ul className="mt-3 divide-y divide-slate-200 text-sm">
                        {events.map((ev) => (
                            <li key={ev.id} className="py-2.5 flex flex-wrap items-center justify-between gap-2">
                                <div>
                                    <span className="font-medium text-slate-900">{ev.event_type}</span>
                                    {ev.from_status && ev.to_status && (
                                        <span className="ml-2 text-slate-600">
                                            ({ev.from_status} → {ev.to_status})
                                        </span>
                                    )}
                                    {ev.summary && <p className="text-xs text-slate-600">{ev.summary}</p>}
                                </div>
                                <span className="text-xs text-slate-500">
                                    {new Date(ev.created_at * 1000).toLocaleString('pt-BR')}
                                </span>
                            </li>
                        ))}
                    </ul>
                </section>
            </div>
        </ErpLayout>
    );
}
