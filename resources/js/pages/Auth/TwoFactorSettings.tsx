import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { securityText } from '../../i18n/security';

interface Props {
    enabled: boolean;
    pending_secret: string | null;
    pending_uri: string | null;
    recovery_codes: string[] | null;
}

export default function TwoFactorSettings({ enabled, pending_secret, pending_uri, recovery_codes }: Props) {
    const startForm = useForm({ current_password: '' });
    const confirmForm = useForm({ code: '' });
    const disableForm = useForm({ current_password: '' });
    const passwordForm = useForm({ current_password: '', new_password: '' });

    function onStart(e: FormEvent) {
        e.preventDefault();
        startForm.post('/seguranca/2fa/iniciar');
    }

    function onConfirm(e: FormEvent) {
        e.preventDefault();
        confirmForm.post('/seguranca/2fa/confirmar');
    }

    function onDisable(e: FormEvent) {
        e.preventDefault();
        disableForm.delete('/seguranca/2fa');
    }

    function onChangePassword(e: FormEvent) {
        e.preventDefault();
        passwordForm.post('/seguranca/senha');
    }

    return (
        <div className="mx-auto max-w-3xl space-y-6 px-4 py-8">
            <Head title={securityText.twoFactorTitle} />
            <div className="flex items-center justify-between">
                <h1 className="text-2xl font-semibold text-slate-900">{securityText.twoFactorTitle}</h1>
                <Link href="/erp" className="text-sm font-medium text-slate-700 hover:underline">
                    Voltar ao ERP
                </Link>
            </div>

            <section className="rounded-xl border border-slate-200 bg-white p-6">
                <h2 className="text-lg font-medium text-slate-900">Status: {enabled ? 'Ativo' : 'Desativado'}</h2>

                {!enabled && !pending_secret && (
                    <form onSubmit={onStart} className="mt-4 space-y-3">
                        <label className="block text-sm font-medium text-slate-700">
                            Confirme sua senha atual para iniciar o 2FA
                            <input
                                type="password"
                                value={startForm.data.current_password}
                                onChange={(e) => startForm.setData('current_password', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        {startForm.errors.current_password && (
                            <p className="text-xs text-red-600">{startForm.errors.current_password}</p>
                        )}
                        <button
                            type="submit"
                            disabled={startForm.processing}
                            className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white"
                        >
                            Gerar chave 2FA
                        </button>
                    </form>
                )}

                {!enabled && pending_secret && (
                    <div className="mt-4 space-y-4">
                        <div className="rounded-lg bg-slate-50 p-4 text-sm">
                            <p className="font-medium text-slate-900">Chave secreta (Base32):</p>
                            <code className="mt-1 block break-all font-mono text-xs text-slate-800">
                                {pending_secret}
                            </code>
                            {pending_uri && <p className="mt-2 break-all text-xs text-slate-600">URI: {pending_uri}</p>}
                        </div>

                        {recovery_codes && recovery_codes.length > 0 && (
                            <div className="rounded-lg border border-amber-200 bg-amber-50 p-4 text-sm">
                                <p className="font-medium text-amber-900">
                                    Guarde seus códigos de recuperação (uso único):
                                </p>
                                <ul className="mt-2 grid grid-cols-2 gap-1 font-mono text-xs text-amber-950">
                                    {recovery_codes.map((c) => (
                                        <li key={c}>{c}</li>
                                    ))}
                                </ul>
                            </div>
                        )}

                        <form onSubmit={onConfirm} className="space-y-3">
                            <label className="block text-sm font-medium text-slate-700">
                                Código do aplicativo autenticador
                                <input
                                    type="text"
                                    value={confirmForm.data.code}
                                    onChange={(e) => confirmForm.setData('code', e.target.value)}
                                    className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                    placeholder="000000"
                                />
                            </label>
                            {confirmForm.errors.code && (
                                <p className="text-xs text-red-600">{confirmForm.errors.code}</p>
                            )}
                            <button
                                type="submit"
                                disabled={confirmForm.processing}
                                className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white"
                            >
                                Confirmar e ativar 2FA
                            </button>
                        </form>
                    </div>
                )}

                {enabled && (
                    <form onSubmit={onDisable} className="mt-4 space-y-3">
                        <label className="block text-sm font-medium text-slate-700">
                            Senha atual para desativar o 2FA
                            <input
                                type="password"
                                value={disableForm.data.current_password}
                                onChange={(e) => disableForm.setData('current_password', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </label>
                        {disableForm.errors.current_password && (
                            <p className="text-xs text-red-600">{disableForm.errors.current_password}</p>
                        )}
                        <button
                            type="submit"
                            disabled={disableForm.processing}
                            className="rounded-lg border border-red-300 bg-red-50 px-4 py-2 text-sm font-medium text-red-700"
                        >
                            Desativar 2FA
                        </button>
                    </form>
                )}
            </section>

            <section className="rounded-xl border border-slate-200 bg-white p-6">
                <h2 className="text-lg font-medium text-slate-900">Alterar senha</h2>
                <form onSubmit={onChangePassword} className="mt-4 space-y-3">
                    <label className="block text-sm font-medium text-slate-700">
                        Senha atual
                        <input
                            type="password"
                            value={passwordForm.data.current_password}
                            onChange={(e) => passwordForm.setData('current_password', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        />
                    </label>
                    {passwordForm.errors.current_password && (
                        <p className="text-xs text-red-600">{passwordForm.errors.current_password}</p>
                    )}
                    <label className="block text-sm font-medium text-slate-700">
                        Nova senha
                        <input
                            type="password"
                            value={passwordForm.data.new_password}
                            onChange={(e) => passwordForm.setData('new_password', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        />
                    </label>
                    {passwordForm.errors.new_password && (
                        <p className="text-xs text-red-600">{passwordForm.errors.new_password}</p>
                    )}
                    <button
                        type="submit"
                        disabled={passwordForm.processing}
                        className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white"
                    >
                        Atualizar senha
                    </button>
                </form>
            </section>
        </div>
    );
}
