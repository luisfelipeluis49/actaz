import '../../css/marketing.css';

import { usePage } from '@inertiajs/react';
import { type ReactNode, useRef } from 'react';

import MarketingFooter from '../components/marketing/MarketingFooter';
import MarketingHead from '../components/marketing/MarketingHead';
import MarketingHeader, { type HeaderTone } from '../components/marketing/MarketingHeader';
import type { ArticleMeta, FaqItem, MarketingPageProps } from '../components/marketing/types';
import { useScrollReveal } from '../components/marketing/useScrollReveal';

type MarketingLayoutProps = {
    /** FAQ shown on the page; also emitted as JSON-LD FAQPage (same text, per Google policy). */
    faqs?: FaqItem[];
    /** Blog article shown on the page; emitted as JSON-LD BlogPosting. */
    article?: ArticleMeta;
    /** `clear` floats the header over a photo hero; `solid` (default) is a Noite bar. */
    headerTone?: HeaderTone;
    children: ReactNode;
};

/**
 * ActaZ's own marketing site shell (#210, redesign #380), separate from the per-firm `SiteLayout`.
 * "Floresta & Lima" tokens come from resources/css/marketing.css; Geist comes from
 * `data-ui-app` (app.css), which also opts into the design system's reduced-motion rules.
 */
export default function MarketingLayout({ faqs, article, headerTone = 'solid', children }: MarketingLayoutProps) {
    const { props, url } = usePage<MarketingPageProps>();
    const mainRef = useRef<HTMLElement>(null);
    useScrollReveal(mainRef, url.split(/[?#]/)[0]);
    return (
        <div
            data-ui-app
            data-marketing="root"
            className="relative flex min-h-dvh flex-col overflow-x-clip bg-(--mk-page) font-sans text-(--mk-noite)"
        >
            <MarketingHead seo={props.seo} origin={props.origin} faqs={faqs} article={article} />
            <a
                href="#conteudo"
                className="sr-only rounded-lg bg-(--mk-card) px-4 py-2 text-(--mk-noite) shadow-lg focus:not-sr-only focus:fixed focus:top-4 focus:left-4 focus:z-[60]"
            >
                Pular para o conteúdo
            </a>
            <MarketingHeader url={url} tone={headerTone} />
            <main ref={mainRef} id="conteudo" tabIndex={-1} className="flex-1 focus:outline-none">
                {children}
            </main>
            <MarketingFooter />
        </div>
    );
}
