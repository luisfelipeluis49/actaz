import { Form, Head } from '@inertiajs/react';
import { ptBR } from '../../i18n/pt-BR';

export default function Login() {
    return (
        <div className="min-h-screen bg-slate-100 flex items-center justify-center p-6">
            <Head title={`${ptBR.auth.title} — ${ptBR.appName}`}>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
            <div className="w-full max-w-md bg-white rounded-xl shadow-sm border border-slate-200 p-8">
                <h1 className="text-2xl font-semibold text-slate-900">{ptBR.auth.title}</h1>
                <p className="text-sm text-slate-600 mt-1 mb-6">{ptBR.auth.subtitle}</p>

                <Form action="/login" method="post" className="space-y-4">
                    {({ errors, processing }) => (
                        <>
                            <div>
                                <label htmlFor="email" className="block text-sm font-medium text-slate-700 mb-1">
                                    {ptBR.auth.email}
                                </label>
                                <input
                                    id="email"
                                    name="email"
                                    type="email"
                                    required
                                    autoComplete="email"
                                    className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-slate-900"
                                />
                                {errors.email && <p className="text-xs text-red-600 mt-1">{errors.email}</p>}
                            </div>

                            <div>
                                <label htmlFor="password" className="block text-sm font-medium text-slate-700 mb-1">
                                    {ptBR.auth.password}
                                </label>
                                <input
                                    id="password"
                                    name="password"
                                    type="password"
                                    required
                                    autoComplete="current-password"
                                    className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-slate-900"
                                />
                                {errors.password && <p className="text-xs text-red-600 mt-1">{errors.password}</p>}
                            </div>

                            <label className="flex items-center gap-2 text-sm text-slate-700">
                                <input
                                    type="checkbox"
                                    name="remember"
                                    value="true"
                                    className="rounded border-slate-300"
                                />
                                {ptBR.auth.remember}
                            </label>

                            <button
                                type="submit"
                                disabled={processing}
                                className="w-full rounded-lg bg-slate-900 text-white py-2.5 text-sm font-medium hover:bg-slate-800 disabled:opacity-50"
                            >
                                {ptBR.auth.submit}
                            </button>
                        </>
                    )}
                </Form>
            </div>
        </div>
    );
}
