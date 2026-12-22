// ActaZ marketing site (#210, redesign #380): social images, SEO/JSON-LD builders and the eight Marketing/* pages.
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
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
const { FOOTER_GROUPS, NAV_ITEMS } = await bundle('resources/js/components/marketing/nav-data.ts', 'marketing-nav');
const blog = await bundle('resources/js/components/marketing/blog/index.ts', 'marketing-blog');
const FIRST_POST = blog.POSTS[0];
const { SCREENS } = await bundle('resources/js/components/marketing/screens.ts', 'marketing-screens');
const PAGE_NAMES = ['Home', 'Produtos', 'Solucoes', 'Clientes', 'Seguranca', 'Blog', 'BlogPost', 'Empresa', 'Contato'];
const pages = {};
for (const name of PAGE_NAMES) {
    pages[name] = (await bundle(`resources/js/pages/Marketing/${name}.tsx`, `marketing-${name}`, alias)).default;
}

const ORIGIN = 'https://actaz.com.br';
const IMAGES = 'public/images/marketing';
const MAX_OG_BYTES = 300 * 1024;
const PHOTOS = [
    'books',
    'contract',
    'courthouse',
    'desk-women',
    'finance',
    'gavel',
    'highfive',
    'library',
    'meeting',
    'paulista',
    'phone',
    'portrait',
    'signing',
    'sp-panorama',
    'themis-bronze',
];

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

/** Width and height from the `ispe` box of an AVIF. */
function avifSize(buffer) {
    assert.equal(buffer.subarray(4, 12).toString(), 'ftypavif', 'AVIF signature');
    const box = buffer.indexOf('ispe');
    assert.ok(box > 0, 'ispe box');
    return { width: buffer.readUInt32BE(box + 8), height: buffer.readUInt32BE(box + 12) };
}

/** Width and height from a lossy (VP8) WebP. */
function webpSize(buffer) {
    assert.equal(buffer.subarray(8, 16).toString(), 'WEBPVP8 ', 'lossy WebP signature');
    return { width: buffer.readUInt16LE(26) & 0x3fff, height: buffer.readUInt16LE(28) & 0x3fff };
}

/** Checks both AVIF widths of one crop and returns the file names it uses. */
function checkShot({ name, width, height }, maxBytes) {
    return [width / 2, width].map((size) => {
        const file = `screen-${name}-${size}.avif`;
        const bytes = readFileSync(readRepoFile(`${IMAGES}/${file}`));
        const actual = avifSize(bytes);
        assert.equal(actual.width, size, `${file} width`);
        assert.ok(Math.abs(actual.height - (height * size) / width) <= 1, `${file} height is ${actual.height}`);
        assert.ok(bytes.length < maxBytes, `${file} is ${bytes.length} bytes`);
        return file;
    });
}

/** The product screens of one rendered page, as plain values (never assert on DOM nodes). */
function screensIn(root) {
    return [...root.querySelectorAll('figure.mk-shot')].map((figure) => {
        const image = figure.querySelector('img');
        return {
            src: image.getAttribute('src').replace('/images/marketing/screen-', '').replace('.webp', ''),
            loading: image.getAttribute('loading'),
            caption: figure.querySelector('figcaption').textContent,
            hidden: figure.closest('[aria-hidden="true"]') !== null,
            controls: figure.querySelectorAll('a, button, input').length,
        };
    });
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
    Home: { url: '/', seo: seoFor('home', '/', 'ERP jurídico para escritórios brasileiros'), active: null },
    Produtos: { url: '/produtos', seo: seoFor('produtos', '/produtos', 'Produtos'), active: 'Produtos' },
    Solucoes: { url: '/solucoes', seo: seoFor('solucoes', '/solucoes', 'Soluções'), active: 'Soluções' },
    Clientes: { url: '/clientes', seo: seoFor('clientes', '/clientes', 'Clientes'), active: 'Clientes' },
    Seguranca: { url: '/seguranca', seo: seoFor('seguranca', '/seguranca', 'Segurança e LGPD'), active: 'Segurança' },
    Blog: { url: '/blog', seo: seoFor('blog', '/blog', 'Blog'), active: 'Blog' },
    BlogPost: {
        url: `/blog/${FIRST_POST.slug}`,
        seo: { ...seoFor('blog', `/blog/${FIRST_POST.slug}`, FIRST_POST.title), pageType: 'artigo' },
        active: 'Blog',
        props: { slug: FIRST_POST.slug },
    },
    Empresa: { url: '/empresa', seo: seoFor('empresa', '/empresa', 'Empresa'), active: 'Empresa' },
    Contato: { url: '/contato', seo: seoFor('contato', '/contato', 'Contato'), active: null },
};

