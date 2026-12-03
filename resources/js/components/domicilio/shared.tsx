import { Link, usePage } from '@inertiajs/react';

import { formatIsoDateBR } from '../../i18n/cases';

/** One Domicílio communication as listed (metadata only: no content, no links). */
export interface CommunicationRow {
    id: number;
    client_id: number;
    client_name: string;
    legal_case_id: number | null;
    case_title: string | null;
    case_number: string;
    communication_type: string;
    type_label: string;
    court_name: string | null;
    court_unit: string | null;
    sent_on: string;
    ciencia_due_on: string | null;
    portal_status: string;
    outcome: string;
    alert_kind: string | null;
    suggested_task_due_on: string | null;
    task_id: number | null;
    deadline_id: number | null;
    fatal_deadline: string | null;
    opened_at: string | null;
}

export const PORTAL_STATUS: Record<string, string> = {
    EM_CURSO: 'Aguardando ciência',
    INTEIRO_TEOR_OBTIDO: 'Teor obtido',
    CIENTE: 'Ciência registrada',
    CIENCIA_AUTOMATICA: 'Ciência automática (tácita)',
    CANCELADA: 'Cancelada pelo tribunal',
};

export const OUTCOME: Record<string, string> = {
    pending: 'Em acompanhamento',
    deadline_created: 'Prazo criado',
    citation_not_confirmed: 'Citação não confirmada',
    cancelled: 'Cancelada',
    deadline_failed: 'Prazo não calculado',
};

export const ALERT: Record<string, string> = {
    citation_not_confirmed:
        'Citação não confirmada em 3 dias úteis: risco de multa de até 5% do valor da causa (art. 246, § 1º-C, CPC). Documente a justa causa.',
    needs_case: 'Ciência ocorrida, mas a comunicação não está vinculada a um processo: vincule para criar o prazo.',
    deadline_failed: 'Ciência ocorrida, mas o prazo não pôde ser calculado: crie-o manualmente.',
};

export const NATURE: Record<string, string> = {
    private: 'Direito privado',
    public: 'Direito público',
};

export function label(map: Record<string, string>, value: string | null | undefined): string {
    if (!value) {
        return '—';
    }
    return map[value] ?? value;
}

export function Toast() {
    const { status } = usePage<{ status?: string }>().props;
    if (typeof status !== 'string' || status === '') {
        return null;
    }
    return (
        <div
            role="status"
            className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
        >
            {status}
        </div>
    );
}

/** Communications table: the caption names it for screen readers. */
export function CommunicationsTable({
    rows,
    caption,
    showClient,
}: {
    rows: CommunicationRow[];
    caption: string;
    showClient: boolean;
}) {
    if (rows.length === 0) {
        return <p className="text-sm text-slate-600">Nenhuma comunicação.</p>;
    }
    return (
        <div className="overflow-x-auto">
            <table className="min-w-full divide-y divide-slate-200 text-sm">
                <caption className="sr-only">{caption}</caption>
                <thead>
                    <tr className="text-left text-xs uppercase tracking-wide text-slate-500">
                        <th scope="col" className="px-2 py-2">
                            Enviada em
                        </th>
                        <th scope="col" className="px-2 py-2">
                            Tipo
                        </th>
                        {showClient && (
                            <th scope="col" className="px-2 py-2">
                                Empresa
                            </th>
                        )}
                        <th scope="col" className="px-2 py-2">
                            Processo
                        </th>
                        <th scope="col" className="px-2 py-2">
                            Situação no Domicílio
                        </th>
                        <th scope="col" className="px-2 py-2">
                            Acompanhamento
                        </th>
                        <th scope="col" className="px-2 py-2">
                            Prazo fatal
                        </th>
                    </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                    {rows.map((row) => (
                        <tr key={row.id} className={row.alert_kind ? 'bg-red-50' : undefined}>
                            <td className="px-2 py-2 whitespace-nowrap">{formatIsoDateBR(row.sent_on)}</td>
                            <td className="px-2 py-2">
                                <Link
                                    href={`/erp/juridico/domicilio/comunicacoes/${row.id}`}
                                    className="font-medium text-indigo-700 underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                >
                                    {row.type_label}
                                </Link>
                            </td>
                            {showClient && <td className="px-2 py-2">{row.client_name}</td>}
                            <td className="px-2 py-2">
                                <span className="block">{row.case_number}</span>
                                {row.case_title && (
                                    <span className="block text-xs text-slate-500">{row.case_title}</span>
                                )}
                            </td>
                            <td className="px-2 py-2">{label(PORTAL_STATUS, row.portal_status)}</td>
                            <td className="px-2 py-2">
                                {label(OUTCOME, row.outcome)}
                                {row.alert_kind && (
                                    <span className="mt-1 block text-xs font-medium text-red-700">
                                        Alerta: {label(ALERT, row.alert_kind)}
                                    </span>
                                )}
                            </td>
                            <td className="px-2 py-2 whitespace-nowrap">
                                {row.fatal_deadline ? formatIsoDateBR(row.fatal_deadline) : '—'}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
