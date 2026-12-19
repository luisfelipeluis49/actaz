import { Link } from '@inertiajs/react';

import { DEMO_HREF, DEMO_LABEL, FOOTER_NOTE, NAV_LINKS } from './content';

const yearFormatter = new Intl.DateTimeFormat('pt-BR', { timeZone: 'America/Sao_Paulo', year: 'numeric' });

const linkClass = 'ax-focus-ring rounded-control text-sm text-foreground-muted hover:text-foreground';

function FooterLinks({ loginUrl }: { loginUrl: string }) {
    return (
        <nav aria-label="Rodapé" className="grid grid-cols-2 gap-8 sm:grid-cols-2">
            <div>
                <h2 className="text-xs font-semibold tracking-[0.16em] text-foreground uppercase">Site</h2>
                <ul className="mt-3 flex flex-col gap-2">
                    {NAV_LINKS.map((link) => (
                        <li key={link.href}>
                            <Link href={link.href} className={linkClass}>
                                {link.label}
                            </Link>
                        </li>
                    ))}
                </ul>
            </div>
            <div>
                <h2 className="text-xs font-semibold tracking-[0.16em] text-foreground uppercase">Acesso</h2>
                <ul className="mt-3 flex flex-col gap-2">
                    <li>
                        <a href={loginUrl} className={linkClass}>
                            Entrar no ERP
                        </a>
                    </li>
                    <li>
                        <Link href={DEMO_HREF} className={linkClass}>
                            {DEMO_LABEL}
                        </Link>
                    </li>
                </ul>
            </div>
        </nav>
    );
}

/** Editorial footer on a solid surface: links, the LGPD/EOAB note and an honest copyright line. */
export default function MarketingFooter({ loginUrl }: { loginUrl: string }) {
    const year = yearFormatter.format(new Date());
    return (
        <footer className="border-t border-border bg-surface-subtle">
            <div className="mx-auto grid max-w-6xl gap-10 px-4 py-14 sm:px-6 lg:grid-cols-[1.2fr_1fr]">
                <div className="flex flex-col gap-4">
                    <p className="font-serif text-3xl text-foreground">
                        Acta<span className="text-accent italic">Z</span>
                    </p>
                    <p className="max-w-md text-sm leading-relaxed text-foreground-muted">{FOOTER_NOTE}</p>
                </div>
                <FooterLinks loginUrl={loginUrl} />
            </div>
            <div className="border-t border-border">
                <p
                    suppressHydrationWarning
                    className="mx-auto max-w-6xl px-4 py-5 text-xs text-foreground-muted sm:px-6"
                >
                    © {year} ActaZ. Todos os direitos reservados.
                </p>
            </div>
        </footer>
    );
}
