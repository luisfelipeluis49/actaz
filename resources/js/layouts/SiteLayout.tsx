import { Head, Link, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import type { PublicIdentity } from '../components/site/PublicSiteIdentity';
import { PrivacyNoticeProvider } from '../components/site/PrivacyNotice';
import { mainNav, type NavKey, PORTAL_PATH, usePublicSite } from '../components/site/publicSite';
import { SiteBrand } from '../components/site/SiteBrand';
import { type SiteTheme, siteThemeVars } from '../components/site/siteTheme';
import WebsiteChatbot from '../components/site/WebsiteChatbot';
import { Container, cx } from '../components/site/ui';
import { SiteFooter } from './SiteFooter';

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
    const site = usePublicSite();
    const siteName = site.name;
    const fullTitle = `${title} | ${siteName}`;
    const themeStyle = siteThemeVars(siteTheme);

    return (
        <PrivacyNoticeProvider>
            <div style={themeStyle} className="flex min-h-dvh flex-col bg-sand font-body text-ink antialiased">
                <Head title={fullTitle}>
                    <meta name="description" content={description} />
                    <meta name="theme-color" content={siteTheme?.colors.primary ?? '#1e2e45'} />
                    {!site.enabled && <meta name="robots" content="noindex, nofollow" />}
                    {siteTheme?.favicon_url && <link rel="icon" type="image/png" href={siteTheme.favicon_url} />}
                    {!siteTheme?.favicon_url && !site.demo && (
                        <link rel="icon" type="image/svg+xml" href="/site-assets/icone.svg" />
                    )}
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

                {site.enabled && (
                    <WebsiteChatbot
                        key={publicIdentity?.name ?? null}
                        identity={publicIdentity ?? null}
                        firmName={siteName}
                    />
                )}
                <SiteFooter
                    year={copyrightYear ?? copyrightYearFormatter.format(new Date())}
                    identity={publicIdentity}
                    logoUrl={siteTheme?.logo_url}
                />
            </div>
        </PrivacyNoticeProvider>
    );
}

/** Top navigation drawn over the navy hero of every page. */
export function SiteHeader({ current }: { current?: NavKey }) {
    const site = usePublicSite();
    const { siteTheme } = usePage<{ siteTheme?: SiteTheme | null }>().props;
    const brand = <SiteBrand logoUrl={siteTheme?.logo_url} />;

    return (
        <header className="relative z-20 pt-10 xl:pt-20">
            <Container className="flex items-center justify-between gap-6">
                {site.enabled ? (
                    <Link href="/" className="flex min-w-0 items-center gap-[0.9375rem] text-white">
                        {brand}
                    </Link>
                ) : (
                    <div className="flex min-w-0 items-center gap-[0.9375rem] text-white">{brand}</div>
                )}
                {site.enabled ? <MainNav current={current} /> : <EntranceLinks />}
            </Container>
        </header>
    );
}

const navLink =
    'text-lg text-white hover:text-gold-on-navy focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-gold';

/** With the website off, only these two places are left. */
function EntranceLinks() {
    return (
        <nav aria-label="Principal" className="flex flex-col gap-2 text-right md:flex-row md:gap-[3.125rem]">
            <a href={PORTAL_PATH} className={navLink}>
                Portal do Cliente
            </a>
            <a href="/login" className={navLink}>
                Área da equipe
            </a>
        </nav>
    );
}

function MenuButton({ open, onClick }: { open: boolean; onClick: () => void }) {
    return (
        <button
            type="button"
            className="shrink-0 text-white md:hidden"
            aria-expanded={open}
            aria-controls="site-nav"
            onClick={onClick}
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
    );
}

function MainNav({ current }: { current?: NavKey }) {
    const [open, setOpen] = useState(false);
    const site = usePublicSite();
    return (
        <>
            <MenuButton open={open} onClick={() => setOpen((v) => !v)} />
            <nav
                id="site-nav"
                aria-label="Principal"
                className={cx(
                    'absolute top-full right-6 left-6 mt-4 flex-col gap-4 bg-navy p-6 md:static md:mt-0 md:flex md:flex-row md:gap-[3.125rem] md:bg-transparent md:p-0',
                    open ? 'flex' : 'hidden',
                )}
            >
                {mainNav(site).map((item) => (
                    <Link
                        key={item.key}
                        href={item.href}
                        aria-current={item.key === current ? 'page' : undefined}
                        className={cx(navLink, item.key === current && 'font-bold')}
                    >
                        {item.label}
                    </Link>
                ))}
            </nav>
        </>
    );
}