async function render(name, extra = {}) {
    installDom();
    const { url, seo: pageSeo, props = {} } = PAGES[name];
    setPage({ url, props: { seo: pageSeo, origin: ORIGIN, contactFlash: null, ...props, ...extra } });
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

await test('social images: eight 1200×630 OG JPEGs under 300 KB, hero and photo WebPs', () => {
    const ogFiles = readdirSync(readRepoFile(IMAGES)).filter((file) => /^og-.*\.jpg$/.test(file));
    assert.deepEqual(ogFiles.sort(), [
        'og-blog.jpg',
        'og-clientes.jpg',
        'og-contato.jpg',
        'og-empresa.jpg',
        'og-home.jpg',
        'og-produtos.jpg',
        'og-seguranca.jpg',
        'og-solucoes.jpg',
    ]);
    for (const file of ogFiles) {
        const path = readRepoFile(`${IMAGES}/${file}`);
        assert.deepEqual(jpegSize(readFileSync(path)), { width: 1200, height: 630 }, file);
        assert.ok(statSync(path).size < MAX_OG_BYTES, `${file} is ${statSync(path).size} bytes`);
    }
    const webps = ['hero-themis-800', 'hero-themis-1440', ...PHOTOS].map((name) => `${name}.webp`);
    for (const file of webps) {
        const bytes = readFileSync(readRepoFile(`${IMAGES}/${file}`));
        assert.equal(bytes.subarray(8, 12).toString(), 'WEBP', file);
        assert.ok(bytes.length < 400 * 1024, `${file} is ${bytes.length} bytes`);
    }
    const avifs = ['hero-themis-960', 'hero-themis-1920', ...PHOTOS.flatMap((name) => [`${name}-800`, `${name}-1600`])];
    for (const name of avifs) {
        const bytes = readFileSync(readRepoFile(`${IMAGES}/${name}.avif`));
        assert.equal(bytes.subarray(4, 12).toString(), 'ftypavif', name);
        assert.ok(bytes.length < 400 * 1024, `${name}.avif is ${bytes.length} bytes`);
    }
    const notices = readFileSync(readRepoFile('THIRD_PARTY_NOTICES'), 'utf8');
    for (const name of PHOTOS)
        assert.ok(notices.includes(`${name}.webp`), `${name} is credited in THIRD_PARTY_NOTICES`);
});

await test('product screens: two AVIF widths, a WebP fallback, the declared size and a byte budget', () => {
    const used = new Set();
    for (const [id, screen] of Object.entries(SCREENS)) {
        // Full windows may weigh more than crops (issue #431).
        const limit = (screen.name === 'inicio' ? 160 : 100) * 1024;
        for (const file of checkShot(screen, limit)) used.add(file);
        for (const file of screen.phone ? checkShot(screen.phone, 90 * 1024) : []) used.add(file);
        const file = `screen-${screen.name}.webp`;
        const size = webpSize(readFileSync(readRepoFile(`${IMAGES}/${file}`)));
        assert.deepEqual(size, { width: screen.width, height: screen.height }, id);
        used.add(file);
        assert.ok(screen.alt.length > 40 && screen.title.length > 3, `${id} is described`);
    }
    const byName = (a, b) => a.localeCompare(b);
    const onDisk = readdirSync(readRepoFile(IMAGES)).filter((file) => file.startsWith('screen-'));
    assert.deepEqual(onDisk.sort(byName), [...used].sort(byName), 'no unused or missing screen file');
});

await test('product screens: captioned as fictitious data, exposed to assistive technology, lazy', async () => {
    for (const name of PAGE_NAMES) {
        const view = await render(name);
        for (const screen of screensIn(view.container)) {
            assert.ok(screen.caption.includes('Dados fictícios'), `${name}/${screen.src}`);
            assert.equal(screen.hidden, false, `${screen.src} is not hidden`);
            assert.equal(screen.controls, 0, `${screen.src} has no controls`);
            assert.equal(screen.loading, screen.src === 'inicio' ? 'eager' : 'lazy', screen.src);
        }
    }
});

await test('JSON-LD builders: valid schema.org graph, pt-BR, absolute https URLs only', () => {
    for (const [faqs, pageSeo] of [
        [HOME_FAQ, PAGES.Home.seo],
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
    assert.equal(seo.absoluteUrl('https://actaz.com.br/', '/solucoes'), 'https://actaz.com.br/solucoes');
    assert.equal(seo.absoluteUrl(ORIGIN, 'https://cdn.example/x.jpg'), 'https://cdn.example/x.jpg');
});

for (const name of PAGE_NAMES) {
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
        assert.ok(root.querySelector('footer nav[aria-label="Produtos"]'));
        assert.ok(root.querySelector('a[href="#conteudo"]'), 'skip link');
        assert.ok(root.querySelector('footer').textContent.includes('Não presta serviços jurídicos'));
        assert.equal(root.querySelector('main').querySelector('[data-glass]'), null, 'no glass in content');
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
    });
}

for (const name of PAGE_NAMES) {
    await test(`Marketing/${name}: active menu entry, no placeholders, no dead links, images described`, async () => {
        const view = await render(name);
        const header = view.container.querySelector('header[data-marketing="header"]');
        const active = [...header.querySelectorAll('nav[aria-label="Navegação principal"] [data-active="true"]')];
        assert.deepEqual(
            active.map((item) => item.textContent.trim()),
            PAGES[name].active ? [PAGES[name].active] : [],
        );
        const logo = header.querySelector('a[aria-label="ActaZ, página inicial"]');
        assert.equal(logo.getAttribute('aria-current'), name === 'Home' ? 'page' : null);
        const text = ['header', 'main', 'footer'].map((tag) => view.container.querySelector(tag).textContent).join(' ');
        assert.doesNotMatch(text, /\[[^\]]{3,}\]/, 'no bracketed placeholder text');
        assert.doesNotMatch(text, /lorem ipsum|a definir pela diretoria|Espaço reservado/i);
        for (const anchor of view.container.querySelectorAll('a')) {
            const href = anchor.getAttribute('href');
            assert.ok(href && href !== '#' && !href.startsWith('javascript:'), `dead link on ${name}: ${href}`);
            assert.doesNotMatch(href, /linkedin|instagram|youtube/);
        }
        for (const image of view.container.querySelectorAll('img')) {
            assert.ok(image.getAttribute('alt')?.length > 5, `${image.getAttribute('src')} needs pt-BR alt text`);
            assert.ok(image.getAttribute('width') && image.getAttribute('height'), 'intrinsic size');
            assert.equal(image.getAttribute('decoding'), 'async');
            assert.match(image.getAttribute('src'), /^\/images\/marketing\/[\w-]+\.webp$/);
            assert.ok(existsSync(readRepoFile(`public${image.getAttribute('src')}`)), image.getAttribute('src'));
        }
    });
}

