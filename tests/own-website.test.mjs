// Draws every page of the website for three firms, with the props that the server sent (#495, ADR 0091): the demo firm,
// a firm with its own content, and a firm with nothing but its name. The Rust test `own_website::walk` keeps the props
// in tests/fixtures/own-website/pages.json up to date.
import assert from 'node:assert/strict';
import { globSync, readFileSync } from 'node:fs';
import { after, before, describe, test } from 'node:test';

const root = new URL('../', import.meta.url).pathname;
const fixture = JSON.parse(readFileSync(`${root}tests/fixtures/own-website/pages.json`, 'utf8'));

/** Words and claims of the demo firm, with the way they are written on its pages. */
const DEMO_WORDS = [
    'gammaro',
    'gonçalves',
    'haddad',
    'letícia',
    '97272',
    'ibirapuera',
    'clover',
    'entregando exelência',
    'eficácia comprovada',
    'preços transparentes',
    'nossos valores',
    'referência em direito empresarial',
    'instauração de sindicância',
    'personalizadas para empresas',
    'team-',
    'expert-',
    'logo.png',
];
const OWN_WORDS = ['moura', 'tavares', '97777', 'jatobá', '54321', '10h-17h'];

let vite;
let draw;

async function drawAll(name) {
    const pages = new Map();
    for (const page of fixture[name]) pages.set(page.path, await draw(page));
    return pages;
}

const found = (words, html) => words.filter((word) => html.toLowerCase().includes(word));

await test('the fixture holds every page of the website', () => {
    const files = globSync('resources/js/pages/Site/**/*.tsx', { cwd: root });
    const components = files.map((file) => file.replace('resources/js/pages/', '').replace('.tsx', ''));
    const drawn = Object.values(fixture).flatMap((pages) => pages.map(({ component }) => component));
    assert.deepEqual(new Set(drawn), new Set(components));
});

