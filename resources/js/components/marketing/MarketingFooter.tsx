import { Link } from '@inertiajs/react';

import { BrandLockup } from './Brand';
import { FOOTER_NOTE, FOOTER_TAGLINE } from './content';
import { FOOTER_GROUPS } from './nav-data';

const yearFormatter = new Intl.DateTimeFormat('pt-BR', { timeZone: 'America/Sao_Paulo', year: 'numeric' });

function FooterGroups({ loginUrl }: { loginUrl: string }) {
    return (
        <>
            {FOOTER_GROUPS.map((group) => (
                <nav key={group.heading} aria-label={group.heading} className="flex flex-[1_1_140px] flex-col gap-2">
                    <span className="mb-1 text-sm font-semibold text-(--mk-lime)">{group.heading}</span>
                    {group.links.map((link) => (
                        <Link key={`${group.heading}-${link.label}`} href={link.href}>
                            {link.label}
                        </Link>
                    ))}
                </nav>
            ))}
            <nav aria-label="Acesso" className="flex flex-[1_1_140px] flex-col gap-2">
                <span className="mb-1 text-sm font-semibold text-(--mk-lime)">Acesso</span>
                <a href={loginUrl}>Entrar no ERP</a>
                <Link href="/contato">Solicitar demonstração</Link>
            </nav>
        </>
    );
}

/** Dark footer (canvas Footer.dc.html) with the statement that ActaZ is a management tool. */
export default function MarketingFooter({ loginUrl }: { loginUrl: string }) {
    const year = yearFormatter.format(new Date());
    return (
        <footer className="mk-footer">
            <div className="mk-wrap flex max-w-[1240px] flex-col gap-14 pt-18 pb-10">
                <div className="flex flex-wrap gap-10">
                    <div className="flex flex-[2_1_260px] flex-col gap-3.5">
                        <BrandLockup markWidth={72} wordClassName="text-4xl" />
                        <p className="m-0 max-w-[300px]">{FOOTER_TAGLINE}</p>
                    </div>
                    <FooterGroups loginUrl={loginUrl} />
                </div>
                <div className="flex flex-wrap justify-between gap-5 border-t border-(--mk-rule-dark) pt-7 text-[13px] text-(--mk-muted-dark-2)">
                    <p className="m-0 max-w-3xl">{FOOTER_NOTE}</p>
                    <span suppressHydrationWarning>© {year} ActaZ</span>
                </div>
            </div>
        </footer>
    );
}
