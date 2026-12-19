import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import MarketingFooter from '../components/marketing/MarketingFooter';
import MarketingHead from '../components/marketing/MarketingHead';
import MarketingHeader from '../components/marketing/MarketingHeader';
import type { FaqItem, MarketingPageProps } from '../components/marketing/types';

type MarketingLayoutProps = {
    /** FAQ shown on the page; also emitted as JSON-LD FAQPage (same text, per Google policy). */
    faqs?: FaqItem[];
    children: ReactNode;
};

/**
 * ActaZ's own marketing site shell (#210), separate from the per-firm `SiteLayout`.
 * Light M8 tokens (no ThemeProvider, so no dark mode), glass header chrome, solid content.
 * `data-ui-app` opts into the design system's reduced-motion rules.
 */
export default function MarketingLayout({ faqs, children }: MarketingLayoutProps) {
    const { props, url } = usePage<MarketingPageProps>();
    return (
        <div
            data-ui-app
            data-marketing="root"
            className="flex min-h-dvh flex-col overflow-x-clip bg-background font-sans text-foreground"
        >
            <MarketingHead seo={props.seo} origin={props.origin} faqs={faqs} />
            <a
                href="#conteudo"
                className="ax-focus-ring sr-only rounded-control bg-surface px-4 py-2 text-foreground shadow-elev-2 focus:not-sr-only focus:fixed focus:top-4 focus:left-4 focus:z-50"
            >
                Pular para o conteúdo
            </a>
            <MarketingHeader url={url} loginUrl={props.loginUrl} />
            <main id="conteudo" tabIndex={-1} className="flex-1 bg-background focus:outline-none">
                {children}
            </main>
            <MarketingFooter loginUrl={props.loginUrl} />
        </div>
    );
}