await test('every internal link points to a real route and every #anchor exists on its page', async () => {
    const routes = Object.fromEntries(Object.entries(PAGES).map(([name, page]) => [page.url, name]));
    for (const post of blog.POSTS) routes[`/blog/${post.slug}`] = 'BlogPost';
    const ids = {};
    for (const name of PAGE_NAMES) {
        const view = await render(name);
        ids[PAGES[name].url] = new Set([...view.container.querySelectorAll('[id]')].map((node) => node.id));
    }
    const hrefs = [
        ...NAV_ITEMS.flatMap((item) => [item.href, ...(item.columns ?? []).flatMap((c) => c.links.map((l) => l.href))]),
        ...FOOTER_GROUPS.flatMap((group) => group.links.map((link) => link.href)),
    ].filter(Boolean);
    for (const name of PAGE_NAMES) {
        const view = await render(name);
        for (const anchor of view.container.querySelectorAll('a[href]')) hrefs.push(anchor.getAttribute('href'));
    }
    assert.ok(hrefs.length > 150);
    for (const href of hrefs) {
        assert.notEqual(href, '/login', 'the site has no login link: each firm signs in on its own address');
        const [path, hash] = href.split('#');
        if (!path) {
            assert.ok(
                Object.values(ids).some((set) => set.has(hash)),
                `#${hash}`,
            );
            continue;
        }
        assert.ok(routes[path], `unknown route ${href}`);
        if (hash) assert.ok(ids[path].has(hash), `${href}: no element with id "${hash}"`);
    }
});

