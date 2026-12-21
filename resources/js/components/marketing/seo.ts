/**
 * Pure SEO builders for the marketing site (#210): head tags and the Schema.org JSON-LD graph.
 * No `window`/`document`, so they run identically during SSR and in tests.
 * Honest data only: no ratings, reviews, prices, logos or social profiles we do not have.
 */
import type { ArticleMeta, FaqItem, MarketingBreadcrumb, MarketingSeo } from './types';

export const SITE_NAME = 'ActaZ';
export const SITE_LOCALE = 'pt_BR';
export const SITE_LANGUAGE = 'pt-BR';
export const OG_IMAGE_WIDTH = 1200;
export const OG_IMAGE_HEIGHT = 630;
const ORGANIZATION_DESCRIPTION =
    'ActaZ é um ERP jurídico em nuvem para escritórios de advocacia brasileiros: prazos, publicações, CRM, financeiro, GED e agentes de IA com revisão humana.';

export type HeadTag =
    | { tag: 'meta'; name?: string; property?: string; content: string }
    | { tag: 'link'; rel: string; href: string; hrefLang?: string; type?: string; sizes?: string };

/** Resolves a path against the site origin; absolute http(s) URLs pass through unchanged. */
export function absoluteUrl(origin: string, value: string): string {
    if (/^https?:\/\//.test(value)) return value;
    const base = origin.replace(/\/+$/, '');
    return `${base}${value.startsWith('/') ? value : `/${value}`}`;
}

export function fullTitle(title: string): string {
    return title.includes(SITE_NAME) ? title : `${title} | ${SITE_NAME}`;
}

const meta = (key: 'name' | 'property', id: string, content: string): HeadTag => ({ tag: 'meta', [key]: id, content });

function openGraphTags(seo: MarketingSeo, image: string): HeadTag[] {
    return [
        meta('property', 'og:type', 'website'),
        meta('property', 'og:site_name', SITE_NAME),
        meta('property', 'og:locale', SITE_LOCALE),
        meta('property', 'og:url', seo.canonicalUrl),
        meta('property', 'og:title', fullTitle(seo.title)),
        meta('property', 'og:description', seo.description),
        meta('property', 'og:image', image),
        meta('property', 'og:image:type', 'image/jpeg'),
        meta('property', 'og:image:width', String(OG_IMAGE_WIDTH)),
        meta('property', 'og:image:height', String(OG_IMAGE_HEIGHT)),
        meta('property', 'og:image:alt', seo.ogImageAlt),
    ];
}

function twitterTags(seo: MarketingSeo, image: string): HeadTag[] {
    return [
        meta('name', 'twitter:card', 'summary_large_image'),
        meta('name', 'twitter:title', fullTitle(seo.title)),
        meta('name', 'twitter:description', seo.description),
        meta('name', 'twitter:image', image),
        meta('name', 'twitter:image:alt', seo.ogImageAlt),
    ];
}

/** Favicons, the touch icon and the web manifest, all served from `public/`. */
export function iconTags(origin: string): HeadTag[] {
    const link = (rel: string, path: string, extra: { type?: string; sizes?: string } = {}): HeadTag => ({
        tag: 'link',
        rel,
        href: absoluteUrl(origin, path),
        ...extra,
    });
    return [
        link('icon', '/favicon.svg', { type: 'image/svg+xml', sizes: 'any' }),
        link('icon', '/favicon.ico', { sizes: '32x32' }),
        link('apple-touch-icon', '/apple-touch-icon.png', { sizes: '180x180' }),
        link('manifest', '/site.webmanifest'),
    ];
}

/** Every `<meta>`/`<link>` for a page except `<title>` and the JSON-LD script. */
export function buildHeadTags(seo: MarketingSeo, origin: string): HeadTag[] {
    const canonical = absoluteUrl(origin, seo.canonicalUrl);
    const resolved = { ...seo, canonicalUrl: canonical };
    const image = absoluteUrl(origin, seo.ogImageUrl);
    return [
        meta('name', 'description', seo.description),
        meta('name', 'robots', 'index, follow, max-image-preview:large'),
        ...(seo.googleSiteVerification ? [meta('name', 'google-site-verification', seo.googleSiteVerification)] : []),
        ...iconTags(origin),
        { tag: 'link', rel: 'canonical', href: canonical },
        { tag: 'link', rel: 'alternate', href: canonical, hrefLang: SITE_LANGUAGE },
        { tag: 'link', rel: 'alternate', href: canonical, hrefLang: 'x-default' },
        ...openGraphTags(resolved, image),
        ...twitterTags(resolved, image),
    ];
}

const organizationId = (origin: string) => `${absoluteUrl(origin, '/')}#organization`;

export function organizationJsonLd(origin: string) {
    return {
        '@type': 'Organization',
        '@id': organizationId(origin),
        name: SITE_NAME,
        url: absoluteUrl(origin, '/'),
        description: ORGANIZATION_DESCRIPTION,
        areaServed: { '@type': 'Country', name: 'Brasil' },
        knowsLanguage: SITE_LANGUAGE,
    };
}

export function softwareApplicationJsonLd(origin: string) {
    return {
        '@type': 'SoftwareApplication',
        '@id': `${absoluteUrl(origin, '/')}#software`,
        name: SITE_NAME,
        url: absoluteUrl(origin, '/'),
        description: ORGANIZATION_DESCRIPTION,
        applicationCategory: 'BusinessApplication',
        applicationSubCategory: 'ERP jurídico',
        operatingSystem: 'Web',
        inLanguage: SITE_LANGUAGE,
        publisher: { '@id': organizationId(origin) },
    };
}

export function breadcrumbJsonLd(origin: string, crumbs: MarketingBreadcrumb[]) {
    return {
        '@type': 'BreadcrumbList',
        itemListElement: crumbs.map((crumb, index) => ({
            '@type': 'ListItem',
            position: index + 1,
            name: crumb.name,
            item: absoluteUrl(origin, crumb.url),
        })),
    };
}

/** Must be fed the same items the page shows (Google requires visible, identical Q&A). */
export function faqJsonLd(faqs: FaqItem[]) {
    return {
        '@type': 'FAQPage',
        inLanguage: SITE_LANGUAGE,
        mainEntity: faqs.map((faq) => ({
            '@type': 'Question',
            name: faq.question,
            acceptedAnswer: { '@type': 'Answer', text: faq.answer },
        })),
    };
}

/** Blog article. The author is the organization: posts are signed "Equipe ActaZ". */
export function articleJsonLd(seo: MarketingSeo, origin: string, article: ArticleMeta) {
    const url = absoluteUrl(origin, seo.canonicalUrl);
    return {
        '@type': 'BlogPosting',
        '@id': `${url}#article`,
        headline: article.headline,
        description: article.description,
        datePublished: article.datePublished,
        inLanguage: SITE_LANGUAGE,
        url,
        mainEntityOfPage: url,
        image: absoluteUrl(origin, seo.ogImageUrl),
        author: { '@id': organizationId(origin) },
        publisher: { '@id': organizationId(origin) },
    };
}

export function buildJsonLd(seo: MarketingSeo, origin: string, faqs: FaqItem[] = [], article?: ArticleMeta) {
    const graph: object[] = [
        organizationJsonLd(origin),
        softwareApplicationJsonLd(origin),
        breadcrumbJsonLd(origin, seo.breadcrumbs),
    ];
    if (faqs.length > 0) graph.push(faqJsonLd(faqs));
    if (article) graph.push(articleJsonLd(seo, origin, article));
    return { '@context': 'https://schema.org', '@graph': graph };
}

/** JSON for a `<script type="application/ld+json">`; `<` is escaped so `</script>` cannot break out. */
export function serializeJsonLd(data: unknown): string {
    return JSON.stringify(data).replace(/</g, '\\u003c');
}
