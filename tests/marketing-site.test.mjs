// ActaZ marketing site (#210): social images, SEO/JSON-LD builders and the four Marketing/* pages.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-head-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-head-stub.mjs' };
const seo = await bundle('resources/js/components/marketing/seo.ts', 'marketing-seo');
const { HOME_FAQ } = await bundle('resources/js/components/marketing/content.ts', 'marketing-content');
const { PLANS_FAQ } = await bundle('resources/js/components/marketing/plans.ts', 'marketing-plans');
const pages = {};
for (const name of ['Home', 'Seguranca', 'Planos', 'Contato']) {
    pages[name] = (await bundle(`resources/js/pages/Marketing/${name}.tsx`, `marketing-${name}`, alias)).default;
}

const ORIGIN = 'https://actaz.com.br';
const IMAGES = 'public/images/marketing';
const MAX_OG_BYTES = 300 * 1024;

/** Width and height from a baseline (SOF0) or progressive (SOF2) JPEG. */
function jpegSize(buffer) {
    assert.equal(buffer.readUInt16BE(0), 0xffd8, 'JPEG signature');
    let offset = 2;
    while (offset < buffer.length) {
        const marker = buffer.readUInt16BE(offset);
        const length = buffer.readUInt16BE(offset + 2);
        if (marker === 0xffc0 || marker === 0xffc2) {
            return { height: buffer.readUInt16BE(offset + 5), width: buffer.readUInt16BE(offset + 7) };
        }
        offset += 2 + length;
    }
    throw new Error('no SOF marker');
}

function seoFor(pageType, path, title) {
    const crumbs = [{ name: 'Início', url: '/' }];
    if (path !== '/') crumbs.push({ name: title, url: path });
    return {
        title,
        description: `Descrição de teste da página ${title} do ActaZ, ERP jurídico para escritórios brasileiros.`,
        canonicalUrl: `${ORIGIN}${path === '/' ? '/' : path}`,
        ogImageUrl: `/images/marketing/og-${pageType}.jpg`,
        ogImageAlt: `Imagem de compartilhamento: ${title}`,
        pageType,
        breadcrumbs: crumbs,
    };
}

const PAGES = {
    Home: { url: '/', seo: seoFor('home', '/', 'ERP jurídico para escritórios brasileiros') },
    Seguranca: { url: '/seguranca', seo: seoFor('seguranca', '/seguranca', 'Segurança e LGPD') },
    Planos: { url: '/planos', seo: seoFor('planos', '/planos', 'Planos') },
    Contato: { url: '/contato', seo: seoFor('contato', '/contato', 'Contato') },
};

async function render(name, extra = {}) {
    installDom();
    const { url, seo: pageSeo } = PAGES[name];
    setPage({ url, props: { seo: pageSeo, origin: ORIGIN, loginUrl: '/login', contactFlash: null, ...extra } });
    return mount(h(pages[name]));
}

const metaContent = (selector) => document.querySelector(selector)?.getAttribute('content');

function jsonLdGraph() {
    const scripts = [...document.querySelectorAll('script[type="application/ld+json"]')];
    assert.equal(scripts.length, 1, 'one JSON-LD script');
    return JSON.parse(scripts[0].textContent)['@graph'];
}

/** Every string value in a JSON-LD tree, for URL and undefined checks. */
function strings(value) {
    if (typeof value === 'string') return [value];
    if (Array.isArray(value)) return value.flatMap(strings);
    if (value && typeof value === 'object') return Object.values(value).flatMap(strings);
    return [];
}