await test('Home: four-tab module switcher moves focus and selection by keyboard', async () => {
    const view = await render('Home');
    const tabs = [...view.container.querySelectorAll('[role="tablist"][aria-label="Módulos do ActaZ"] [role="tab"]')];
    assert.deepEqual(
        tabs.map((tab) => tab.querySelector('span').textContent),
        ['Prazos', 'CRM jurídico', 'Financeiro', 'Agentes de IA'],
    );
    assert.deepEqual(
        tabs.map((tab) => tab.tabIndex),
        [0, -1, -1, -1],
        'roving tabindex',
    );
    tabs[0].focus();
    await act(() => key(tabs[0], 'ArrowDown'));
    assert.equal(tabs[1].getAttribute('aria-selected'), 'true');
    assert.equal(document.activeElement, tabs[1]);
    const panel = document.getElementById(tabs[1].getAttribute('aria-controls'));
    assert.equal(panel.hidden, false);
    assert.ok(panel.textContent.includes('Funil de atendimento'));
    assert.ok(panel.textContent.includes('Dados fictícios'));
    assert.deepEqual(
        screensIn(panel).map((screen) => screen.src),
        ['funil'],
    );
    await act(() => key(tabs[1], 'End'));
    assert.equal(tabs[3].getAttribute('aria-selected'), 'true');
    assert.equal(view.container.querySelectorAll('[role="tabpanel"]:not([hidden])').length, 1);
    await act(() => key(tabs[3], 'ArrowRight'));
    assert.equal(tabs[0].getAttribute('aria-selected'), 'true', 'wraps around');
});

await test('Home: hero keeps the h1 and the "Solicitar demonstração" CTA goes to /contato', async () => {
    const view = await render('Home');
    assert.equal(view.container.querySelector('h1').textContent, 'Rigor de cartório, fluidez de software moderno.');
    const demo = [...view.container.querySelectorAll('main a')].filter(
        (a) => a.textContent === 'Solicitar demonstração',
    );
    assert.ok(demo.length >= 1);
    for (const link of demo) assert.equal(link.getAttribute('href'), '/contato');
    assert.ok(view.container.querySelector('header[data-tone="clear"]'), 'transparent header over the photo hero');
    assert.ok(view.container.querySelector('.mk-hero-themis'));
    const hero = view.container.querySelector('.mk-hero-themis img');
    assert.equal(hero.getAttribute('src'), '/images/marketing/screen-inicio.webp');
    assert.equal(hero.getAttribute('fetchpriority'), 'high');
});

await test('Solucoes: area tabs switch and plans show "Preço sob consulta" without any price', async () => {
    const view = await render('Solucoes');
    assert.equal(view.container.querySelectorAll('main li').length > 0, true);
    assert.equal((view.container.textContent.match(/Preço sob consulta/g) ?? []).length, 3);
    assert.doesNotMatch(view.container.querySelector('#porte').textContent, /R\$\s*\d/);
    const tabs = [...view.container.querySelectorAll('[role="tablist"][aria-label="Áreas de atuação"] [role="tab"]')];
    assert.equal(tabs.length, 4);
    tabs[0].focus();
    await act(() => key(tabs[0], 'ArrowDown'));
    const panel = document.getElementById(tabs[1].getAttribute('aria-controls'));
    assert.deepEqual(
        screensIn(panel).map((screen) => screen.src),
        ['trabalhista'],
    );
});

