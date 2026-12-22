// A small stand-in for the assistant's endpoints (#393). It answers `fetch` by method and address and moves a task
// forward when it is approved, stopped or decided; `advance()` is the worker: one beat of work per call.
import {
    action,
    ago,
    ANSWER,
    CASE,
    CITATIONS,
    CONTACT,
    nextId,
    panelOf,
    planStep,
    run,
    stopRun,
    subtask,
} from './agent-panel.fixture.mjs';

const BASE = '/erp/juridico/agentes';

/** What the agents read, one call after another. */
const TOOLS = {
    processo: ['get_case_summary', 'list_case_publications'],
    prazos: ['list_case_deadlines', 'listar_agenda'],
    financeiro: ['get_case_financial_summary'],
    documentos: ['list_case_documents', 'buscar_documentos'],
    agenda: ['listar_agenda'],
    atendimento: ['buscar_contatos'],
};

const RECORDS = {
    create_task: '/erp/juridico/agenda?legal_case_id=3',
    create_appointment: '/erp/crm/agenda?view=week&week=2026-12-22',
    register_interaction: '/erp/crm/contacts/3',
    log_time_entry: '/erp/horas',
    save_vault_draft: '/erp/juridico/documentos',
    propose_memory: '/erp/juridico/memoria',
    importar_arquivo_externo: '/erp/juridico/documentos',
};

const PLAN = [
    planStep('processo', 'Ler o andamento e o pedido do processo.'),
    planStep('prazos', 'Listar os prazos em aberto e quem responde por eles.'),
    planStep('documentos', 'Conferir quais documentos ainda faltam.'),
];

const refusal = (status, message, errors = {}) => ({ status, body: { message, errors } });
const invalid = (field, words) => refusal(422, words, { [field]: [words] });
const accepted = (one, status = 200) => ({ status, body: { run: one } });

const startStep = (step) => Object.assign(step, { status: 'running', started_at: ago(0) });

function start(one) {
    one.status = 'running';
    one.started_at = ago(0);
    one.can_stop = true;
    one.subtasks = one.plan.map((step) => startStep(subtask(step.agent_type, step.objective, 'queued')));
}

const finish = (one) =>
    Object.assign(one, {
        status: 'completed',
        finished_at: ago(0),
        can_stop: false,
        answer: ANSWER,
        citations: CITATIONS,
    });

function decline(one) {
    const revision = { id: nextId(), revision: one.plan_revision, action: 'cancelled', created_at: ago(0) };
    Object.assign(one, { status: 'cancelled', finished_at: ago(0), can_stop: false });
    one.plan_revisions = [...one.plan_revisions, revision];
}

/** Before there are steps: the worker takes the run, thinks of a plan, and leaves it to be approved. */
function plan(one) {
    if (one.status === 'queued') return Object.assign(one, { status: 'running', started_at: ago(0) });
    return Object.assign(one, { status: 'aguardando_aprovacao', plan: PLAN, plan_revision: 1, can_stop: false });
}

/** One beat of the worker: the plan, then an action or the end of one step, then the answer. The steps take turns. */
function beat(one) {
    if (!['queued', 'running'].includes(one.status)) return one;
    if (one.subtasks.length === 0) return one.plan.length > 0 ? start(one) : plan(one);
    const atWork = one.subtasks.filter(({ status }) => status === 'running');
    const [step] = atWork.sort((a, b) => a.activity.length - b.activity.length);
    if (!step) return finish(one);
    const tool = (TOOLS[step.agent_type] ?? [])[step.activity.length];
    if (tool) return step.activity.push(action(tool, 'ok', 0));
    Object.assign(step, { status: 'done', finished_at: ago(0) });
    const next = one.subtasks.find(({ status }) => status === 'queued');
    return next && startStep(next);
}

function decided(one, id, status) {
    const chosen = one.proposals.find((item) => item.id === id);
    if (!chosen) return refusal(404, 'Não encontrada.');
    if (chosen.status !== 'pending') return refusal(409, 'Esta ação já foi decidida.');
    Object.assign(chosen, { status, decided_at: ago(0) });
    if (status === 'approved') chosen.executed_url = RECORDS[chosen.kind] ?? null;
    return accepted(one);
}

