#!/usr/bin/env node
// Export the actaz.com.br marketing pages from a running ActaZ app into static assets (#383).
//
// Run the app with production marketing settings first (see ../README.md), then:
//   node deploy/cloudflare-marketing/scripts/export.mjs
// Writes ../dist (static assets) and ../src/site.generated.json (Inertia version, pages, redirects).
import { request } from 'node:http';
import { cp, mkdir, rm, writeFile, readdir, readFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const DEPLOY = resolve(HERE, '..');
const REPO = resolve(DEPLOY, '../..');
const DIST = join(DEPLOY, 'dist');
const APP = process.env.EXPORT_APP_URL ?? 'http://127.0.0.1:18090';
const HOST = process.env.EXPORT_HOST ?? 'actaz.com.br';

const TEXT_FILES = ['/robots.txt', '/sitemap.xml', '/llms.txt'];
const REDIRECTS = ['/planos', '/recursos'];
const NOT_FOUND_PROBE = '/__actaz-export-404';
const LEAK = /127\.0\.0\.1|localhost|:1808\d|:1809\d/;

// node:http, because fetch() does not let us set the Host header.
function get(path, headers = {}) {
    return new Promise((done, fail) => {
        const req = request(APP + path, { headers: { Host: HOST, ...headers } }, (res) => {
            let body = '';
            res.setEncoding('utf8');
            res.on('data', (chunk) => (body += chunk));
            res.on('end', () => done({ status: res.statusCode, location: res.headers.location, body }));
        });
        req.on('error', fail);
        req.end();
    });
}

function pageObject(html) {
    const match = html.match(/<script data-page="app" type="application\/json">([\s\S]*?)<\/script>/);
    if (!match) throw new Error('No Inertia page object in HTML');
    return JSON.parse(match[1]);
}

function fileFor(path) {
    return path === '/' ? 'index' : path.slice(1);
}

async function exportPage(path, expectedStatus = 200) {
    const { status, body } = await get(path);
    if (status !== expectedStatus) throw new Error(`${path}: HTTP ${status}`);
    // Without the SSR server the app answers with an empty shell; never publish that.
    if (expectedStatus === 200 && !body.includes('data-marketing="root"'))
        throw new Error(`${path}: not server-rendered (is SSR up?)`);
    const page = pageObject(body);
    const name = expectedStatus === 404 ? '404' : fileFor(path);
    // Articles live one level down (blog/<slug>), so the folders may not exist yet.
    await mkdir(dirname(join(DIST, `${name}.html`)), { recursive: true });
    await mkdir(dirname(join(DIST, '__inertia', `${name}.json`)), { recursive: true });
    await writeFile(join(DIST, `${name}.html`), body);
    await writeFile(join(DIST, '__inertia', `${name}.json`), JSON.stringify(page));
    return { name, version: page.version };
}

async function exportText(path) {
    const { status, body } = await get(path);
    if (status !== 200) throw new Error(`${path}: HTTP ${status}`);
    await writeFile(join(DIST, path.slice(1)), body);
}

async function exportRedirect(path) {
    const { status, location } = await get(path);
    if (status < 300 || status > 399 || !location) throw new Error(`${path}: not a redirect`);
    return [path, { to: new URL(location, `https://${HOST}`).pathname, status }];
}

/** Every page the app lists in its sitemap, as paths: the fixed pages and one per blog article. */
async function sitemapPaths() {
    const { status, body } = await get('/sitemap.xml');
    if (status !== 200) throw new Error(`/sitemap.xml: HTTP ${status}`);
    const paths = [...body.matchAll(/<loc>([^<]+)<\/loc>/g)].map((match) => new URL(match[1]).pathname);
    if (paths.length === 0) throw new Error('The sitemap lists no page');
    return paths;
}

async function copyPublic() {
    for (const entry of await readdir(join(REPO, 'public'))) {
        if (entry === 'hot' || entry === 'index.php') continue;
        await cp(join(REPO, 'public', entry), join(DIST, entry), { recursive: true });
    }
}

async function assertNoLeaks(dir) {
    for (const entry of await readdir(dir, { withFileTypes: true, recursive: true })) {
        if (!entry.isFile() || !/\.(html|json|txt|xml)$/.test(entry.name)) continue;
        const file = join(entry.parentPath, entry.name);
        if (LEAK.test(await readFile(file, 'utf8'))) throw new Error(`Local URL leaked into ${file}`);
    }
}

async function main() {
    await rm(DIST, { recursive: true, force: true });
    await mkdir(join(DIST, '__inertia'), { recursive: true });
    await copyPublic();
    const pages = {};
    let version = null;
    const paths = await sitemapPaths();
    for (const path of paths) {
        const exported = await exportPage(path);
        pages[path] = exported.name;
        version = exported.version;
    }
    await exportPage(NOT_FOUND_PROBE, 404);
    for (const path of TEXT_FILES) await exportText(path);
    const redirects = Object.fromEntries(await Promise.all(REDIRECTS.map(exportRedirect)));
    await assertNoLeaks(DIST);
    const site = { origin: `https://${HOST}`, version, pages, redirects };
    await writeFile(join(DEPLOY, 'src', 'site.generated.json'), JSON.stringify(site, null, 4) + '\n');
    console.log(`Exported ${paths.length} pages (Inertia version ${version}) to ${DIST}`);
}

main().catch((error) => {
    console.error(error);
    process.exit(1);
});