await test('Produtos: seven modules, sides alternate, each with its real screen and anchors exist', async () => {
    const view = await render('Produtos');
    const sections = [...view.container.querySelectorAll('main section[id]')].filter((node) =>
        node.querySelector('h2'),
    );
    const modules = sections.filter((node) => node.id !== 'integracoes');
    assert.deepEqual(
        modules.map((node) => node.id),
        ['juridico', 'crm', 'financeiro', 'agentes', 'cofre', 'peticionamento', 'portal'],
    );
    const directions = modules.map((node) => node.firstElementChild.className.includes('lg:flex-row-reverse'));
    assert.deepEqual(directions, [false, true, false, true, false, true, false]);
    assert.deepEqual(
        [...modules, sections.find((node) => node.id === 'integracoes')].map((node) =>
            screensIn(node).map((screen) => screen.src),
        ),
        [
            ['calculo'],
            ['funil'],
            ['fluxo'],
            ['plano', 'resposta'],
            ['documentos'],
            ['peticao'],
            ['portal', 'portal-celular'],
            ['integracoes'],
        ],
    );
    const jump = [...view.container.querySelectorAll('nav[aria-label="Produtos nesta página"] a')];
    assert.equal(jump.length, 7);
    assert.equal(view.container.querySelectorAll('#integracoes li').length, 6);
});

await test('Seguranca: the sealed-case screen is shown and the AI step claims only what is redacted', async () => {
    const view = await render('Seguranca');
    assert.deepEqual(
        screensIn(view.container).map((screen) => screen.src),
        ['sigilo'],
    );
    const text = view.container.querySelector('main').textContent;
    assert.doesNotMatch(text, /nomes, contatos e endereços removidos/);
    assert.ok(text.includes('nomes e endereços permanecem'));
});

await test('Clientes and Empresa: no invented logos or placeholders', async () => {
    const clientes = await render('Clientes');
    assert.ok(clientes.container.textContent.includes('Escritórios fundadores'));
    assert.ok(!clientes.container.textContent.includes('Condições de lançamento'));
    assert.equal(clientes.container.querySelector('main a[href="/contato"]').textContent, 'Quero participar');

    const empresa = await render('Empresa');
    assert.equal(empresa.container.querySelectorAll('#demonstracao form').length, 1, 'demo form, as designed');
    assert.equal(empresa.container.querySelectorAll('main ol li').length, 12);
    assert.doesNotMatch(empresa.container.textContent, /Ver vagas|kit de imprensa|E-MAIL DE IMPRENSA/i);
    assert.ok(empresa.container.querySelector('#carreiras a[href="/contato"]'));
});

await test('Home FAQ: visible questions match the FAQPage JSON-LD word for word', async () => {
    const view = await render('Home');
    const visible = [...view.container.querySelectorAll('details')].map((item) => ({
        question: item.querySelector('summary span').textContent,
        answer: item.querySelector('p').textContent,
    }));
    assert.deepEqual(visible, HOME_FAQ);
    const faqNode = jsonLdGraph().find((node) => node['@type'] === 'FAQPage');
    assert.deepEqual(
        faqNode.mainEntity.map((q) => ({ question: q.name, answer: q.acceptedAnswer.text })),
        visible,
    );
    await render('Seguranca');
    assert.ok(!jsonLdGraph().some((node) => node['@type'] === 'FAQPage'), 'no FAQPage without a FAQ');
});

await test('mega menu: disclosure buttons, Escape closes and returns focus, outside click closes', async () => {
    const view = await render('Seguranca');
    const header = view.container.querySelector('header');
    const button = header.querySelector('button[data-menu-button="produtos"]');
    const panel = document.getElementById(button.getAttribute('aria-controls'));
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    assert.equal(panel.hidden, true);
    assert.ok(panel.querySelector('a[href="/produtos#cofre"]'), 'links stay in the DOM while hidden');
    await act(() => button.click());
    assert.equal(button.getAttribute('aria-expanded'), 'true');
    assert.equal(panel.hidden, false);
    assert.equal(header.querySelectorAll('[role="menu"], [role="menuitem"]').length, 0, 'disclosure, not ARIA menu');
    const other = header.querySelector('button[data-menu-button="solucoes"]');
    await act(() => other.click());
    assert.equal(button.getAttribute('aria-expanded'), 'false', 'one panel at a time');
    assert.equal(other.getAttribute('aria-expanded'), 'true');
    panel.ownerDocument.getElementById(other.getAttribute('aria-controls')).querySelector('a').focus();
    await act(() => key(document.activeElement, 'Escape'));
    assert.equal(other.getAttribute('aria-expanded'), 'false');
    assert.equal(document.activeElement, other, 'focus returns to the button');
    await act(() => other.click());
    await act(() => document.body.dispatchEvent(new window.Event('pointerdown', { bubbles: true })));
    assert.equal(other.getAttribute('aria-expanded'), 'false', 'outside pointer closes');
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
    assert.ok(drawer.querySelector('a[href="/contato"]'));
    assert.equal(drawer.querySelectorAll('a[href="/login"]').length, 0, 'no login link in the drawer');
    assert.ok(drawer.querySelector('a[href="/clientes"]') && drawer.querySelector('a[href="/produtos#cofre"]'));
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
    assert.equal(document.querySelectorAll('form').length, 1, 'one form on the page');
});

