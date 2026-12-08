import { Form, Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { portalStrings } from '../i18n/portal';

interface Props {
    title: string;
    firmName: string;
    authenticated?: boolean;
    contactName?: string;
    children: ReactNode;
}

export default function PortalLayout({ title, firmName, authenticated = false, contactName, children }: Props) {
    const { flash } = usePage<{ flash?: { status?: string } }>().props;
    const status = typeof flash?.status === 'string' ? flash.status : null;

    return (
        <div className="min-h-screen bg-slate-50 text-slate-900">
            <Head title={`${title} — ${portalStrings.brand}`}>
                <meta name="robots" content="noindex, nofollow" />
            </Head>

            <header className="border-b border-slate-200 bg-white">
                <div className="mx-auto flex max-w-4xl flex-wrap items-center justify-between gap-4 px-4 py-4 sm:px-6">
                    <div>
                        <p className="text-xs font-semibold uppercase tracking-wide text-slate-500">{firmName}</p>
                        <Link
                            href={authenticated ? '/portal' : '/portal/entrar'}
                            className="text-lg font-semibold text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                        >
                            {portalStrings.brand}
                        </Link>
                    </div>

                    <nav aria-label="Navegação do portal" className="flex flex-wrap items-center gap-3 text-sm">
                        {authenticated && (
                            <>
                                {contactName && <span className="text-slate-600">{contactName}</span>}
                                <Link
                                    href="/portal"
                                    className="rounded-md px-2.5 py-1.5 font-medium text-slate-700 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                                >
                                    {portalStrings.nav.cases}
                                </Link>
                                <Link
                                    href="/portal/meus-dados"
                                    className="rounded-md px-2.5 py-1.5 font-medium text-slate-700 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                                >
                                    Meus dados
                                </Link>
                            </>
                        )}
                        <Link
                            href="/portal/privacidade"
                            className="rounded-md px-2.5 py-1.5 font-medium text-slate-700 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                        >
                            {portalStrings.nav.privacy}
                        </Link>
                        {authenticated && (
                            <>
                                <Form action="/portal/sair" method="post" className="inline">
                                    <button
                                        type="submit"
                                        className="rounded-md border border-slate-300 bg-white px-3 py-1.5 font-medium text-slate-800 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                                    >
                                        {portalStrings.nav.logout}
                                    </button>
                                </Form>
                                <Form action="/portal/sair-de-todos" method="post" className="inline">
                                    <button
                                        type="submit"
                                        className="rounded-md px-2.5 py-1.5 font-medium text-red-700 hover:bg-red-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-700"
                                    >
                                        {portalStrings.nav.logoutEverywhere}
                                    </button>
                                </Form>
                            </>
                        )}
                    </nav>
                </div>
            </header>

            <main className="mx-auto max-w-4xl px-4 py-8 sm:px-6">
                {status && (
                    <div
                        role="status"
                        className="mb-6 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-900"
                    >
                        {status}
                    </div>
                )}
                {children}
            </main>
        </div>
    );
}
