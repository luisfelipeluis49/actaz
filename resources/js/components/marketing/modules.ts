/**
 * The seven product modules in the Home tabbed showcase (#210). Preview rows are synthetic demo
 * data (fictitious names, CNJ numbers and amounts), never real client data.
 */
import type { BadgeTone } from '../ui';

export type PreviewStatus = { label: string; tone: BadgeTone };

export type TablePreview = {
    kind: 'table';
    caption: string;
    /** Column headers; the last column is the status badge. */
    columns: string[];
    rows: { cells: string[]; status: PreviewStatus }[];
    action: string;
};

export type StepsPreview = {
    kind: 'steps';
    heading: string;
    steps: { label: string; detail: string; status: PreviewStatus }[];
    action: string;
};

export type ProductModule = {
    id: string;
    label: string;
    title: string;
    summary: string;
    features: { title: string; text: string }[];
    preview: TablePreview | StepsPreview;
};

const DONE: PreviewStatus = { label: 'Concluído', tone: 'success' };
const REVIEW: PreviewStatus = { label: 'Aguardando revisão', tone: 'warning' };

export const MODULES: ProductModule[] = [
    {
        id: 'juridico',
        label: 'Jurídico',
        title: 'Prazos, publicações e processos sob controle',
        summary:
            'Dossiês judiciais e extrajudiciais, audiências e perícias, com prazos calculados por regra e publicações em uma fila de triagem.',
        features: [
            { title: 'Prazos determinísticos', text: 'Dias úteis (Art. 219 CPC) com o calendário de cada tribunal.' },
            { title: 'Publicações', text: 'Captura do DJEN, de DJEs estaduais e do Domicílio Judicial Eletrônico.' },
            { title: 'Processos', text: 'Dossiê com partes, andamentos, audiências, perícias e documentos.' },
        ],
        preview: {
            kind: 'table',
            caption: 'Prazos da semana (dados fictícios)',
            columns: ['Processo', 'Ato', 'Prazo fatal', 'Situação'],
            rows: [
                { cells: ['0001234-56.2027.8.26.0100', 'Contestação', '23/03/2027'], status: REVIEW },
                { cells: ['0004321-12.2026.5.02.0001', 'Recurso ordinário', '25/03/2027'], status: DONE },
                {
                    cells: ['0007788-90.2026.8.19.0001', 'Réplica', '30/03/2027'],
                    status: { label: 'Em triagem', tone: 'info' },
                },
            ],
            action: 'Abrir agenda de prazos',
        },
    },
    {
        id: 'crm',
        label: 'CRM Jurídico',
        title: 'Do primeiro contato ao contrato assinado',
        summary:
            'Funil de atendimento em Kanban, propostas de honorários, verificação de conflito e follow-ups para o advogado responsável.',
        features: [
            { title: 'Funil Kanban', text: 'Etapas definidas pelo escritório e motivos de perda estruturados.' },
            { title: 'Propostas', text: 'Propostas de honorários vinculadas à oportunidade.' },
            { title: 'Captação multicanal', text: 'Site, chatbot, WhatsApp e portal do cliente, com consentimento.' },
        ],
        preview: {
            kind: 'table',
            caption: 'Oportunidades recentes (dados fictícios)',
            columns: ['Contato', 'Origem', 'Área', 'Etapa'],
            rows: [
                {
                    cells: ['Marina Duarte', 'Formulário do site', 'Trabalhista'],
                    status: { label: 'Proposta enviada', tone: 'gold' },
                },
                {
                    cells: ['Construtora Aurora Ltda.', 'WhatsApp', 'Empresarial'],
                    status: { label: 'Qualificação', tone: 'info' },
                },
                {
                    cells: ['Paulo Henrique Lima', 'Chatbot do site', 'Família'],
                    status: { label: 'Contrato assinado', tone: 'success' },
                },
            ],
            action: 'Ver funil completo',
        },
    },
    {
        id: 'financeiro',
        label: 'Financeiro',
        title: 'Honorários, cobrança e conciliação no mesmo lugar',
        summary:
            'Honorários vinculados ao processo, faturamento consolidado, boleto e PIX com baixa automática e conciliação bancária.',
        features: [
            { title: 'Honorários', text: 'Contratuais, de sucumbência e por arbitramento judicial.' },
            { title: 'Boleto e PIX', text: 'Cobranças emitidas pelo sistema, com baixa automática.' },
            { title: 'Conciliação', text: 'Extrato bancário conciliado com contas a pagar e a receber.' },
        ],
        preview: {
            kind: 'table',
            caption: 'Cobranças de março (dados fictícios)',
            columns: ['Cliente', 'Vencimento', 'Valor', 'Situação'],
            rows: [
                {
                    cells: ['Construtora Aurora Ltda.', '05/03/2027', 'R$ 12.500,00'],
                    status: { label: 'Pago via PIX', tone: 'success' },
                },
                {
                    cells: ['Marina Duarte', '10/03/2027', 'R$ 3.200,00'],
                    status: { label: 'Boleto emitido', tone: 'info' },
                },
                {
                    cells: ['Paulo Henrique Lima', '15/03/2027', 'R$ 1.850,00'],
                    status: { label: 'Em aberto', tone: 'warning' },
                },
            ],
            action: 'Abrir fluxo de caixa',
        },
    },
    {
        id: 'ia',
        label: 'Agentes de IA',
        title: 'IA que propõe, cita fontes e espera a sua aprovação',
        summary:
            'Agentes apresentam um plano antes de agir, respondem com base nos documentos do escritório e registram cada etapa para auditoria.',
        features: [
            { title: 'Plano revisável', text: 'Você edita e aprova o plano antes da execução.' },
            { title: 'RAG com citações', text: 'Respostas apoiadas nos documentos do escritório, com fontes.' },
            { title: 'Revisão humana', text: 'Minutas só saem do sistema depois da aprovação de uma pessoa.' },
        ],
        preview: {
            kind: 'steps',
            heading: 'Plano do agente: minuta de réplica (exemplo)',
            steps: [
                { label: 'Ler a contestação e os documentos do dossiê', detail: '3 fontes citadas', status: DONE },
                {
                    label: 'Listar os pontos controvertidos',
                    detail: '5 pontos, com referência às páginas',
                    status: DONE,
                },
                { label: 'Redigir a minuta de réplica', detail: 'Rascunho para revisão do advogado', status: REVIEW },
            ],
            action: 'Revisar e aprovar',
        },
    },
    {
        id: 'ged',
        label: 'GED e Cofre',
        title: 'Documentos com ciclo de vida, versões e assinatura',
        summary:
            'Gestão eletrônica de documentos conforme a Lei 12.682/2012 e o Decreto 10.278/2020, cofre criptografado e assinaturas ICP-Brasil.',
        features: [
            {
                title: 'Cofre criptografado',
                text: 'Documentos sensíveis criptografados em repouso, com log de acesso.',
            },
            { title: 'Ciclo documental', text: 'Modelos, cláusulas, versões e regras de retenção.' },
            { title: 'Assinaturas', text: 'Assinatura eletrônica e certificados ICP-Brasil A1/A3.' },
        ],
        preview: {
            kind: 'table',
            caption: 'Documentos do dossiê (dados fictícios)',
            columns: ['Documento', 'Tipo', 'Versão', 'Situação'],
            rows: [
                { cells: ['Contrato de honorários', 'Contrato', 'v3'], status: { label: 'Assinado', tone: 'success' } },
                {
                    cells: ['Procuração ad judicia', 'Procuração', 'v1'],
                    status: { label: 'Aguardando assinatura', tone: 'warning' },
                },
                { cells: ['Laudo pericial', 'Prova', 'v1'], status: { label: 'No cofre', tone: 'gold' } },
            ],
            action: 'Abrir GED',
        },
    },
    {
        id: 'portal',
        label: 'Portal do Cliente',
        title: 'Seu cliente acompanha o caso sem precisar ligar',
        summary:
            'Acesso sem senha por link mágico e código de uso único, andamentos selecionados pelo escritório e envio seguro de documentos.',
        features: [
            { title: 'Link mágico', text: 'Login por e-mail com link e código de uso único, sem senha.' },
            { title: 'Acompanhamento curado', text: 'O escritório decide o que o cliente vê de cada processo.' },
            { title: 'Envio de documentos', text: 'Uploads verificados e guardados no cofre do escritório.' },
        ],
        preview: {
            kind: 'steps',
            heading: 'Visão do cliente: Ação de cobrança (exemplo)',
            steps: [
                { label: 'Petição inicial protocolada', detail: '12/01/2027', status: DONE },
                {
                    label: 'Audiência de conciliação',
                    detail: 'Agendada para 18/03/2027',
                    status: { label: 'Agendada', tone: 'info' },
                },
                {
                    label: 'Enviar comprovante de endereço',
                    detail: 'Solicitado pelo escritório',
                    status: { label: 'Pendente', tone: 'warning' },
                },
            ],
            action: 'Ver portal do cliente',
        },
    },
    {
        id: 'whatsapp',
        label: 'WhatsApp',
        title: 'Assistente no WhatsApp com a API oficial',
        summary:
            'Integração com a WhatsApp Cloud API: assistente de IA para clientes cadastrados e captação de novos contatos, com regras de opt-in.',
        features: [
            { title: 'Assistente de IA', text: 'Responde sobre o andamento a clientes identificados.' },
            { title: 'Modelos aprovados', text: 'Modelos aprovados pela Meta fora da janela de 24 horas, com opt-in.' },
            { title: 'Histórico no CRM', text: 'Conversas registradas no contato, com opção de descadastro.' },
        ],
        preview: {
            kind: 'steps',
            heading: 'Conversa no WhatsApp (exemplo)',
            steps: [
                {
                    label: 'Cliente: "Tem novidade no meu processo?"',
                    detail: 'Cliente identificado',
                    status: { label: 'Recebida', tone: 'neutral' },
                },
                {
                    label: 'Assistente: resumo do último andamento liberado',
                    detail: 'Com base no portal do cliente',
                    status: DONE,
                },
                {
                    label: 'Pedido de reunião encaminhado à advogada',
                    detail: 'Tarefa criada na agenda',
                    status: { label: 'Encaminhado', tone: 'info' },
                },
            ],
            action: 'Configurar WhatsApp',
        },
    },
];
