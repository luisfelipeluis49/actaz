import { Form, Link } from '@inertiajs/react';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface Props {
    firm: { name: string };
}

export default function PortalCode({ firm }: Props) {
    return (
        <PortalLayout title={portalStrings.code.title} firmName={firm.name}>
            <div className="mx-auto max-w-md rounded-xl border border-slate-200 bg-white p-6 shadow-sm">
                <h1 className="text-xl font-semibold text-slate-900">{portalStrings.code.title}</h1>
                <p className="mt-2 text-sm text-slate-600">{portalStrings.code.subtitle}</p>

                <Form action="/portal/codigo" method="post" className="mt-6 space-y-4">
                    {({ errors, processing }) => (
                        <>
                            <div>
                                <label htmlFor="portal-code-email" className="block text-sm font-medium text-slate-800">
                                    {portalStrings.code.emailLabel}
                                </label>
                                <input
                                    id="portal-code-email"
                                    name="email"
                                    type="email"
                                    required
                                    autoComplete="email"
                                    className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-2 text-sm text-slate-900 focus:border-slate-900 focus:outline-none focus:ring-1 focus:ring-slate-900"
                                />
                                {errors.email && (
                                    <p className="mt-1 text-sm text-red-700" role="alert">
                                        {errors.email}
                                    </p>
                                )}
                            </div>

                            <div>
                                <label htmlFor="portal-otp-code" className="block text-sm font-medium text-slate-800">
                                    {portalStrings.code.codeLabel}
                                </label>
                                <input
                                    id="portal-otp-code"
                                    name="code"
                                    type="text"
                                    inputMode="numeric"
                                    required
                                    maxLength={12}
                                    placeholder={portalStrings.code.codePlaceholder}
                                    className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-2 text-sm tracking-widest text-slate-900 focus:border-slate-900 focus:outline-none focus:ring-1 focus:ring-slate-900"
                                />
                                {errors.code && (
                                    <p className="mt-1 text-sm text-red-700" role="alert">
                                        {errors.code}
                                    </p>
                                )}
                            </div>

                            <button
                                type="submit"
                                disabled={processing}
                                className="w-full rounded-md bg-slate-900 px-4 py-2.5 text-sm font-semibold text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 disabled:opacity-60"
                            >
                                {processing ? portalStrings.code.submitting : portalStrings.code.submit}
                            </button>
                        </>
                    )}
                </Form>

                <div className="mt-6 border-t border-slate-200 pt-4 text-center text-sm">
                    <Link
                        href="/portal/entrar"
                        className="font-medium text-slate-800 underline hover:text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                    >
                        {portalStrings.code.backToLogin}
                    </Link>
                </div>
            </div>
        </PortalLayout>
    );
}
