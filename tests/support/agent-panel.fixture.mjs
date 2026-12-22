// Fixed data for the assistant (#394): one task per state, shaped like the panel endpoint sends it.
// The small server that moves them forward is in agent-server.fixture.mjs.

export const CASE = { id: 3, label: '0012345-67.2026.8.26.0100', is_sealed: false };
/** A case this person may open, and one that the panel names only by its number. */
export const SEALED_CASE = { id: 12, label: '0098765-43.2026.8.26.0100', is_sealed: true };
export const RESTRICTED_CASE = { id: 14, label: 'Processo restrito (#14)', is_sealed: true };
export const CONTACT = { id: 3, label: 'Mercado Boa Praça' };

export const AGENT_TYPES = [
    { value: 'processo', label: 'Processo' },
    { value: 'prazos', label: 'Prazos' },
    { value: 'financeiro', label: 'Financeiro' },
    { value: 'documentos', label: 'Documentos' },
    { value: 'agenda', label: 'Agenda' },
    { value: 'atendimento', label: 'Atendimento' },
    { value: 'revisao_contratual', label: 'Revisão Contratual' },
    { value: 'resposta_lgpd', label: 'Resposta LGPD' },
    { value: 'resumo_publicacoes', label: 'Resumo de Publicações' },
];

const REDACTED = 'Conteúdo oculto por restrição de acesso ao processo.';
/** What the server writes on the steps it closes when a run is stopped or its worker is gone. */
const STOPPED = 'Interrompido pelo usuário.';
const TIMED_OUT = 'Tempo limite excedido.';
const labelOf = (type) => AGENT_TYPES.find(({ value }) => value === type)?.label ?? 'Agente';

let lastId = 9000;
export const nextId = () => (lastId += 1);

/** Minutes before `now`, as the server writes a moment. */
export const ago = (minutes, now = Date.now()) => new Date(now - minutes * 60_000).toISOString();

export const planStep = (agent_type, objective) => ({ agent_type, agent_label: labelOf(agent_type), objective });

export const action = (tool, outcome = 'ok', minutes = 1) => ({ id: nextId(), tool, outcome, at: ago(minutes) });

export function subtask(agent_type, objective, status, activity = [], extra = {}) {
    const started = status === 'queued' ? null : ago(3);
    return {
        id: nextId(),
        ...planStep(agent_type, objective),
        status,
        output: null,
        error_message: null,
        steps_used: activity.length,
        tokens_used: 0,
        started_at: started,
        finished_at: ['done', 'failed'].includes(status) ? ago(2.6) : null,
        activity,
        ...extra,
    };
}

export function proposal(kind, title, payload, extra = {}) {
    return {
        id: nextId(),
        agent_type: 'agenda',
        agent_label: 'Agenda',
        kind,
        status: 'pending',
        title,
        legal_case_id: payload.legal_case_id ?? null,
        payload,
        draft_lint_hints: [],
        executed_record_type: null,
        executed_record_id: null,
        executed_url: null,
        created_at: ago(5),
        decided_at: null,
        ...extra,
    };
}

export function run(id, prompt, extra = {}) {
    return {
        id,
        session_id: id + 1000,
        session_title: Array.from(prompt).slice(0, 80).join(''),
        prompt,
        status: 'completed',
        case: null,
        contact: null,
        plan_revision: 1,
        plan: [],
        plan_revisions: [],
        subtasks: [],
        proposals: [],
        attachments: [],
        answer: null,
        draft_lint_hints: [],
        citations: [],
        has_uncited_claims: false,
        fabricated_citations: [],
        error_code: null,
        tokens_used: 0,
        token_budget: 120_000,
        workflow_key: null,
        workflow_label: null,
        prompt_version: null,
        draft_disclaimer: null,
        created_at: ago(6),
        started_at: ago(6),
        finished_at: ago(5),
        stalled: false,
        can_stop: false,
        ...extra,
    };
}

export const citation = (kind, id, label, href) => ({ ref_key: `${kind}:${id}`, kind, id, label, href });

export const CITATIONS = [
    citation('processo', 3, 'Mercado Boa Praça x Banco Serra', '/erp/juridico/cases/3'),
    citation('prazo', 41, 'Contestação: 22/12/2026', '/erp/juridico/prazos'),
    citation('documento', 18, 'Contrato de abertura de crédito.pdf', '/erp/juridico/documentos'),
];