await test('brand: marketing styles live in marketing.css, never in app.css', () => {
    const marketing = readFileSync(readRepoFile('resources/css/marketing.css'), 'utf8');
    const app = readFileSync(readRepoFile('resources/css/app.css'), 'utf8');
    for (const token of ['#0f3d33', '#12322c', '#10231d', '#f2f4ef', '#c6f05c', '#1f7a4f']) {
        assert.ok(marketing.includes(token), `${token} defined in marketing.css`);
    }
    assert.doesNotMatch(app, /--mk-|\.mk-/);
    const layout = readFileSync(readRepoFile('resources/js/layouts/MarketingLayout.tsx'), 'utf8');
    assert.match(layout, /import '\.\.\/\.\.\/css\/marketing\.css'/);
    assert.match(layout, /data-ui-app/);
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
        readdirSync(readRepoFile(dir), { recursive: true, encoding: 'utf8' })
            .filter((file) => /\.tsx?$/.test(file))
            .map((file) => readFileSync(readRepoFile(`${dir}/${file}`), 'utf8')),
    );
    files.push(readFileSync(readRepoFile('resources/js/layouts/MarketingLayout.tsx'), 'utf8'));
    for (const source of files) {
        assert.doesNotMatch(source, palette);
        assert.doesNotMatch(source, /@\/components\/site|components\/site\/|pages\/Site\//, 'never imports Site/*');
        assert.doesNotMatch(source, /without_ssr|localStorage/, 'SSR is never disabled');
    }
});

await test('Marketing head: icon, touch icon and manifest links resolve to real files', async () => {
    await render('Home');
    const hrefs = {
        svg: document.querySelector('link[rel="icon"][type="image/svg+xml"]')?.getAttribute('href'),
        ico: document.querySelector('link[rel="icon"][sizes="32x32"]')?.getAttribute('href'),
        touch: document.querySelector('link[rel="apple-touch-icon"][sizes="180x180"]')?.getAttribute('href'),
        manifest: document.querySelector('link[rel="manifest"]')?.getAttribute('href'),
    };
    assert.deepEqual(hrefs, {
        svg: `${ORIGIN}/favicon.svg`,
        ico: `${ORIGIN}/favicon.ico`,
        touch: `${ORIGIN}/apple-touch-icon.png`,
        manifest: `${ORIGIN}/site.webmanifest`,
    });
    for (const href of Object.values(hrefs)) {
        assert.ok(existsSync(`public${href.replace(ORIGIN, '')}`), `${href} exists in public/`);
    }
    assert.doesNotMatch(document.head.innerHTML, /undefined/, 'no undefined attributes');
    assert.equal(document.querySelector('meta[name="keywords"]'), null, 'no meta keywords');
    const manifest = JSON.parse(readFileSync('public/site.webmanifest', 'utf8'));
    assert.equal(manifest.name, 'ActaZ');
    assert.equal(manifest.lang, 'pt-BR');
    assert.equal(manifest.theme_color.toLowerCase(), '#12322c');
    for (const icon of manifest.icons) assert.ok(existsSync(`public${icon.src}`), icon.src);
});

await test('Marketing head: google-site-verification is emitted only when the server sends a token', async () => {
    await render('Home');
    assert.equal(document.querySelector('meta[name="google-site-verification"]'), null);
    const base = PAGES.Home.seo;
    await render('Home', { seo: { ...base, googleSiteVerification: 'token-abc_123' } });
    assert.equal(metaContent('meta[name="google-site-verification"]'), 'token-abc_123');
});