/** The person's changes to a plan, each only for the revision they were made on. */
function planned(one, verb, body) {
    if (one.status !== 'aguardando_aprovacao') return invalid('plan', 'Esta execução já começou.');
    if (body.plan_revision !== one.plan_revision) return invalid('plan_revision', 'O plano foi alterado.');
    if (verb === 'aprovar') start(one);
    if (verb === 'cancelar') decline(one);
    if (verb === undefined) {
        one.plan = body.subtasks.map(({ agent_type, objective }) => planStep(agent_type, objective));
        one.plan_revision += 1;
    }
    return accepted(one);
}

/** Copies, so nobody outside sees a change before they ask for it. */
const answerWith = ({ status, body }) =>
    new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

const bodyOf = (body) => {
    if (body === undefined || body === null) return {};
    return typeof body === 'string' ? JSON.parse(body) : Object.fromEntries(body.entries());
};

/** The addresses, with the parts that name a session, a run or a proposal. */
const ROUTES = [
    ['GET', /^\/painel$/, 'panel'],
    ['GET', /^\/runs\/(\d+)$/, 'show'],
    ['POST', /^$/, 'ask'],
    ['POST', /^\/(\d+)\/runs$/, 'followUp'],
    ['PUT', /^\/\d+\/runs\/(\d+)\/plan$/, 'plan'],
    ['POST', /^\/\d+\/runs\/(\d+)\/plan\/(aprovar|cancelar)$/, 'plan'],
    ['POST', /^\/\d+\/runs\/(\d+)\/parar$/, 'stop'],
    ['POST', /^\/(\d+)\/propostas\/(\d+)\/(aprovar|rejeitar)$/, 'decide'],
];

export function createAgentServer({ runs = [], ai = true, delay = 0 } = {}) {
    const known = [...runs];
    const calls = [];
    const refusals = [];
    const byId = (id) => known.find((one) => one.id === Number(id));
    const add = (prompt, extra) => {
        const one = run(nextId(), prompt, { status: 'queued', created_at: ago(0), started_at: null, ...extra });
        Object.assign(one, { finished_at: null, can_stop: true });
        known.unshift(one);
        return accepted(one, 201);
    };
    const handlers = {
        panel: () => ({ status: 200, body: panelOf(known, { ai }) }),
        show: (body, id) => (byId(id) ? { status: 200, body: byId(id) } : refusal(404, 'Não encontrada.')),
        ask: ({ prompt, legal_case_id: onCase, contact_id: contact }) =>
            add(prompt, {
                case: onCase ? { ...CASE, id: Number(onCase) } : null,
                contact: contact ? { ...CONTACT, id: Number(contact) } : null,
            }),
        followUp: ({ prompt }, session) => {
            const first = known.find((one) => one.session_id === Number(session));
            if (!first) return refusal(404, 'Não encontrada.');
            const { session_id, session_title, case: onCase, contact } = first;
            return add(prompt, { session_id, session_title, case: onCase, contact });
        },
        plan: (body, id, verb) => planned(byId(id), verb, body),
        stop: (body, id) => {
            if (!byId(id).can_stop) return invalid('run', 'Esta tarefa já terminou.');
            return accepted(stopRun(byId(id)));
        },
        decide: (body, session, id, verb) => {
            const one = known.find((item) => item.session_id === Number(session));
            return decided(one, Number(id), verb === 'aprovar' ? 'approved' : 'rejected');
        },
    };
    const answer = (method, path, body) => {
        for (const [verb, pattern, name] of ROUTES) {
            const parts = verb === method ? pattern.exec(path) : null;
            if (parts) return handlers[name](body, ...parts.slice(1));
        }
        return refusal(404, 'Não encontrada.');
    };
    const server = {
        calls,
        runs: known,
        /** The next request is refused, or gets no answer with `status` 0. */
        refuse: (status, message = '', errors = {}) => refusals.push({ status, message, errors }),
        advance: (id) => beat(id ? byId(id) : known.find(({ status }) => status === 'running' || status === 'queued')),
        fetch: async (url, { method = 'GET', body } = {}) => {
            const path = String(url)
                .replace(/^https?:\/\/[^/]+/, '')
                .slice(BASE.length);
            const sent = bodyOf(body);
            calls.push({ method, path, body: sent });
            if (delay > 0) await new Promise((done) => setTimeout(done, delay));
            const refused = refusals.shift();
            if (refused?.status === 0) throw new TypeError('Failed to fetch');
            if (refused) return answerWith(refusal(refused.status, refused.message, refused.errors));
            return answerWith(answer(method, path, sent));
        },
    };
    return server;
}