export const ANSWER = `O processo discute a cobrança de tarifas no contrato de abertura de crédito firmado em 2024 [processo:3]. A petição inicial foi recebida e o réu foi citado em 01/12/2026.

Prazos em aberto
1. Contestação: 22/12/2026, com o advogado responsável [prazo:41].
2. Réplica: ainda não aberta.

Documentos
O contrato [documento:18] prevê tarifa mensal de manutenção sem indicar o fato gerador. Os extratos de janeiro a novembro de 2026 mostram onze cobranças, somando R$ 4.180,00.

Pontos de atenção
A cláusula 7.2 autoriza reajuste anual, mas o banco aplicou dois reajustes em 2026. Vale conferir se houve aviso prévio ao cliente, porque o contrato exige trinta dias.

O pedido de tutela de urgência ainda não foi apreciado. Se a decisão não sair até sexta-feira, uma reunião com o juízo pode adiantar a análise.`;

const queued = () =>
    run(210, 'Quais audiências tenho esta semana?', {
        status: 'queued',
        created_at: ago(0.2),
        started_at: null,
        finished_at: null,
        can_stop: true,
    });

/** The first seconds: a worker has it, and there is no plan yet. */
const planning = () =>
    run(211, 'O que mudou nos meus processos desde sexta-feira?', {
        status: 'running',
        case: CASE,
        created_at: ago(0.1),
        started_at: ago(0.05),
        finished_at: null,
        can_stop: true,
    });

/** Steps that do not need each other run at the same time. */
const sideBySide = () =>
    run(212, 'Veja os prazos e as finanças deste processo', {
        status: 'running',
        case: CASE,
        created_at: ago(1),
        started_at: ago(1),
        finished_at: null,
        can_stop: true,
        subtasks: [
            subtask('prazos', 'Listar os prazos em aberto.', 'running', [action('list_case_deadlines', 'ok', 2)]),
            subtask('financeiro', 'Somar o que falta receber.', 'running', [action('resumo_financeiro', 'ok', 1)]),
            subtask('documentos', 'Conferir quais documentos ainda faltam.', 'queued'),
        ],
    });

/** The AI service had no room for it, or refuses the firm's account: it ended before it had steps. */
const refusedBy = (id, prompt, error_code) =>
    run(id, prompt, { status: 'failed', error_code, created_at: ago(30), started_at: ago(30), finished_at: ago(29) });
const busy = () => refusedBy(198, 'Quais clientes não têm contato há um mês?', 'provider_unavailable');
const unpaid = () => refusedBy(197, 'Resuma as finanças de dezembro', 'provider_account');

const toReview = () =>
    run(209, 'Prepare uma minuta de manifestação sobre os documentos juntados pelo banco', {
        status: 'aguardando_aprovacao',
        case: CASE,
        created_at: ago(1),
        started_at: ago(1),
        finished_at: null,
        plan: [
            planStep('processo', 'Ler o andamento e o pedido do processo 0012345-67.2026.8.26.0100.'),
            planStep('documentos', 'Comparar os documentos juntados pelo banco com o contrato e apontar o que falta.'),
            planStep('prazos', 'Conferir a data para a manifestação.'),
        ],
    });

const working = () =>
    run(208, 'Resuma este processo e diga o que está pendente', {
        status: 'running',
        case: CASE,
        created_at: ago(2),
        started_at: ago(2),
        finished_at: null,
        can_stop: true,
        subtasks: [
            subtask('processo', 'Ler o andamento e o pedido do processo.', 'done', [
                action('get_case_summary'),
                action('list_case_publications', 'not_found'),
            ]),
            subtask('prazos', 'Listar os prazos em aberto e quem responde por eles.', 'running', [
                action('list_case_deadlines'),
                action('listar_agenda', 'denied'),
            ]),
            subtask('financeiro', 'Somar o que já foi pago e o que falta receber.', 'queued'),
            subtask('documentos', 'Conferir quais documentos ainda faltam.', 'queued'),
        ],
    });

export const TASK = {
    legal_case_id: 3,
    title: 'Pedir extratos de 2026 ao cliente',
    description: 'Conferir as onze tarifas cobradas e pedir os comprovantes que faltam.',
    priority: 'high',
    due_on: '2026-12-22',
};