await test('social images: four 1200×630 OG JPEGs under 300 KB, plus responsive hero assets', () => {
    const ogFiles = readdirSync(readRepoFile(IMAGES)).filter((file) => /^og-.*\.jpg$/.test(file));
    assert.deepEqual(ogFiles.sort(), ['og-contato.jpg', 'og-home.jpg', 'og-planos.jpg', 'og-seguranca.jpg']);
    for (const file of ogFiles) {
        const path = readRepoFile(`${IMAGES}/${file}`);
        assert.deepEqual(jpegSize(readFileSync(path)), { width: 1200, height: 630 }, file);
        assert.ok(statSync(path).size < MAX_OG_BYTES, `${file} is ${statSync(path).size} bytes`);
    }
    assert.deepEqual(jpegSize(readFileSync(readRepoFile(`${IMAGES}/hero-themis-1440.jpg`))), {
        width: 1440,
        height: 810,
    });
    for (const file of ['hero-themis-800.webp', 'hero-themis-1440.webp']) {
        assert.equal(
            readFileSync(readRepoFile(`${IMAGES}/${file}`))
                .subarray(8, 12)
                .toString(),
            'WEBP',
            file,
        );
    }
});

await test('JSON-LD builders: valid schema.org graph, pt-BR, absolute https URLs only', () => {
    for (const [faqs, pageSeo] of [
        [HOME_FAQ, PAGES.Home.seo],
        [PLANS_FAQ, PAGES.Planos.seo],
        [[], PAGES.Seguranca.seo],
    ]) {
        const data = JSON.parse(seo.serializeJsonLd(seo.buildJsonLd(pageSeo, ORIGIN, faqs)));
        assert.equal(data['@context'], 'https://schema.org');
        const types = data['@graph'].map((node) => node['@type']);
        const expected = ['Organization', 'SoftwareApplication', 'BreadcrumbList'];
        assert.deepEqual(types, faqs.length ? [...expected, 'FAQPage'] : expected);
        const app = data['@graph'][1];
        assert.equal(app.inLanguage, 'pt-BR');
        assert.equal(app.offers, undefined, 'no invented price');
        assert.equal(app.aggregateRating, undefined, 'no invented rating');
        for (const value of strings(data['@graph'])) {
            assert.ok(!value.includes('undefined') && !value.includes('null'), value);
            if (/^(https?:|\/)/.test(value)) assert.match(value, /^https:\/\/actaz\.com\.br\//, value);
        }
        const crumbs = data['@graph'][2].itemListElement;
        assert.equal(crumbs[0].item, `${ORIGIN}/`);
        assert.deepEqual(
            crumbs.map((crumb) => crumb.position),
            crumbs.map((_, index) => index + 1),
        );
    }
    const faq = seo.faqJsonLd(HOME_FAQ);
    assert.equal(faq.inLanguage, 'pt-BR');
    assert.equal(faq.mainEntity[0].acceptedAnswer.text, HOME_FAQ[0].answer);
});

await test('JSON-LD serializer cannot break out of its <script>', () => {
    const json = seo.serializeJsonLd({ text: '</script><script>alert(1)</script>' });
    assert.ok(!json.includes('<'), json);
    assert.equal(JSON.parse(json).text, '</script><script>alert(1)</script>');
    assert.equal(seo.absoluteUrl('https://actaz.com.br/', '/planos'), 'https://actaz.com.br/planos');
    assert.equal(seo.absoluteUrl(ORIGIN, 'https://cdn.example/x.jpg'), 'https://cdn.example/x.jpg');
});

for (const name of Object.keys(PAGES)) {
    await test(`Marketing/${name}: landmarks, one h1, SEO head, Open Graph and X card`, async () => {
        const view = await render(name);
        const root = view.container.querySelector('[data-ui-app][data-marketing="root"]');
        assert.ok(root, 'opted in to the design system');
        assert.equal(root.querySelectorAll('h1').length, 1, 'exactly one h1');
        const levels = [...root.querySelectorAll('h1, h2, h3, h4')].map((heading) => Number(heading.tagName[1]));
        levels.forEach((level, index) =>
            assert.ok(index === 0 || level <= levels[index - 1] + 1, `heading order ${levels.join(',')}`),
        );
        assert.ok(root.querySelector('main#conteudo'));
        assert.ok(root.querySelector('header[data-marketing="header"] nav[aria-label="Navegação principal"]'));
        assert.ok(root.querySelector('footer nav[aria-label="Rodapé"]'));
        assert.ok(root.querySelector('a[href="#conteudo"]'), 'skip link');
        assert.equal(root.querySelector('main').querySelector('[data-glass]:not([data-glass="frosted"])'), null);
        const pageSeo = PAGES[name].seo;
        assert.equal(document.querySelector('title').textContent, `${pageSeo.title} | ActaZ`);
        assert.equal(metaContent('meta[name="description"]'), pageSeo.description);
        assert.equal(document.querySelector('link[rel="canonical"]').getAttribute('href'), pageSeo.canonicalUrl);
        assert.ok(document.querySelector('link[rel="alternate"][hreflang="pt-BR"]'));
        const image = `${ORIGIN}${pageSeo.ogImageUrl}`;
        assert.equal(metaContent('meta[property="og:image"]'), image);
        assert.equal(metaContent('meta[property="og:image:width"]'), '1200');
        assert.equal(metaContent('meta[property="og:image:height"]'), '630');
        assert.equal(metaContent('meta[property="og:image:alt"]'), pageSeo.ogImageAlt);
        assert.equal(metaContent('meta[property="og:url"]'), pageSeo.canonicalUrl);
        assert.equal(metaContent('meta[property="og:locale"]'), 'pt_BR');
        assert.equal(metaContent('meta[property="og:site_name"]'), 'ActaZ');
        assert.equal(metaContent('meta[property="og:type"]'), 'website');
        assert.equal(metaContent('meta[name="twitter:card"]'), 'summary_large_image');
        assert.equal(metaContent('meta[name="twitter:image"]'), image);
        assert.ok(metaContent('meta[name="twitter:title"]') && metaContent('meta[name="twitter:image:alt"]'));
        const current = root.querySelector('header nav a[aria-current="page"]');
        assert.equal(current.getAttribute('href'), PAGES[name].url);
    });
}

await test('Home and Planos: visible FAQ matches the FAQPage JSON-LD word for word', async () => {
    for (const [name, faqs] of [
        ['Home', HOME_FAQ],
        ['Planos', PLANS_FAQ],
    ]) {
        const view = await render(name);
        const visible = [...view.container.querySelectorAll('details')].map((item) => ({
            question: item.querySelector('summary span').textContent,
            answer: item.querySelector('p').textContent,
        }));
        assert.deepEqual(visible, faqs);
        const faqNode = jsonLdGraph().find((node) => node['@type'] === 'FAQPage');
        assert.deepEqual(
            faqNode.mainEntity.map((q) => ({ question: q.name, answer: q.acceptedAnswer.text })),
            visible,
        );
    }
    await render('Seguranca');
    assert.ok(!jsonLdGraph().some((node) => node['@type'] === 'FAQPage'), 'no FAQPage without a FAQ');
});

await test('Home: hero LCP image and the seven-tab showcase switch by keyboard', async () => {
    const view = await render('Home');
    const img = view.container.querySelector('picture img');
    assert.equal(img.getAttribute('fetchpriority'), 'high');
    assert.equal(img.getAttribute('width'), '1440');
    assert.equal(img.getAttribute('height'), '810');
    assert.match(view.container.querySelector('picture source').getAttribute('srcset'), /800w.*1440w/);
    const tabs = [...view.container.querySelectorAll('[role="tablist"][aria-label="Módulos do ActaZ"] [role="tab"]')];
    assert.deepEqual(
        tabs.map((tab) => tab.textContent),
        ['Jurídico', 'CRM Jurídico', 'Financeiro', 'Agentes de IA', 'GED e Cofre', 'Portal do Cliente', 'WhatsApp'],
    );
    tabs[0].focus();
    await act(() => key(tabs[0], 'ArrowRight'));
    assert.equal(tabs[1].getAttribute('aria-selected'), 'true');
    assert.equal(document.activeElement, tabs[1]);
    const panel = document.getElementById(tabs[1].getAttribute('aria-controls'));
    assert.equal(panel.hidden, false);
    assert.ok(panel.querySelector('table caption').textContent.includes('dados fictícios'));
    await act(() => key(tabs[1], 'End'));
    assert.equal(tabs[6].getAttribute('aria-selected'), 'true');
    assert.equal(view.container.querySelectorAll('[role="tabpanel"]:not([hidden])').length, 1);
});

await test('mobile menu: modal drawer opens, Escape closes it and focus returns', async () => {
    const view = await render('Seguranca');
    const button = view.container.querySelector('[data-marketing="menu-button"]');
    const drawer = document.getElementById(button.getAttribute('aria-controls'));
    assert.equal(drawer.tagName, 'DIALOG');
    button.focus();
    await act(() => button.click());
    assert.equal(drawer.open, true);
    assert.equal(button.getAttribute('aria-expanded'), 'true');
    assert.ok(drawer.contains(document.activeElement), 'focus moves into the drawer');
    assert.ok(drawer.querySelector('a[href="/contato"]') && drawer.querySelector('a[href="/login"]'));
    await act(() => drawer.dispatchEvent(new window.Event('cancel', { cancelable: true })));
    assert.equal(drawer.open, false);
    assert.equal(document.activeElement, button);
});

await test('Contato: labelled fields, required LGPD consent, POST to /contato-comercial, confirmation', async () => {
    const view = await render('Contato');
    const form = view.container.querySelector('form');
    for (const name of ['name', 'email', 'firm', 'phone', 'team_size', 'message']) {
        const control = form.querySelector(`[name="${name}"]`);
        assert.ok(document.querySelector(`label[for="${control.id}"]`), `${name} is labelled`);
    }
    const teamSize = form.querySelector('select[name="team_size"]');
    assert.equal(teamSize.value, '', 'team size starts unselected');
    assert.equal(teamSize.options[0].value, '');
    assert.equal(teamSize.options[0].textContent, 'Selecione');
    const consent = form.querySelector('input[type="checkbox"][name="lgpd_consent"]');
    assert.equal(consent.required, true);
    assert.match(consent.closest('label').textContent, /LGPD/);
    await act(() => consent.click());
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const [method, url, data] = globalThis.__INERTIA_CALLS__.at(-1);
    assert.equal(method, 'post');
    assert.equal(url, '/contato-comercial');
    assert.equal(data.lgpd_consent, true);
    assert.equal(data.consent_text_version, 'marketing-demo-2026-12');
    globalThis.__INERTIA_FORM_ERRORS__ = { consent_text_version: 'Atualize a página e aceite o texto atual.' };
    const failed = await render('Contato');
    assert.equal(
        failed.container.querySelector('form [role="alert"]').textContent,
        'Atualize a página e aceite o texto atual.',
    );
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    const flash = { status: 'sent', message: 'Recebemos seu pedido. Responderemos por e-mail.' };
    const sent = await render('Contato', { contactFlash: flash });
    assert.equal(sent.container.querySelector('[role="status"]').textContent, flash.message);
});

await test('marketing sources use design tokens, not raw Tailwind palette classes', async () => {
    const view = await render('Home');
    const palette =
        /\b(?:bg|text|border|ring|from|via|to|fill|stroke)-(?:slate|gray|zinc|stone|red|blue|green|amber|yellow|indigo|sky|emerald)-\d/;
    for (const element of view.container.querySelectorAll('[class]')) {
        assert.doesNotMatch(element.getAttribute('class'), palette);
    }
    const dirs = ['resources/js/components/marketing', 'resources/js/pages/Marketing'];
    const files = dirs.flatMap((dir) =>
        readdirSync(readRepoFile(dir)).map((file) => readFileSync(readRepoFile(`${dir}/${file}`), 'utf8')),
    );
    files.push(readFileSync(readRepoFile('resources/js/layouts/MarketingLayout.tsx'), 'utf8'));
    for (const source of files) assert.doesNotMatch(source, palette);
});
