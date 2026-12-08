import { Head, Link, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { areaHref, firm, mainNav, type NavKey, practiceAreas } from '../components/site/content';
import PublicSiteIdentity, { type PublicIdentity } from '../components/site/PublicSiteIdentity';
import { type SiteTheme, siteThemeVars } from '../components/site/siteTheme';
import WebsiteChatbot from '../components/site/WebsiteChatbot';
import { Container, cx, Line, type } from '../components/site/ui';
import { PrivacyNoticeProvider } from '../components/site/PrivacyNotice';
import cloverLogo from '../../images/site/clover-logo.png';
import footerDivider from '../../images/site/footer-divider-1004.svg';
import footerDividerWide from '../../images/site/footer-divider-1596.svg';
import iconCall from '../../images/site/icon-call-light.svg';
import iconFacebook from '../../images/site/icon-facebook.svg';
import iconInstagram from '../../images/site/icon-instagram.svg';
import iconLinkedin from '../../images/site/icon-linkedin.svg';
import iconLocation from '../../images/site/icon-location-light.svg';
import iconMessage from '../../images/site/icon-message-light.svg';
import logo from '../../images/site/logo.png';

type LayoutProps = {
    title: string;
    description: string;
    children: ReactNode;
};

const copyrightYearFormatter = new Intl.DateTimeFormat('pt-BR', {
    timeZone: 'America/Sao_Paulo',
    year: 'numeric',
});

/** Public website shell: SEO head, sand background, footer and the status toast. */
export default function SiteLayout({ title, description, children }: LayoutProps) {
    const { copyrightYear, status, seo, publicIdentity, siteTheme } = usePage<{
        copyrightYear?: number;
        publicIdentity?: PublicIdentity | null;
        siteTheme?: SiteTheme | null;
        status?: string | null;
        seo?: { canonicalUrl?: string; firmName: string; jsonLd: string };
    }>().props;
    const siteName = seo?.firmName ?? firm.name;
    const fullTitle = `${title} | ${siteName}`;
    const themeStyle = siteThemeVars(siteTheme);

    return (
        <PrivacyNoticeProvider>
            <div style={themeStyle} className="flex min-h-dvh flex-col bg-sand font-body text-ink antialiased">
                <Head title={fullTitle}>
                    <meta name="description" content={description} />
                    <meta name="theme-color" content={siteTheme?.colors.primary ?? '#1e2e45'} />
                    {siteTheme?.favicon_url && <link rel="icon" type="image/png" href={siteTheme.favicon_url} />}
                    <meta property="og:type" content="website" />
                    <meta property="og:locale" content="pt_BR" />
                    <meta property="og:site_name" content={siteName} />
                    <meta property="og:title" content={fullTitle} />
                    <meta property="og:description" content={description} />
                    {seo?.canonicalUrl && <meta property="og:url" content={seo.canonicalUrl} />}
                    {seo?.canonicalUrl && <link rel="canonical" href={seo.canonicalUrl} />}
                    {seo && <script type="application/ld+json">{seo.jsonLd}</script>}
                </Head>

                <a
                    href="#conteudo"
                    className="sr-only focus:not-sr-only focus:fixed focus:top-4 focus:left-4 focus:z-50 focus:bg-white focus:px-4 focus:py-2"
                >
                    Pular para o conteúdo
                </a>

                <main id="conteudo" tabIndex={-1} className="flex-1">
                    {children}
                </main>

                {/* Always mounted so screen readers announce the status when it arrives after a form submission. */}
                <div role="status">
                    {status && (
                        <p className="fixed inset-x-4 bottom-6 z-50 mx-auto max-w-xl bg-navy px-6 py-4 text-center text-white shadow-lg">
                            {status}
                        </p>
                    )}
                </div>

                <WebsiteChatbot key={publicIdentity?.name ?? null} identity={publicIdentity ?? null} />
                <Footer
                    copyrightYear={copyrightYear}
                    identity={publicIdentity}
                    siteName={siteName}
                    logoUrl={siteTheme?.logo_url}
                />
            </div>
        </PrivacyNoticeProvider>
    );
}

/** Top navigation drawn over the navy hero of every page. */
export function SiteHeader({ current }: { current?: NavKey }) {
    const [open, setOpen] = useState(false);
    const { seo, siteTheme } = usePage<{
        seo?: { firmName: string };
        siteTheme?: SiteTheme | null;
    }>().props;
    const siteName = seo?.firmName ?? firm.name;
    const logoSrc = siteTheme?.logo_url ?? logo;

    return (
        <header className="relative z-20 pt-10 xl:pt-20">
            <Container className="flex items-center justify-between">
                <Link href="/" className="flex items-center gap-[0.9375rem] text-white">
                    <img src={logoSrc} alt={siteName} className="h-[3.125rem] w-auto max-w-[10rem] object-contain" />
                    <span className="font-display text-xl xl:text-2xl">{siteName}</span>
                </Link>

                <button
                    type="button"
                    className="text-white md:hidden"
                    aria-expanded={open}
                    aria-controls="site-nav"
                    onClick={() => setOpen((v) => !v)}
                >
                    <span className="sr-only">{open ? 'Fechar menu' : 'Abrir menu'}</span>
                    <svg
                        width="28"
                        height="28"
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.5"
                        aria-hidden
                    >
                        <path d={open ? 'M6 6l12 12M18 6L6 18' : 'M4 7h16M4 12h16M4 17h16'} />
                    </svg>
                </button>

                <nav
                    id="site-nav"
                    aria-label="Principal"
                    className={cx(
                        'absolute top-full right-6 left-6 mt-4 flex-col gap-4 bg-navy p-6 md:static md:mt-0 md:flex md:flex-row md:gap-[3.125rem] md:bg-transparent md:p-0',
                        open ? 'flex' : 'hidden',
                    )}
                >
                    {mainNav.map((item) => (
                        <Link
                            key={item.key}
                            href={item.href}
                            aria-current={item.key === current ? 'page' : undefined}
                            className={cx(
                                'text-lg text-white hover:text-gold-on-navy focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-gold',
                                item.key === current && 'font-bold',
                            )}
                        >
                            {item.label}
                        </Link>
                    ))}
                </nav>
            </Container>
        </header>
    );
}

function Footer({
    copyrightYear,
    identity,
    siteName,
    logoUrl,
}: {
    copyrightYear?: number;
    identity?: PublicIdentity | null;
    siteName: string;
    logoUrl?: string | null;
}) {
    const linkCls = 'hover:text-gold';
    const year = copyrightYear ?? copyrightYearFormatter.format(new Date());

    return (
        <footer
            className={cx(
                type.body,
                'mt-24 rounded-tl-[1rem] bg-navy-deep pt-16 pb-10 text-white [overflow-wrap:anywhere]',
            )}
        >
            <Container className="flex flex-col items-center gap-[3.125rem]">
                <div className="flex items-center gap-[0.9375rem]">
                    <img src={logoUrl ?? logo} alt={siteName} className="h-14 w-auto max-w-[11rem] object-contain" />
                    <p className="font-display text-[clamp(1.5rem,calc(0.75rem+1.042dvw),2rem)]">{siteName}</p>
                </div>
                <Line src={footerDivider} className="w-[52.29dvw]" />

                <div className="grid w-full grid-cols-2 gap-10 text-lg md:grid-cols-3 xl:flex xl:justify-between">
                    <div className="col-span-2 flex flex-col gap-5 md:col-span-1">
                        <Link href="/escritorio" className={cx(type.h6, linkCls)}>
                            Escritório
                        </Link>
                        <p className="max-w-[16rem] xl:max-w-[max(12.5dvw,12rem)]">{firm.tagline}</p>
                        <div className="flex gap-[0.9375rem]">
                            <img src={iconFacebook} alt="Facebook" className="size-6" />
                            <img src={iconLinkedin} alt="LinkedIn" className="size-6" />
                            <img src={iconInstagram} alt="Instagram" className="size-6" />
                        </div>
                    </div>

                    <div className="flex flex-col gap-5">
                        <Link href="/atuacao" className={cx(type.h6, linkCls)}>
                            Atuação
                        </Link>
                        <ul className="flex flex-col gap-[0.9375rem]">
                            {practiceAreas.slice(0, 4).map((a) => (
                                <li key={a.slug}>
                                    <Link href={areaHref(a.slug)} className={linkCls}>
                                        {a.title}
                                    </Link>
                                </li>
                            ))}
                            <li>
                                <Link href="/atuacao" className={linkCls}>
                                    Ver Mais
                                </Link>
                            </li>
                        </ul>
                    </div>

                    <div className="flex flex-col gap-5">
                        <p className={type.h6}>Navegação</p>
                        <ul className="flex flex-col gap-[0.9375rem]">
                            {[
                                ['Home', '/'],
                                ['Escritório', '/escritorio'],
                                ['Clientes', '/clientes'],
                                ['Agendamento', '/agendamento'],
                                ['Contato', '/contato'],
                            ].map(([label, href]) => (
                                <li key={href}>
                                    <Link href={href} className={linkCls}>
                                        {label}
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    </div>

                    <div className="flex flex-col gap-5">
                        <p className={type.h6}>Links</p>
                        <ul className="flex flex-col gap-[0.9375rem]">
                            <li>Termos de Uso</li>
                            <li>
                                <Link href="/privacidade" className={linkCls}>
                                    Política de Privacidade
                                </Link>
                            </li>
                        </ul>
                    </div>

                    <div className="col-span-2 flex flex-col gap-5 md:col-span-1">
                        <p className={type.h6}>Contato</p>
                        <ul className="flex flex-col gap-[0.9375rem]">
                            <li className="flex items-center gap-[0.9375rem]">
                                <img src={iconCall} alt="" className="size-6 p-[0.1rem]" />
                                <a href={firm.phoneHref} className={linkCls}>
                                    {firm.phone}
                                </a>
                            </li>
                            <li className="flex items-center gap-[0.9375rem]">
                                <img src={iconLocation} alt="" className="size-6 px-[0.225rem] py-[0.125rem]" />
                                {firm.addressShort}
                            </li>
                            <li className="flex items-center gap-[0.9375rem]">
                                <img src={iconMessage} alt="" className="size-6 px-[0.0625rem] py-[0.125rem]" />
                                <a href={`mailto:${firm.email}`} className={cx('break-all', linkCls)}>
                                    {firm.email}
                                </a>
                            </li>
                        </ul>
                    </div>
                </div>

                {identity && (
                    <div className="text-center">
                        <PublicSiteIdentity identity={identity} />
                    </div>
                )}
                <Line src={footerDividerWide} className="w-full" />
                <p className="flex flex-wrap items-center justify-center gap-1 text-center">
                    © {year} {firm.legalName} - Todos os direitos reservados | Design &amp; Desenvolvimento
                    <img src={cloverLogo} alt="" className="size-[1.438rem]" />
                    Clover Software
                </p>
            </Container>
        </footer>
    );
}
