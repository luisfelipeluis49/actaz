import { Head } from '@inertiajs/react';

import { buildHeadTags, buildJsonLd, fullTitle, type HeadTag, serializeJsonLd } from './seo';
import type { FaqItem, MarketingSeo } from './types';

/**
 * Only defined attributes are passed: Inertia's SSR head serializer writes `undefined` props
 * literally (`name="undefined"`), unlike React DOM, which drops them.
 */
function renderTag(tag: HeadTag) {
    if (tag.tag === 'link') {
        const optional = {
            ...(tag.hrefLang ? { hrefLang: tag.hrefLang } : {}),
            ...(tag.type ? { type: tag.type } : {}),
            ...(tag.sizes ? { sizes: tag.sizes } : {}),
        };
        return (
            <link
                key={`link-${tag.rel}-${tag.hrefLang ?? ''}-${tag.href}`}
                rel={tag.rel}
                href={tag.href}
                {...optional}
            />
        );
    }
    const id = tag.name ? { name: tag.name } : { property: tag.property };
    return <meta key={`meta-${tag.name ?? tag.property}`} {...id} content={tag.content} />;
}

type MarketingHeadProps = { seo: MarketingSeo; origin: string; faqs?: FaqItem[] };

/** Per-page title, description, canonical, hreflang, Open Graph, X card and JSON-LD (#210). */
export default function MarketingHead({ seo, origin, faqs = [] }: MarketingHeadProps) {
    const jsonLd = serializeJsonLd(buildJsonLd(seo, origin, faqs));
    return (
        <Head title={fullTitle(seo.title)}>
            <meta name="theme-color" content="#12322c" />
            {buildHeadTags(seo, origin).map(renderTag)}
            <script type="application/ld+json">{jsonLd}</script>
        </Head>
    );
}
