import { Head, router } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { securityText } from '../../../i18n/security';

interface BreakGlassRow {
    id: number;
    legal_case_id: number;
    requester_name: string;
    justification: string;
    status: string;
    decided_by_name: string | null;
    expires_at: string | null;
    is_expired: boolean;
    revision: number;
    created_at: string;
    can_decide: boolean;
}

interface ConfidentialAccessRow {
    id: number;
    resource_type: string;
    resource_id: number;
    legal_case_id: number | null;
    user_name: string | null;
    action: string;
    purpose: string | null;
    accessed_at: string;
}

interface Props {
    requests: BreakGlassRow[];
    access_logs: ConfidentialAccessRow[];
    can_view_logs: boolean;
}

export default function BreakGlass({ requests, access_logs, can_view_logs }: Props) {
    function decide(id: number, revision: number, action: 'aprovar' | 'recusar') {
        router.post(`/adm/acesso-emergencial/${id}/${action}`, { expected_revision: revision });
    }

    function revoke(id: number, revision: number) {
        router.post(`/adm/acesso-emergencial/${id}/revogar`, { expected_revision: revision });
    }

    return (
        <ErpLayout title={securityText.breakGlassTitle}>
            <Head title={securityText.breakGlassTitle} />
            <div className="space-y-6">
                <section className="rounded-xl border border-slate-200 bg-white p-6">
                    <h2 className="text-lg font-semibold text-slate-900">Solicitações de acesso emergencial</h2>
                    <p className="mt-1 text-sm text-slate-600">
                        Disponível apenas para processos confidenciais (nunca para segredo de justiça). Expiração padrão
                        em 24 horas.
                    </p>
                    <div className="mt-4 overflow-x-auto">
                        <table className="w-full text-left text-sm">
                            <thead>
                                <tr className="border-b border-slate-200 text-slate-600">
                                    <th className="py-2 pr-4">Processo</th>
                                    <th className="py-2 pr-4">Solicitante</th>
                                    <th className="py-2 pr-4">Justificativa</th>
                                    <th className="py-2 pr-4">Status</th>
                                    <th className="py-2">Ações</th>
                                </tr>
                            </thead>
                            <tbody>
                                {requests.map((r) => (
                                    <tr key={r.id} className="border-b border-slate-100">
                                        <td className="py-2 pr-4">#{r.legal_case_id}</td>
                                        <td className="py-2 pr-4">{r.requester_name}</td>
                                        <td className="py-2 pr-4">{r.justification}</td>
                                        <td className="py-2 pr-4">{r.status}</td>
                                        <td className="space-x-2 py-2">
                                            {r.status === 'pending' && r.can_decide && (
                                                <>
                                                    <button
                                                        type="button"
                                                        onClick={() => decide(r.id, r.revision, 'aprovar')}
                                                        className="rounded bg-emerald-700 px-2.5 py-1 text-xs font-medium text-white"
                                                    >
                                                        Aprovar (24h)
                                                    </button>
                                                    <button
                                                        type="button"
                                                        onClick={() => decide(r.id, r.revision, 'recusar')}
                                                        className="rounded bg-red-700 px-2.5 py-1 text-xs font-medium text-white"
                                                    >
                                                        Recusar
                                                    </button>
                                                </>
                                            )}
                                            {r.status === 'approved' && !r.is_expired && r.can_decide && (
                                                <button
                                                    type="button"
                                                    onClick={() => revoke(r.id, r.revision)}
                                                    className="rounded border border-slate-300 px-2.5 py-1 text-xs font-medium text-slate-700"
                                                >
                                                    Revogar
                                                </button>
                                            )}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>

                {can_view_logs && (
                    <section className="rounded-xl border border-slate-200 bg-white p-6">
                        <h2 className="text-lg font-semibold text-slate-900">
                            Registro de acessos a itens confidenciais
                        </h2>
                        <div className="mt-4 overflow-x-auto">
                            <table className="w-full text-left text-sm">
                                <thead>
                                    <tr className="border-b border-slate-200 text-slate-600">
                                        <th className="py-2 pr-4">Usuário</th>
                                        <th className="py-2 pr-4">Recurso</th>
                                        <th className="py-2 pr-4">Ação</th>
                                        <th className="py-2">Data/Hora</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {access_logs.map((l) => (
                                        <tr key={l.id} className="border-b border-slate-100">
                                            <td className="py-2 pr-4">{l.user_name ?? 'Usuário removido'}</td>
                                            <td className="py-2 pr-4">
                                                {l.resource_type} #{l.resource_id}
                                            </td>
                                            <td className="py-2 pr-4">{l.action}</td>
                                            <td className="py-2">{l.accessed_at}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    </section>
                )}
            </div>
        </ErpLayout>
    );
}
