import { Readable } from 'node:stream';
import { finished, pipeline } from 'node:stream/promises';

const BASE_ORIGIN = 'https://lambda.internal';

/** Turns a Lambda Function URL payload format 2.0 event into a standard Request. */
export function toRequest(event) {
    const method = (event?.requestContext?.http?.method ?? 'GET').toUpperCase();
    const url = new URL(BASE_ORIGIN);
    url.pathname = typeof event?.rawPath === 'string' && event.rawPath.length > 0 ? event.rawPath : '/';
    url.search = typeof event?.rawQueryString === 'string' ? event.rawQueryString : '';

    const headers = buildHeaders(event);
    const body = decodeBody(event, method);
    return body === undefined ? new Request(url, { method, headers }) : new Request(url, { method, headers, body });
}

function buildHeaders(event) {
    const headers = new Headers();
    for (const [name, value] of Object.entries(event?.headers ?? {})) {
        if (typeof value === 'string') {
            headers.append(name, value);
        }
    }
    if (Array.isArray(event?.cookies) && event.cookies.length > 0 && !headers.has('cookie')) {
        headers.set('cookie', event.cookies.join('; '));
    }
    return headers;
}

function decodeBody(event, method) {
    if (method === 'GET' || method === 'HEAD' || typeof event?.body !== 'string') {
        return undefined;
    }
    return event.isBase64Encoded ? Buffer.from(event.body, 'base64') : event.body;
}

/** Streams a Web Response over a Lambda HttpResponseStream without base64 overhead. */
export async function writeResponse(response, responseStream, httpResponseStream) {
    const stream = httpResponseStream.from(responseStream, {
        statusCode: response.status,
        headers: Object.fromEntries(response.headers.entries()),
    });
    if (response.body) {
        await pipeline(Readable.fromWeb(response.body), stream);
        return;
    }
    stream.end();
    await finished(stream);
}

/**
 * Reads the token at the first request and keeps it. Without a token every request gets 401; a failed or empty read is
 * not kept, so one short SSM failure does not leave a warm instance refusing every document.
 */
export function tokenCache(loadToken) {
    let pending;
    return async () => {
        pending ??= readToken(loadToken);
        const token = await pending;
        if (!token) {
            pending = undefined;
        }
        return token;
    };
}

async function readToken(loadToken) {
    try {
        const value = await loadToken();
        return typeof value === 'string' ? value.trim() || undefined : undefined;
    } catch {
        return undefined;
    }
}

/** Reads a SecureString parameter from AWS SSM Parameter Store using the runtime's SDK v3. */
export async function loadSsmToken(paramName, loadSdk = importSsmSdk) {
    if (!paramName) {
        return undefined;
    }
    const { SSMClient, GetParameterCommand } = await loadSdk();
    const client = new SSMClient({});
    const result = await client.send(new GetParameterCommand({ Name: paramName, WithDecryption: true }));
    return result?.Parameter?.Value;
}

function importSsmSdk() {
    const moduleName = '@aws-sdk/client-ssm';
    return import(moduleName);
}

/** Wraps the shared Web-standard PDF handler for a streaming Lambda Function URL. */
export function createLambdaHandler({ handle, loadToken, httpResponseStream }) {
    const getToken = tokenCache(loadToken);
    return async (event, responseStream) => {
        const token = await getToken();
        let response;
        try {
            response = await handle(toRequest(event), { PDF_SERVICE_TOKEN: token });
        } catch {
            response = Response.json(
                { error: 'render_failed' },
                { status: 500, headers: { 'cache-control': 'no-store' } },
            );
        }
        await writeResponse(response, responseStream, httpResponseStream);
    };
}