export const APPOINTMENT = {
    title: 'Reunião sobre a contestação',
    area: 'law',
    date: '2026-12-22',
    start_time: '14:00',
    end_time: '15:00',
    location: 'Sala 2',
    description: null,
    legal_case_id: 3,
    contact_id: 3,
    contact_name: 'Mercado Boa Praça',
};

const withActions = () =>
    run(207, 'Organize os próximos passos com o Mercado Boa Praça', {
        contact: CONTACT,
        subtasks: [
            subtask('atendimento', 'Rever as últimas conversas com o cliente.', 'done', [action('buscar_contatos')]),
            subtask('agenda', 'Propor uma tarefa e uma reunião.', 'done', [
                action('listar_agenda'),
                action('propose_case_task'),
                action('propose_appointment'),
            ]),
        ],
        answer: 'Faltam os extratos de 2026 e uma conversa sobre a contestação. Preparei uma tarefa e uma reunião para você aprovar.',
        proposals: [
            proposal('create_task', 'Criar tarefa: Pedir extratos de 2026 ao cliente', TASK),
            proposal('create_appointment', 'Agendar compromisso: Reunião sobre a contestação', APPOINTMENT),
        ],
        finished_at: ago(3),
    });

const answered = () =>
    run(206, 'Resuma este processo', {
        case: CASE,
        subtasks: [
            subtask('processo', 'Ler o andamento e o pedido do processo.', 'done', [action('get_case_summary')]),
            subtask('prazos', 'Listar os prazos em aberto.', 'done', [action('list_case_deadlines')]),
            subtask('documentos', 'Ler o contrato e os extratos.', 'done', [action('list_case_documents')]),
        ],
        answer: ANSWER,
        citations: CITATIONS,
        created_at: ago(24),
        started_at: ago(24),
        finished_at: ago(22),
    });

const partial = () =>
    run(205, 'Quem está em atraso e quanto falta receber?', {
        status: 'partial',
        subtasks: [
            subtask('financeiro', 'Somar os títulos vencidos.', 'done', [action('resumo_financeiro')]),
            subtask(
                'atendimento',
                'Ver as últimas conversas de cobrança.',
                'failed',
                [action('buscar_contatos', 'error')],
                {
                    error_message: 'A consulta demorou demais.',
                },
            ),
        ],
        answer: 'Há três títulos vencidos, somando R$ 12.400,00. Não consegui ler as conversas de cobrança. [sem fonte vinculada]',
        has_uncited_claims: true,
        created_at: ago(95),
        started_at: ago(95),
        finished_at: ago(93),
    });

const failed = () =>
    run(204, 'Compare o contrato com o playbook do escritório', {
        status: 'failed',
        error_code: 'provider_error',
        subtasks: [subtask('documentos', 'Ler o contrato anexado.', 'failed')],
        created_at: ago(180),
        started_at: ago(180),
        finished_at: ago(179),
    });

/** Closes a run as the server does: its open steps end as failed at the same moment. */
export function close(one, status, words, at = ago(0)) {
    const open = one.subtasks.filter((step) => ['queued', 'running'].includes(step.status));
    for (const step of open) Object.assign(step, { status: 'failed', error_message: words, finished_at: at });
    return Object.assign(one, { status, finished_at: at, can_stop: false, stalled: false });
}

export const stopRun = (one, at) => close(one, 'cancelled', STOPPED, at);

const stopped = () =>
    stopRun(
        run(203, 'Liste as publicações da semana', {
            status: 'running',
            subtasks: [
                subtask('prazos', 'Ler as publicações novas.', 'done', [action('listar_publicacoes_novas')]),
                subtask('processo', 'Ligar cada publicação ao seu processo.', 'running', [action('buscar_processos')]),
                subtask('agenda', 'Ver o que já está marcado.', 'queued'),
            ],
            created_at: ago(300),
            started_at: ago(300),
        }),
        ago(299),
    );

const declined = () =>
    run(200, 'Prepare um resumo de todos os contratos', {
        status: 'cancelled',
        plan: [planStep('documentos', 'Ler todos os contratos do Cofre.'), planStep('financeiro', 'Somar os valores.')],
        plan_revisions: [
            { id: 1, revision: 1, action: 'planned', created_at: ago(401) },
            { id: 2, revision: 1, action: 'cancelled', created_at: ago(400) },
        ],
        created_at: ago(401),
        started_at: ago(401),
        finished_at: ago(400),
    });

