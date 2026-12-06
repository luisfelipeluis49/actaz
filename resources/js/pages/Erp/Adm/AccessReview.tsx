import { Form, Head, Link, usePage } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';

interface AccessReviewMemberRow {
    membership_id: number;
    user_id: number;
    name: string;
    email: string;
    status: string;
    profile_name: string;
    profile_label: string;
    permissions: string[];
    last_accessed_at: string | null;
    is_dormant: boolean;
    is_over_privileged: boolean;
    over_privileged_reasons: string[];
    sod_conflicts: string[];
}

interface AccessReviewHistoryRow {
    id: number;
    reviewed_by_name: string;
    reviewed_at: string;
    member_count: number;
    dormant_count: number;
    over_privileged_count: number;
    notes: string | null;
}

interface Props {
    firm: { id: number; name: string };
    report: {
        members: AccessReviewMemberRow[];
        dormant_count: number;
        over_privileged_count: number;
        dormant_days_threshold: number;
    };
    reviews: AccessReviewHistoryRow[];
}

function formatDatePtBr(iso: string | null): string {
    if (!iso) return 'Nunca';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString('pt-BR', { timeZone: 'America/Sao_Paulo' });
}

function statusLabel(status: string): string {
    switch (status) {
        case 'convidado':
            return 'Convidado';
        case 'ativo':
            return 'Ativo';
        case 'suspenso':
            return 'Suspenso';
        case 'removido':
            return 'Removido';
        default:
            return status;
    }
}

export default function AccessReview({ firm, report, reviews }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;

    return (
        <ErpLayout firmName={firm.name} title="Revisão de Acessos">
            <Head title="Revisão de Acessos — ActaZ" />

            <div className="mb-6 flex flex-wrap items-center justify-between gap-3">
                <Link
                    href="/adm/users"
                    className="rounded-lg border border-slate-300 px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-slate-50"
                >
                    Voltar para Equipe
                </Link>
                <a
                    href="/adm/users/revisao-acessos.csv"
                    className="rounded-lg border border-slate-800 bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                >
                    Exportar CSV
                </a>
            </div>

            {toast && (
                <div className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-900">
                    {toast}
                </div>
            )}

            <div className="mb-6 grid gap-4 sm:grid-cols-3">
                <div className="rounded-xl border border-slate-200 bg-white p-4">
                    <p className="text-xs font-semibold uppercase tracking-wider text-slate-600">Total de vínculos</p>
                    <p className="mt-1 text-2xl font-bold text-slate-900">{report.members.length}</p>
                </div>
                <div className="rounded-xl border border-amber-200 bg-amber-50 p-4">
                    <p className="text-xs font-semibold uppercase tracking-wider text-amber-900">
                        Dormentes (&ge; {report.dormant_days_threshold} dias)
                    </p>
                    <p className="mt-1 text-2xl font-bold text-amber-950">{report.dormant_count}</p>
                </div>
                <div className="rounded-xl border border-red-200 bg-red-50 p-4">
                    <p className="text-xs font-semibold uppercase tracking-wider text-red-900">
                        Privilégio elevado / Conflitos SoD
                    </p>
                    <p className="mt-1 text-2xl font-bold text-red-950">{report.over_privileged_count}</p>
                </div>
            </div>

            <div className="mb-8 overflow-x-auto rounded-xl border border-slate-200 bg-white">
                <table className="min-w-full divide-y divide-slate-200 text-sm">
                    <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                        <tr>
                            <th className="px-4 py-3">Membro</th>
                            <th className="px-4 py-3">Status</th>
                            <th className="px-4 py-3">Perfil</th>
                            <th className="px-4 py-3">Último acesso</th>
                            <th className="px-4 py-3">Alertas</th>
                            <th className="px-4 py-3">Permissões</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-200">
                        {report.members.map((m) => (
                            <tr key={m.membership_id}>
                                <td className="px-4 py-3">
                                    <div className="font-medium text-slate-900">{m.name}</div>
                                    <div className="text-xs text-slate-600">{m.email}</div>
                                </td>
                                <td className="px-4 py-3 text-slate-700">{statusLabel(m.status)}</td>
                                <td className="px-4 py-3 text-slate-800">{m.profile_label}</td>
                                <td className="px-4 py-3 text-slate-700">{formatDatePtBr(m.last_accessed_at)}</td>
                                <td className="px-4 py-3">
                                    <div className="flex flex-col gap-1">
                                        {m.is_dormant && (
                                            <span className="inline-flex w-fit rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-900">
                                                Dormente
                                            </span>
                                        )}
                                        {m.is_over_privileged && (
                                            <span className="inline-flex w-fit rounded-full bg-red-100 px-2 py-0.5 text-xs font-medium text-red-900">
                                                Privilégio elevado
                                            </span>
                                        )}
                                        {m.over_privileged_reasons.map((reason, idx) => (
                                            <span key={idx} className="text-xs text-slate-700">
                                                {reason}
                                            </span>
                                        ))}
                                    </div>
                                </td>
                                <td className="px-4 py-3 text-xs text-slate-700">
                                    {m.permissions.length > 0 ? m.permissions.join(', ') : '—'}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>

            <section className="mb-8 rounded-xl border border-slate-200 bg-white p-6">
                <h2 className="text-base font-semibold text-slate-900">Confirmar revisão de acessos</h2>
                <p className="mt-1 text-sm text-slate-600">
                    O registro de revisão é imutável (somente inclusão) e grava o responsável, a data e os totais
                    auditados.
                </p>
                <Form method="post" action="/adm/users/revisao-acessos" className="mt-4 grid gap-3 sm:max-w-xl">
                    {({ processing }) => (
                        <>
                            <div>
                                <label htmlFor="review-notes" className="block text-sm font-medium text-slate-800">
                                    Observações (opcional)
                                </label>
                                <textarea
                                    id="review-notes"
                                    name="notes"
                                    rows={2}
                                    className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                />
                            </div>
                            <div>
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                                >
                                    Confirmar revisão
                                </button>
                            </div>
                        </>
                    )}
                </Form>
            </section>

            <section className="rounded-xl border border-slate-200 bg-white p-6">
                <h2 className="mb-4 text-base font-semibold text-slate-900">Histórico de revisões confirmadas</h2>
                {reviews.length === 0 ? (
                    <p className="text-sm text-slate-600">Nenhuma revisão confirmada até o momento.</p>
                ) : (
                    <table className="min-w-full divide-y divide-slate-200 text-sm">
                        <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                            <tr>
                                <th className="px-4 py-2">Data</th>
                                <th className="px-4 py-2">Responsável</th>
                                <th className="px-4 py-2">Vínculos</th>
                                <th className="px-4 py-2">Dormentes</th>
                                <th className="px-4 py-2">Privilégio elevado</th>
                                <th className="px-4 py-2">Observações</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-slate-200">
                            {reviews.map((r) => (
                                <tr key={r.id}>
                                    <td className="px-4 py-2 text-slate-700">{formatDatePtBr(r.reviewed_at)}</td>
                                    <td className="px-4 py-2 font-medium text-slate-900">{r.reviewed_by_name}</td>
                                    <td className="px-4 py-2 text-slate-700">{r.member_count}</td>
                                    <td className="px-4 py-2 text-slate-700">{r.dormant_count}</td>
                                    <td className="px-4 py-2 text-slate-700">{r.over_privileged_count}</td>
                                    <td className="px-4 py-2 text-slate-700">{r.notes ?? '—'}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>
        </ErpLayout>
    );
}
