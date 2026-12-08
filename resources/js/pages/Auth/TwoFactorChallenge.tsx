import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { securityText } from '../../i18n/security';

export default function TwoFactorChallenge() {
    const form = useForm({
        code: '',
        recovery_code: '',
    });

    function submit(e: FormEvent) {
        e.preventDefault();
        form.post('/login/2fa');
    }

    return (
        <div className="flex min-h-screen items-center justify-center bg-slate-50 px-4">
            <Head title={securityText.twoFactorChallengeTitle} />
            <div className="w-full max-w-md rounded-xl border border-slate-200 bg-white p-6 shadow-sm">
                <h1 className="text-xl font-semibold text-slate-900">{securityText.twoFactorChallengeTitle}</h1>
                <p className="mt-1 text-sm text-slate-600">
                    Informe o código de 6 dígitos do seu aplicativo autenticador ou um código de recuperação de uso
                    único.
                </p>

                <form onSubmit={submit} className="mt-5 space-y-4">
                    <div>
                        <label htmlFor="code" className="block text-sm font-medium text-slate-700">
                            Código do autenticador (TOTP)
                        </label>
                        <input
                            id="code"
                            type="text"
                            inputMode="numeric"
                            autoComplete="one-time-code"
                            value={form.data.code}
                            onChange={(e) => form.setData('code', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            placeholder="000000"
                        />
                        {form.errors.code && <p className="mt-1 text-xs text-red-600">{form.errors.code}</p>}
                    </div>

                    <div>
                        <label htmlFor="recovery_code" className="block text-sm font-medium text-slate-700">
                            Ou código de recuperação
                        </label>
                        <input
                            id="recovery_code"
                            type="text"
                            value={form.data.recovery_code}
                            onChange={(e) => form.setData('recovery_code', e.target.value)}
                            className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            placeholder="XXXX-XXXX"
                        />
                    </div>

                    <button
                        type="submit"
                        disabled={form.processing}
                        className="w-full rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 disabled:opacity-60"
                    >
                        Verificar e entrar
                    </button>
                </form>
            </div>
        </div>
    );
}
