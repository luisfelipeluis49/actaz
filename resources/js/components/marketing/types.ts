/**
 * Inertia props contract for ActaZ's own marketing site (#210, `Marketing/*` pages).
 * The Rust handlers on the marketing host pass exactly these props.
 */

/** Which Schema.org extras a page carries in its JSON-LD graph. */
export type MarketingPageType =
    | 'home'
    | 'produtos'
    | 'solucoes'
    | 'clientes'
    | 'seguranca'
    | 'blog'
    | 'artigo'
    | 'empresa'
    | 'contato';

/** One breadcrumb step. `url` is an absolute https URL or a path resolved against `origin`. */
export type MarketingBreadcrumb = { name: string; url: string };

export type MarketingSeo = {
    /** Page title without the site suffix, e.g. "Segurança e LGPD". */
    title: string;
    /** Meta and Open Graph description, ideally 120–160 characters. */
    description: string;
    /** Absolute canonical URL of the page, e.g. "https://actaz.com.br/seguranca". */
    canonicalUrl: string;
    /** Absolute URL of a 1200×630 JPEG under 300 KB (a path is resolved against `origin`). */
    ogImageUrl: string;
    ogImageAlt: string;
    pageType: MarketingPageType;
    /** Home first, current page last. */
    breadcrumbs: MarketingBreadcrumb[];
    /** Search Console HTML-tag token; present only when the server has one configured. */
    googleSiteVerification?: string;
};

/** Flash after a POST to `/contato-comercial`. */
export type MarketingContactFlash = { status: 'sent'; message: string } | null;

export type MarketingPageProps = {
    seo: MarketingSeo;
    /** Scheme and host of the marketing site, without a trailing slash, e.g. "https://actaz.com.br". */
    origin: string;
    contactFlash?: MarketingContactFlash;
};

/** Article data for the `BlogPosting` JSON-LD node; the same text the page shows. */
export type ArticleMeta = { headline: string; description: string; datePublished: string };

export type FaqItem = { question: string; answer: string };
