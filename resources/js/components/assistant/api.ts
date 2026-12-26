/** The assistant's requests (#393): JSON over the browser's fetch, never through Inertia props. */
import { afterVisits } from '../../lib/after-visits';

import type { AgentPanel, AgentRun, AskInput, Decision, PlanStepItem } from './types';

const BASE = '/erp/juridico/agentes';
export const REQUEST_TIMEOUT_MS = 15_000;

/** A refused or lost request. `status` is 0 when no answer came. */
export class RequestError extends Error {
    readonly status: number;
    readonly errors: Record<string, string[]>;

    constructor(status: number, message = '', errors: Record<string, string[]> = {}) {
        super(message);
        this.status = status;
        this.errors = errors;
    }
}

function xsrfToken(): string {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

function headersFor(body: unknown): Record<string, string> {
    const headers: Record<string, string> = { Accept: 'application/json', 'X-XSRF-TOKEN': xsrfToken() };
    /* The browser names a form's own boundary. */
    if (body !== undefined && !(body instanceof FormData)) headers['Content-Type'] = 'application/json';
    return headers;
}

async function refusalOf(response: Response): Promise<RequestError> {
    const body = (await response.json().catch(() => null)) as {
        message?: string;
        errors?: Record<string, string[]>;
    } | null;
    return new RequestError(response.status, body?.message ?? '', body?.errors ?? {});
}

/** Sends a request and gives up after 15 s: the person must never wait on a silent server. */
async function send<T>(method: string, path: string, body?: unknown): Promise<T> {
    const giveUp = new AbortController();
    const timer = setTimeout(() => giveUp.abort(), REQUEST_TIMEOUT_MS);
    try {
        const response = await fetch(`${BASE}${path}`, {
            method,
            headers: headersFor(body),
            body: body === undefined || body instanceof FormData ? body : JSON.stringify(body),
            credentials: 'same-origin',
            signal: giveUp.signal,
        });
        if (!response.ok) throw await refusalOf(response);
        return (await response.json()) as T;
    } catch (error) {
        throw error instanceof RequestError ? error : new RequestError(0);
    } finally {
        clearTimeout(timer);
    }
}

/** What the page asks by itself. Nobody clicked, so it lets a save and its answer go first. */
async function look<T>(path: string): Promise<T> {
    await afterVisits();
    return send<T>('GET', path);
}

type RunAnswer = { run: AgentRun };

/** Fields of a request; files turn it into a form, everything else travels as JSON. */
function askBody({ prompt, context, routingMode, workflowKey, files = [] }: AskInput): FormData | object {
    const fields = Object.entries({
        prompt,
        legal_case_id: context?.case?.id,
        contact_id: context?.contact?.id,
        routing_mode: routingMode,
        workflow_key: workflowKey || undefined,
    }).filter(([, value]) => value !== undefined);
    if (files.length === 0) return Object.fromEntries(fields);
    const form = new FormData();
    for (const [name, value] of fields) form.append(name, String(value));
    for (const file of files) form.append('attachments[]', file, file.name);
    return form;
}

const planPath = (run: AgentRun) => `/${run.session_id}/runs/${run.id}/plan`;

export const assistantApi = {
    panel: () => look<AgentPanel>('/painel'),
    run: (id: number) => look<AgentRun>(`/runs/${id}`),
    ask: (input: AskInput) => send<RunAnswer>('POST', '', askBody(input)),
    /** A new task about the same case or contact: the session already knows which. */
    followUp: (session: number, { prompt, routingMode, files }: AskInput) =>
        send<RunAnswer>('POST', `/${session}/runs`, askBody({ prompt, routingMode, files })),
    savePlan: (run: AgentRun, steps: PlanStepItem[]) =>
        send<RunAnswer>('PUT', planPath(run), {
            plan_revision: run.plan_revision,
            subtasks: steps.map(({ agent_type, objective }) => ({ agent_type, objective: objective.trim() })),
        }),
    approvePlan: (run: AgentRun) =>
        send<RunAnswer>('POST', `${planPath(run)}/aprovar`, { plan_revision: run.plan_revision }),
    cancelPlan: (run: AgentRun) =>
        send<RunAnswer>('POST', `${planPath(run)}/cancelar`, { plan_revision: run.plan_revision }),
    stop: (run: AgentRun) => send<RunAnswer>('POST', `/${run.session_id}/runs/${run.id}/parar`),
    decide: (run: AgentRun, proposal: number, decision: Decision) =>
        send<RunAnswer>('POST', `/${run.session_id}/propostas/${proposal}/${decision}`),
};

export type AssistantApi = typeof assistantApi;
