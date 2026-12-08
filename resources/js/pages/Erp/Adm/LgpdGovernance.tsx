import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { securityText } from '../../../i18n/security';

interface Governance {
    dpo_name: string | null;
    dpo_email: string | null;
    dpo_phone: string | null;
    ripd_vault_document_id: number | null;
    ripd_document_title: string | null;
    ripd_version: string | null;
    ripd_date: string | null;
    last_reviewed_on: string | null;
    needs_review: boolean;
    notes: string | null;
    revision: number;
}

export default function LgpdGovernance({ governance }: { governance: Governance }) {
    const form = useForm({
        expected_revision: governance.revision,
        dpo_name: governance.dpo_name ?? '',
        dpo_email: governance.dpo_email ?? '',
        dpo_phone: governance.dpo_phone ?? '',
        ripd_vault_document_id: governance.ripd_vault_document_id,
        ripd_version: governance.ripd_version ?? '',
        ripd_date: governance.ripd_date ?? '',
        last_reviewed_on: governance.last_reviewed_on ?? '',
        notes: governance.notes ?? '',
    });

    function submit(e: FormEvent) {
        e.preventDefault();
        form.transform((d) => ({
            ...d,
            ripd_date: d.ripd_date === '' ? null : d.ripd_date,
            last_reviewed_on: d.last_reviewed_on === '' ? null : d.last_reviewed_on,
        }));
        form.patch('/adm/lgpd/governanca');
    }

    return (
        <ErpLayout title={securityText.governanceTitle}>
            <Head title={securityText.governanceTitle} />
            <div className="max-w-2xl space-y-6">
                {governance.needs_review && (
                    <div className="rounded-lg border border-amber-200 bg-amber-50 p-4 text-sm text-amber-900">
                        Lembrete: a revisão de governança LGPD / RIPD está pendente ou tem mais de 12 meses.
                    </div>
                )}

                <form onSubmit={submit} className="space-y-4 rounded-xl border border-slate-200 bg-white p-6">
                    <h2 className="text-lg font-semibold text-slate-900">Encarregado (DPO) e RIPD</h2>
                    <p className="text-xs text-slate-600">
                        Os dados do Encarregado (DPO) são exibidos na página pública de Privacidade (/privacidade). O
                        registro de atividades de tratamento (ROPA) está documentado em docs/domain/ropa.md.
                    </p>

                    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                        <label className="block text-sm font-medium text-slate-700">
                            Nome do Encarregado (DPO)
                            <input
                                type="text"
                                value={form.data.dpo_name}
                                onChange={(e) => form.setData('dpo_name', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            E-mail do DPO
                            <input
                                type="email"
                                value={form.data.dpo_email}
                                onChange={(e) => form.setData('dpo_email', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Telefone do DPO
                            <input
                                type="text"
                                value={form.data.dpo_phone}
                                onChange={(e) => form.setData('dpo_phone', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Versão do RIPD
                            <input
                                type="text"
                                value={form.data.ripd_version}
                                onChange={(e) => form.setData('ripd_version', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Data do RIPD
                            <input
                                type="date"
                                value={form.data.ripd_date}
                                onChange={(e) => form.setData('ripd_date', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        <label className="block text-sm font-medium text-slate-700">
                            Data da última revisão
                            <input
                                type="date"
                                value={form.data.last_reviewed_on}
                                onChange={(e) => form.setData('last_reviewed_on', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                    </div>

                    {governance.ripd_document_title && (
                        <p className="text-xs text-slate-700">
                            Documento RIPD no Cofre: <strong>{governance.ripd_document_title}</strong>
                        </p>
                    )}

                    <label className="block text-sm font-medium text-slate-700">
                        Observações internas
                        <textarea
                            rows={3}
                            value={form.data.notes}
                            onChange={(e) => form.setData('notes', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        />
                    </label>

                    <button
                        type="submit"
                        disabled={form.processing}
                        className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white"
                    >
                        Salvar governança
                    </button>
                </form>
            </div>
        </ErpLayout>
    );
}