await test('Per-page share images exist as progressive 1200x630 JPEGs under 300 KB', () => {
    for (const name of ['home', 'produtos', 'solucoes', 'clientes', 'seguranca', 'blog', 'empresa', 'contato']) {
        const path = `public/images/marketing/og-${name}.jpg`;
        const bytes = readFileSync(path);
        assert.ok(bytes.length < 300_000, `${path} is ${bytes.length} bytes`);
        assert.ok(bytes.includes(Buffer.from([0xff, 0xc2])), `${path} is progressive`);
    }
});

await test('Blog: every article is listed and linked; search and topic filter narrow the list', async () => {
    const view = await render('Blog');
    const main = view.container.querySelector('main');
    // Counts, not nodes: a failed assertion on a DOM node makes Node print the whole tree.
    const links = () =>
        new Set([...main.querySelectorAll('#artigos a[href^="/blog/"]')].map((a) => a.getAttribute('href')));
    assert.equal(links().size, blog.POSTS.length);
    assert.equal(main.querySelectorAll('form').length, 0, 'no newsletter form');
    assert.doesNotMatch(main.textContent, /Em breve/);

    const chips = [...main.querySelectorAll('button[aria-pressed]')];
    assert.equal(chips.length, blog.TOPICS.length);
    assert.equal(chips[0].getAttribute('aria-pressed'), 'true');
    const lgpd = chips.find((chip) => chip.textContent === 'LGPD');
    await act(() => lgpd.click());
    assert.equal(lgpd.getAttribute('aria-pressed'), 'true');
    assert.equal(links().size, 1);
    assert.equal(main.querySelector('[role="status"]').textContent, '');
});

await test('Blog data: unique slugs and anchors, ISO dates, and blog.rs lists the same posts', () => {
    const rust = readFileSync(readRepoFile('src/http/handlers/marketing/blog.rs'), 'utf8');
    const rustSlugs = [...rust.matchAll(/slug: "([^"]+)"/g)].map((match) => match[1]);
    assert.deepEqual(
        rustSlugs,
        blog.POSTS.map((post) => post.slug),
    );
    for (const post of blog.POSTS) {
        assert.match(post.slug, /^[a-z0-9]+(-[a-z0-9]+)*$/);
        assert.match(post.publishedAt, /^\d{4}-\d{2}-\d{2}$/);
        assert.ok(rust.includes(`title: "${post.title}"`), `${post.slug}: title differs in blog.rs`);
        assert.ok(rust.includes(`description: "${post.lead}"`), `${post.slug}: description differs in blog.rs`);
        assert.ok(
            post.lead.length >= 110 && post.lead.length <= 170,
            `${post.slug}: lead is ${post.lead.length} characters`,
        );
        const ids = post.body.filter((block) => block.kind === 'h2').map((block) => block.id);
        assert.ok(ids.length >= 3, `${post.slug} has sections`);
        assert.equal(new Set(ids).size, ids.length, `${post.slug}: duplicate anchors`);
        assert.ok(blog.readingMinutes(post) >= 2, `${post.slug} is long enough to read`);
        assert.equal(blog.relatedPosts(post).includes(post), false);
    }
    assert.equal(blog.formatPostDate('2026-12-21'), '21 de dezembro de 2026');
});

await test('BlogPost: article, index of sections, related posts and BlogPosting JSON-LD', async () => {
    const view = await render('BlogPost');
    const article = view.container.querySelector('article');
    assert.equal(article.querySelectorAll('h1').length, 1);
    assert.equal(article.querySelector('h1').textContent, FIRST_POST.title);
    assert.equal(article.querySelector('time').getAttribute('datetime'), FIRST_POST.publishedAt);
    const toc = [...article.querySelectorAll('nav[aria-label="Neste artigo"] a')].map((a) => a.getAttribute('href'));
    assert.ok(toc.length >= 3);
    for (const href of toc) assert.equal(article.querySelectorAll(`h2${href}`).length, 1, href);
    assert.equal(
        view.container.querySelectorAll('#mais-artigos ~ ul a, [aria-labelledby="mais-artigos"] ul a').length,
        3,
    );
    const posting = jsonLdGraph().find((node) => node['@type'] === 'BlogPosting');
    assert.equal(posting.headline, FIRST_POST.title);
    assert.equal(posting.datePublished, FIRST_POST.publishedAt);
    assert.equal(posting.url, `${ORIGIN}/blog/${FIRST_POST.slug}`);
});
