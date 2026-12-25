import { pdf, type PDFOptions } from '@pdfs/blood-pdf';

export interface Env {
    /** Shared with the app (`PDF_SERVICE_TOKEN`). Without it every request is refused. */
    PDF_SERVICE_TOKEN?: string;
}

/** The regular and bold face of the one font every page is set in (Liberation Serif). */
export interface Faces {
    regular: Uint8Array | ArrayBuffer;
    bold: Uint8Array | ArrayBuffer;
}

/** What the app sends. Margins are in millimetres. */
interface PageRequest {
    title: string;
    html: string;
    footer: string;
    margin: { top: number; right: number; bottom: number; left: number };
}

/** The app sends at most 512 KiB of page source; JSON escaping can add to it. */
const MAX_BODY = 1024 * 1024;

/** Answers with a PDF/A-2b file. Errors carry only a code, because engine messages may quote the document. */
export async function handle(request: Request, env: Env, faces: Faces): Promise<Response> {
    if (!(await authorized(request, env))) {
        return failure(401, 'unauthorized');
    }
    if (request.method !== 'POST' || new URL(request.url).pathname !== '/render') {
        return failure(404, 'not_found');
    }
    const body = await read(request);
    if (body === null) {
        return failure(413, 'too_large');
    }
    const page = pageRequest(body);
    if (!page) {
        return failure(422, 'invalid_request');
    }
    try {
        return new Response((await pdf(page.html, options(page, faces))) as Uint8Array<ArrayBuffer>, {
            headers: { 'content-type': 'application/pdf', 'cache-control': 'no-store' },
        });
    } catch {
        return failure(500, 'render_failed');
    }
}

/**
 * PDF/A needs every font in the file. A page or footer that names another family would be set in a standard PDF font,
 * which stops the render, so all three generic families are the serif.
 */
export function fonts({ regular, bold }: Faces): NonNullable<PDFOptions['fonts']> {
    return ['serif', 'sans-serif', 'monospace'].flatMap((family) => [
        // Functions, not bytes: only then do they take the place of the standard fonts.
        { family, data: () => regular },
        { family, weight: 700, data: () => bold },
    ]);
}

/**
 * No `assets`: nothing in a document may make this Worker load an address or a file. No `onWarning`: warnings quote the
 * characters of the document.
 */
function options(page: PageRequest, faces: Faces): PDFOptions {
    const { top, right, bottom, left } = page.margin;
    return {
        format: 'A4',
        margin: { top: `${top}mm`, right: `${right}mm`, bottom: `${bottom}mm`, left: `${left}mm` },
        printBackground: true,
        displayHeaderFooter: true,
        headerTemplate: '<span></span>',
        footerTemplate: page.footer,
        metadata: { title: page.title, creator: 'ActaZ', pdfa: '2b' },
        // Screen readers get the structure of the page: headings, paragraphs, tables.
        tagged: true,
        fonts: fonts(faces),
    };
}

/** The body as text, or null as soon as it is larger than MAX_BODY, whatever its headers say. */
async function read(request: Request): Promise<string | null> {
    const decoder = new TextDecoder();
    let size = 0;
    let text = '';
    for await (const chunk of request.body ?? []) {
        size += chunk.byteLength;
        if (size > MAX_BODY) {
            return null;
        }
        text += decoder.decode(chunk, { stream: true });
    }
    return text + decoder.decode();
}

function pageRequest(text: string): PageRequest | null {
    let body: unknown;
    try {
        body = JSON.parse(text);
    } catch {
        return null;
    }
    if (typeof body !== 'object' || body === null) {
        return null;
    }
    const { title, html, footer, margin } = body as Record<string, unknown>;
    if (typeof title !== 'string' || typeof html !== 'string' || typeof footer !== 'string') {
        return null;
    }
    if (typeof margin !== 'object' || margin === null) {
        return null;
    }
    const { top, right, bottom, left } = margin as Record<string, unknown>;
    if (!isMargin(top) || !isMargin(right) || !isMargin(bottom) || !isMargin(left)) {
        return null;
    }
    return { title, html, footer, margin: { top, right, bottom, left } };
}

function isMargin(value: unknown): value is number {
    return typeof value === 'number' && value >= 0 && value <= 100;
}

async function authorized(request: Request, env: Env): Promise<boolean> {
    if (!env.PDF_SERVICE_TOKEN) {
        return false;
    }
    const [sent, expected] = await Promise.all([
        digest(request.headers.get('authorization') ?? ''),
        digest(`Bearer ${env.PDF_SERVICE_TOKEN}`),
    ]);
    // Equal-length digests compared in full, so the time taken says nothing about the token.
    return expected.reduce((difference, byte, at) => difference | (byte ^ sent[at]), 0) === 0;
}

async function digest(text: string): Promise<Uint8Array> {
    return new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)));
}

function failure(status: number, error: string): Response {
    return Response.json({ error }, { status, headers: { 'cache-control': 'no-store' } });
}