const timedOut = () =>
    close(
        run(199, 'Quais processos estão parados há mais de noventa dias?', {
            status: 'running',
            error_code: 'timeout',
            subtasks: [
                subtask('processo', 'Buscar processos sem andamento.', 'running', [action('buscar_processos')]),
                subtask('prazos', 'Conferir os prazos de cada um.', 'queued'),
            ],
            created_at: ago(420),
            started_at: ago(420),
        }),
        'failed',
        TIMED_OUT,
        ago(417),
    );

const stalled = () =>
    run(202, 'Quais contratos vencem em janeiro?', {
        status: 'running',
        stalled: true,
        can_stop: true,
        subtasks: [
            subtask('documentos', 'Buscar contratos com vencimento em janeiro.', 'running', [
                action('buscar_documentos'),
            ]),
            subtask('financeiro', 'Somar os valores mensais.', 'queued'),
        ],
        created_at: ago(14),
        started_at: ago(14),
        finished_at: null,
    });

/** Everything but the request itself is hidden: no activity, no contact, no way to a record. */
const sealed = () =>
    run(201, 'Resuma o último andamento', {
        case: RESTRICTED_CASE,
        subtasks: [subtask('processo', REDACTED, 'done', [])],
        answer: REDACTED,
        created_at: ago(1500),
        started_at: ago(1500),
        finished_at: ago(1499),
    });

/** One task per state, newest first, by the name of the state. */
export const STATES = {
    queued,
    planning,
    toReview,
    working,
    sideBySide,
    withActions,
    answered,
    partial,
    failed,
    stopped,
    stalled,
    sealed,
    declined,
    timedOut,
    busy,
    unpaid,
};

/** The tasks of these states, or of all of them. */
export const runsOf = (...names) =>
    (names.length > 0 ? names : Object.keys(STATES)).map((name) => STATES[name]()).sort((a, b) => b.id - a.id);

/** An action of every kind the server knows, as one task. */
export function everyKind() {
    return run(220, 'Registre tudo o que combinamos hoje com o Mercado Boa Praça', {
        contact: CONTACT,
        proposals: [
            proposal('create_task', 'Criar tarefa', TASK),
            proposal('create_appointment', 'Agendar compromisso', APPOINTMENT),
            proposal('register_interaction', 'Registrar no histórico de Mercado Boa Praça: Ligação', {
                contact_id: 3,
                contact_name: 'Mercado Boa Praça',
                channel: 'ligacao',
                direction: 'saida',
                occurred_at: '2026-12-21T10:30',
                summary: 'O cliente vai enviar os extratos até quinta-feira e prefere a reunião no período da tarde.',
            }),
            proposal('log_time_entry', 'Lançar 1h30', {
                legal_case_id: 3,
                worked_on: '2026-12-21',
                minutes: 90,
                description: 'Leitura do contrato e ligação com o cliente',
                billable: true,
            }),
            proposal('save_vault_draft', 'Salvar rascunho no Cofre: Manifestação', {
                legal_case_id: 3,
                title: 'Manifestação sobre documentos',
                kind: 'petition',
                content: `EXCELENTÍSSIMO SENHOR DOUTOR JUIZ DE DIREITO\n\n${ANSWER}`,
            }),
            proposal('propose_memory', 'Adicionar à memória do escritório', {
                title: 'Preferência do Mercado Boa Praça',
                content: 'Reuniões só à tarde, sempre com a sócia administradora.',
                scope: 'firm',
                legal_case_id: null,
            }),
            proposal('importar_arquivo_externo', 'Importar arquivo externo: Extratos', {
                drive_id: 'b!x7Qe-4mKz',
                item_id: '01HZXK3Q9V',
                title: 'Extratos 2026.pdf',
                kind: 'evidence',
                legal_case_id: null,
                contact_id: 3,
            }),
        ],
    });
}

/** The whole panel, as GET /painel answers. */
export function panelOf(runs, { ai = true } = {}) {
    const waiting = runs.filter(
        (one) => one.status === 'aguardando_aprovacao' || one.proposals.some(({ status }) => status === 'pending'),
    );
    return {
        ai_enabled: ai,
        counts: { running: runs.filter((one) => one.can_stop).length, waiting: waiting.length },
        runs,
        agent_types: AGENT_TYPES,
    };
}
