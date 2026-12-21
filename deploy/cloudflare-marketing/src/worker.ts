// actaz.com.br marketing site on Cloudflare Workers (#383).
// Serves pages exported by scripts/export.mjs, answers Inertia visits with the page JSON,
// and stores demo requests from /contato-comercial in D1.
import { THANK_YOU, CONSENT_TEXT_VERSION, type ContactInput, inquiryFrom, isBot, validate } from './contact';
import site from './site.generated.json';

type Fetcher = { fetch(request: Request | string): Promise<Response> };
type D1 = { prepare(sql: string): { bind(...values: unknown[]): { run(): Promise<unknown> } } };
type RateLimiter = { limit(options: { key: string }): Promise<{ success: boolean }> };
type Env = { ASSETS: Fetcher; DB: D1; CONTACT_LIMITER: RateLimiter };
type PageObject = { url: string; props: Record<string, unknown> } & Record<string, unknown>;

const SITE = site as {
    origin: string;
    version: string;
    pages: Record<string, string>;
    redirects: Record<string, { to: string; status: number }>;
};
const CONTACT_ENDPOINT = '/contato-comercial';
const SECURITY_HEADERS: Record<string, string> = {
    'X-Frame-Options': 'SAMEORIGIN',
    'X-Content-Type-Options': 'nosniff',
    'Referrer-Policy': 'strict-origin-when-cross-origin',
    'Strict-Transport-Security': 'max-age=31536000; includeSubDomains',
    'Permissions-Policy': 'camera=(), microphone=(), geolocation=()',
};

function withHeaders(response: Response, extra: Record<string, string> = {}): Response {
    const result = new Response(response.body, response);
    for (const [name, value] of Object.entries({ ...SECURITY_HEADERS, ...extra })) result.headers.set(name, value);
    return result;
}

function inertiaJson(page: PageObject, status = 200): Response {
    const headers = { 'Content-Type': 'application/json', 'X-Inertia': 'true', Vary: 'X-Inertia' };
    return withHeaders(new Response(JSON.stringify(page), { status, headers }));
}

async function loadPage(env: Env, origin: string, name: string): Promise<PageObject> {
    const response = await env.ASSETS.fetch(`${origin}/__inertia/${name}.json`);
    return (await response.json()) as PageObject;
}

async function inertiaVisit(request: Request, env: Env, url: URL): Promise<Response> {
    const version = request.headers.get('X-Inertia-Version');
    if (request.method === 'GET' && version && version !== SITE.version) {
        return new Response(null, { status: 409, headers: { 'X-Inertia-Location': url.href } });
    }
    const name = SITE.pages[url.pathname];
    const page = await loadPage(env, url.origin, name ?? '404');
    return inertiaJson(page, name ? 200 : 404);
}

async function readInput(request: Request): Promise<ContactInput> {
    const type = request.headers.get('Content-Type') ?? '';
    if (type.includes('application/json')) return ((await request.json()) ?? {}) as ContactInput;
    return Object.fromEntries((await request.formData()).entries()) as ContactInput;
}

async function store(env: Env, input: ContactInput): Promise<void> {
    const inquiry = inquiryFrom(input);
    const now = Math.floor(Date.now() / 1000);
    await env.DB.prepare(
        `INSERT INTO marketing_inquiries
            (name, email, phone, message, firm_name, team_size, consent_text_version, consented_at, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    )
        .bind(
            inquiry.name,
            inquiry.email,
            inquiry.phone,
            inquiry.message,
            inquiry.firm,
            inquiry.teamSize,
            CONSENT_TEXT_VERSION,
            now,
            now,
        )
        .run();
}

function sameOrigin(request: Request, url: URL): boolean {
    const origin = request.headers.get('Origin');
    return origin === null || origin === url.origin;
}

async function contactPage(env: Env, url: URL, props: Record<string, unknown>, path = '/contato'): Promise<Response> {
    const page = await loadPage(env, url.origin, SITE.pages[path]);
    return inertiaJson({ ...page, url: path, props: { ...page.props, ...props } });
}

/** The page the form was posted from (Contato or Empresa), so errors show next to the form. */
function formPath(request: Request, url: URL): string {
    const referer = URL.parse(request.headers.get('Referer') ?? '');
    return referer?.origin === url.origin && SITE.pages[referer.pathname] ? referer.pathname : '/contato';
}

async function submitContact(request: Request, env: Env, url: URL): Promise<Response> {
    if (!sameOrigin(request, url)) return withHeaders(new Response('Forbidden', { status: 403 }));
    const ip = request.headers.get('CF-Connecting-IP') ?? 'unknown';
    if (!(await env.CONTACT_LIMITER.limit({ key: ip })).success) {
        return withHeaders(new Response('Muitas tentativas. Tente novamente em um minuto.', { status: 429 }));
    }
    const input = await readInput(request);
    const errors = validate(input);
    const inertia = request.headers.has('X-Inertia');
    if (Object.keys(errors).length > 0) {
        if (inertia) return contactPage(env, url, { errors }, formPath(request, url));
        return withHeaders(new Response(Object.values(errors).join('\n'), { status: 422 }));
    }
    if (!isBot(input)) await store(env, input);
    if (!inertia) return withHeaders(Response.redirect(`${url.origin}/contato`, 303));
    return contactPage(env, url, { errors: {}, contactFlash: { status: 'sent', message: THANK_YOU } });
}

function staticCacheHeaders(pathname: string): Record<string, string> {
    return pathname.startsWith('/build/') ? { 'Cache-Control': 'public, max-age=31536000, immutable' } : {};
}

async function route(request: Request, env: Env, url: URL): Promise<Response> {
    if (url.hostname.startsWith('www.')) return Response.redirect(`${SITE.origin}${url.pathname}${url.search}`, 301);
    const redirect = SITE.redirects[url.pathname];
    if (redirect) return withHeaders(Response.redirect(`${url.origin}${redirect.to}${url.search}`, redirect.status));
    if (url.pathname === CONTACT_ENDPOINT && request.method === 'POST') return submitContact(request, env, url);
    if (request.method !== 'GET' && request.method !== 'HEAD') return withHeaders(new Response(null, { status: 405 }));
    if (request.headers.has('X-Inertia')) return inertiaVisit(request, env, url);
    const response = await env.ASSETS.fetch(request);
    return withHeaders(response, { ...staticCacheHeaders(url.pathname), Vary: 'X-Inertia' });
}

export default {
    fetch(request: Request, env: Env): Promise<Response> {
        return route(request, env, new URL(request.url));
    },
};
