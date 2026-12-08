import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { securityText } from '../../../i18n/security';

interface Policy {
    default_case_confidentiality_level: 'normal' | 'confidencial';
    default_vault_confidentiality_level: 'normal' | 'confidencial';
    idle_timeout_minutes: number | null;
    max_session_age_hours: number | null;
    require_2fa_for_admins: boolean;
    min_password_length: number;
    require_password_complexity: boolean;
    anpd_notification_deadline_text: string;
    backups_note: string | null;
    revision: number;
}

export default function SecurityPolicy({ policy }: { policy: Policy }) {
    const form = useForm({
        expected_revision: policy.revision,
        default_case_confidentiality_level: policy.default_case_confidentiality_level,
        default_vault_confidentiality_level: policy.default_vault_confidentiality_level,
        idle_timeout_minutes: policy.idle_timeout_minutes ?? '',
        max_session_age_hours: policy.max_session_age_hours ?? '',
        require_2fa_for_admins: policy.require_2fa_for_admins,
        min_password_length: policy.min_password_length,
        require_password_complexity: policy.require_password_complexity,
        anpd_notification_deadline_text: policy.anpd_notification_deadline_text,
        backups_note: policy.backups_note ?? '',
    });

    function submit(e: FormEvent) {
        e.preventDefault();
        form.transform((data) => ({
            ...data,
            idle_timeout_minutes: data.idle_timeout_minutes === '' ? null : Number(data.idle_timeout_minutes),
            max_session_age_hours: data.max_session_age_hours === '' ? null : Number(data.max_session_age_hours),
            min_password_length: Number(data.min_password_length),
        }));
        form.patch('/adm/seguranca');
    }

    return (
        <ErpLayout title={securityText.securityPolicyTitle}>
            <Head title={securityText.securityPolicyTitle} />
            <form onSubmit={submit} className="max-w-2xl space-y-4 rounded-xl border border-slate-200 bg-white p-6">
                <h2 className="text-lg font-semibold text-slate-900">Política de segurança e sigilo do escritório</h2>

                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <label className="block text-sm font-medium text-slate-700">
                        Nível padrão de novos processos
                        <select
                            value={form.data.default_case_confidentiality_level}
                            onChange={(e) =>
                                form.setData(
                                    'default_case_confidentiality_level',
                                    e.target.value as 'normal' | 'confidencial',
                                )
                            }
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        >
                            <option value="confidencial">Confidencial</option>
                            <option value="normal">Normal</option>
                        </select>
                    </label>

                    <label className="block text-sm font-medium text-slate-700">
                        Nível padrão de documentos do Cofre
                        <select
                            value={form.data.default_vault_confidentiality_level}
                            onChange={(e) =>
                                form.setData(
                                    'default_vault_confidentiality_level',
                                    e.target.value as 'normal' | 'confidencial',
                                )
                            }
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        >
                            <option value="normal">Normal</option>
                            <option value="confidencial">Confidencial</option>
                        </select>
                    </label>
                </div>

                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <label className="block text-sm font-medium text-slate-700">
                        Timeout de inatividade (minutos)
                        <input
                            type="number"
                            min={5}
                            max={1440}
                            value={form.data.idle_timeout_minutes}
                            onChange={(e) => form.setData('idle_timeout_minutes', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            placeholder="Opcional"
                        />
                    </label>

                    <label className="block text-sm font-medium text-slate-700">
                        Duração máxima da sessão (horas)
                        <input
                            type="number"
                            min={1}
                            max={720}
                            value={form.data.max_session_age_hours}
                            onChange={(e) => form.setData('max_session_age_hours', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            placeholder="Opcional"
                        />
                    </label>
                </div>

                <label className="flex items-center gap-2 text-sm text-slate-700">
                    <input
                        type="checkbox"
                        checked={form.data.require_2fa_for_admins}
                        onChange={(e) => form.setData('require_2fa_for_admins', e.target.checked)}
                    />
                    Exigir autenticação em duas etapas (2FA) para administradores
                </label>

                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <label className="block text-sm font-medium text-slate-700">
                        Tamanho mínimo da senha
                        <input
                            type="number"
                            min={8}
                            max={128}
                            value={form.data.min_password_length}
                            onChange={(e) => form.setData('min_password_length', Number(e.target.value))}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        />
                    </label>

                    <label className="flex items-center gap-2 pt-6 text-sm text-slate-700">
                        <input
                            type="checkbox"
                            checked={form.data.require_password_complexity}
                            onChange={(e) => form.setData('require_password_complexity', e.target.checked)}
                        />
                        Exigir maiúsculas, minúsculas e número
                    </label>
                </div>

                <label className="block text-sm font-medium text-slate-700">
                    Texto do prazo referencial da ANPD (Art. 48 LGPD)
                    <input
                        type="text"
                        value={form.data.anpd_notification_deadline_text}
                        onChange={(e) => form.setData('anpd_notification_deadline_text', e.target.value)}
                        className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                    />
                </label>

                <label className="block text-sm font-medium text-slate-700">
                    Observações sobre rotina de backups
                    <textarea
                        rows={3}
                        value={form.data.backups_note}
                        onChange={(e) => form.setData('backups_note', e.target.value)}
                        className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                    />
                </label>

                <button
                    type="submit"
                    disabled={form.processing}
                    className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white"
                >
                    Salvar política
                </button>
            </form>
        </ErpLayout>
    );
}