await describe('the drawn pages', () => {
    before(async () => {
        const { createServer } = await import('vite');
        vite = await createServer({
            configFile: false,
            root,
            server: { middlewareMode: true, watch: null, ws: false },
            oxc: { jsx: { runtime: 'automatic' } },
            logLevel: 'error',
        });
        const { createElement } = await import('react');
        const { renderToStaticMarkup } = await import('react-dom/server');
        const { createInertiaApp } = await import('@inertiajs/react');
        draw = async ({ path, component, props }) => {
            const { default: Page } = await vite.ssrLoadModule(`/resources/js/pages/${component}.tsx`);
            const { head, body } = await createInertiaApp({
                page: { component, props: { ...props, copyrightYear: 2027, errors: {} }, url: path, version: null },
                render: renderToStaticMarkup,
                resolve: () => Page,
                setup: ({ App, props: appProps }) => createElement(App, appProps),
            });
            // The props are in the page as JSON as well; the Rust walk searches them. Here only what is drawn counts.
            return [...head, body.replace(/<script data-page[^]*?<\/script>|data-page="[^"]*"/g, '')].join('\n');
        };
    });

    after(() => vite?.close());

    void test('no page shows a word, a claim or a picture of another firm', async () => {
        const [demo, own, bare] = [await drawAll('demo'), await drawAll('own'), await drawAll('bare')];
        // The controls: the same search finds each word on the pages of its own firm.
        assert.deepEqual(found(DEMO_WORDS, [...demo.values()].join('\n')), DEMO_WORDS);
        assert.deepEqual(found(OWN_WORDS, [...own.values()].join('\n')), OWN_WORDS);
        for (const pages of [own, bare]) {
            for (const [path, html] of pages) assert.deepEqual(found(DEMO_WORDS, html), [], path);
        }
        for (const [path, html] of demo) assert.deepEqual(found(OWN_WORDS, html), [], path);
    });

    void test('every page of a firm carries its name in the title, the header and the footer', async () => {
        for (const [name, title] of [
            ['own', 'Moura &amp; Tavares Advocacia'],
            ['bare', 'Escritório Recém Criado'],
        ]) {
            for (const [path, html] of await drawAll(name)) {
                assert.match(html, new RegExp(`<title[^>]*>[^<]+\\| ${title}</title>`), path);
                assert.match(html, new RegExp(`<header[^]*${title}[^]*</header>`), path);
                assert.match(html, new RegExp(`<footer[^]*${title}[^]*</footer>`), path);
                assert.match(html, /<link rel="icon" type="image\/svg\+xml" href="\/site-assets\/icone\.svg"/, path);
                assert.equal(html.match(/<h1/g)?.length, 1, `${path} has one main heading`);
            }
        }
    });

    void test('a firm without data has no empty places, no map and no links to pages that do not exist', async () => {
        const pages = await drawAll('bare');
        for (const [path, html] of pages) {
            assert.doesNotMatch(html, /undefined|null|\[object|tel:|mailto:|maps\.google|mapa do Google/, path);
            for (const [, href] of html.matchAll(/<a[^>]*href="(\/[^"]*)"/g)) {
                assert.ok(pages.has(href) || href === '/portal/entrar', `${path} links to ${href}`);
            }
        }
    });

    void test('without a published contact, the privacy notice points to the one that the person has', async () => {
        const html = await draw(fixture.bare.find(({ path }) => path === '/privacidade'));
        assert.match(html, /Use o contato que você já tem com o escritório\./);
    });

    void test('the privacy notice says why the IP address and browser are kept, how long, and how to object', async () => {
        const off = { ...fixture.bare[0].props.site, enabled: false };
        const [own, bare] = ['own', 'bare'].map((name) => fixture[name].find(({ path }) => path === '/privacidade'));
        for (const page of [own, bare, { ...own, props: { ...own.props, site: off, publicIdentity: null } }]) {
            const text = (await draw(page)).replace(/<[^>]*>|<!-- -->/g, '');
            assert.match(text, /Quando você marca uma autorização opcional[^.]*o endereço IP/);
            assert.match(text, /proteção contra robôs e fraudes e a auditoria técnica/);
            assert.match(
                text,
                /legítimo interesse do escritório \(LGPD, art\. 7º, IX, e art\. 10\), e não o seu consentimento/,
            );
            assert.match(text, /apagados seis meses depois do envio; o registro da autorização permanece/);
            assert.match(text, /se opor a esse uso se entender que ele descumpre a LGPD \(art\. 18, § 2º\)/);
            assert.match(text, /apagado no máximo cerca de um dia depois que a sessão expira/);
            assert.doesNotMatch(text, /a data, o canal, o endereço IP/);
        }
    });

    void test('the demo website keeps its eight areas in their order, and the booking sorts them by title', async () => {
        const areas = [
            'Direito Empresarial',
            'Direito do Trabalho',
            'Direito Tributário',
            'Direito Societário',
            'Recuperação Judicial e Falência',
            'Direito do Consumidor',
            'Direito Imobiliário',
            'Direito Administrativo',
        ];
        const page = async (wanted) => draw(fixture.demo.find(({ path }) => path === wanted));
        const linked = [...(await page('/atuacao')).matchAll(/href="\/atuacao\/[^"]+"[^>]*>(.*?)<\/a>/g)];
        const titles = linked.map(([, html]) => html.replace(/<[^>]*>/g, '').trim());
        const shown = titles.filter((title) => areas.includes(title));
        assert.deepEqual(shown, [...areas, ...areas.slice(0, 4)], 'the page, then the footer with the first four');
        const options = [...(await page('/agendamento')).matchAll(/<option value="[^"]+">([^<]*)<\/option>/g)];
        assert.deepEqual(
            options.map(([, title]) => title).filter((title) => areas.includes(title) || title === 'Outro assunto'),
            [
                'Direito Administrativo',
                'Direito do Consumidor',
                'Direito do Trabalho',
                'Direito Empresarial',
                'Direito Imobiliário',
                'Direito Societário',
                'Direito Tributário',
                'Recuperação Judicial e Falência',
                'Outro assunto',
            ],
        );
    });

    void test('with the website off, the privacy notice stands on its own', async () => {
        const privacy = fixture.own.find(({ path }) => path === '/privacidade');
        const site = { ...fixture.bare[0].props.site, name: privacy.props.site.name, enabled: false };
        const html = await draw({ ...privacy, props: { ...privacy.props, site, publicIdentity: null } });
        const links = [...html.matchAll(/<a[^>]*href="(\/[^"]*)"/g)].map(([, href]) => href);
        assert.deepEqual(new Set(links), new Set(['/login', '/portal/entrar']));
        assert.match(html, /noindex, nofollow/);
        assert.match(html, /estão desligados/);
        assert.doesNotMatch(html, /Abrir assistente/);
    });
});

/** The demo firm is data of the demo seeder and a design of its own. Nothing else in the product may name it. */
await test('only the files of the demo firm name it', () => {
    const allowed = [
        'resources/js/pages/Site/Home.tsx',
        'resources/js/pages/Site/Office.tsx',
        'resources/js/pages/Site/PracticeArea.tsx',
        // The slug and the accounts of the demo firm; no visitor sees them.
        'src/config/site.rs',
        'src/models/firm.rs',
        'src/services/demo_account_check.rs',
    ];
    const files = globSync(['src/**/*.rs', 'resources/{js,css,views}/**/*.*', 'public/*.{txt,html,webmanifest,svg}'], {
        cwd: root,
    });
    assert.ok(files.length > 1000);
    const naming = files.filter((file) =>
        /gammaro|97272|ibirapuera|haddad|letícia silveira/i.test(readFileSync(`${root}${file}`, 'utf8')),
    );
    assert.deepEqual(naming.sort(), allowed.sort());
});
