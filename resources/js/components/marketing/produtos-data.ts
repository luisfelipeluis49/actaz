/**
 * The seven product modules and the connectors of /produtos (canvas Produtos.dc.html).
 * Mock rows are fictitious demo data, never real clients.
 */
import type { PillTone } from './blocks';
import type { MockRow } from './mock';

export type ProductModule = {
    id: string;
    label: string;
    icon: string;
    title: string;
    lead: string;
    features: { t: string; d: string }[];
    mock: {
        crumbs: string;
        screen: string;
        chips: string[];
        action: string;
        columns: string[];
        mono: number[];
        rows: MockRow[];
        asideTitle: string;
        asideText: string;
    };
};

const row = (cells: string[], label: string, tone: PillTone): MockRow => ({ cells, status: { label, tone } });

export const MODULES: ProductModule[] = [
    {
        id: 'juridico',
        label: 'Jurídico',
        icon: 'M12 3v18M5 7h14M7 7l-3 7a3 3 0 0 0 6 0zM17 7l-3 7a3 3 0 0 0 6 0zM8 21h8',
        title: 'Prazos, publicações e processos sob controle',
        lead: 'As intimações chegam sozinhas, a equipe faz a triagem e o prazo é contado por regra fixa, com o calendário de cada tribunal.',
        features: [
            {
                t: 'Prazos determinísticos',
                d: 'Dias úteis (Art. 219 CPC), feriados e suspensões de cada tribunal. Nenhum prazo é calculado por IA.',
            },
            {
                t: 'Publicações',
                d: 'DJEN, DJEs estaduais e Domicílio Judicial Eletrônico, com monitoramento de nomes.',
            },
            { t: 'Processos', d: 'Partes, andamentos, audiências, perícias e alertas de processos parados.' },
        ],
        mock: {
            crumbs: 'Jurídico / Publicações',
            screen: 'Fila de triagem',
            chips: ['DJEN', 'DJEs', 'Domicílio'],
            action: 'Distribuir',
            columns: ['Publicação', 'Processo', 'Tribunal', 'Situação'],
            mono: [1],
            rows: [
                row(['Intimação para contestar', '0001234-56.2027.8.26.0100', 'TJSP'], 'Em triagem', 'info'),
                row(['Despacho', '5004321-10.2026.4.03.6100', 'TRF3'], 'Prazo criado', 'ok'),
                row(['Sentença', '1000987-22.2026.5.02.0011', 'TRT2'], 'Dupla checagem', 'warn'),
                row(['Pauta de audiência', '0012345-67.2026.8.19.0001', 'TJRJ'], 'Agendada', 'gold'),
            ],
            asideTitle: 'Prazo calculado',
            asideText: '15 dias úteis com o calendário do TJSP. Vence em 30/03/2027.',
        },
    },
    {
        id: 'crm',
        label: 'CRM jurídico',
        icon: 'M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM22 21v-2a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8',
        title: 'Do primeiro contato ao contrato assinado',
        lead: 'Quem chama pelo WhatsApp, pelo site ou pelo chatbot entra em uma só caixa de entrada, com consentimento registrado.',
        features: [
            { t: 'Captação multicanal', d: 'Site, chatbot, WhatsApp e portal do cliente em uma caixa de entrada.' },
            { t: 'Conflito de interesses', d: 'Checagem de partes contrárias antes de converter a oportunidade.' },
            {
                t: 'Propostas de honorários',
                d: 'Propostas versionadas, com referência às tabelas mínimas da seccional.',
            },
        ],
        mock: {
            crumbs: 'CRM / Entradas',
            screen: 'Oportunidades',
            chips: ['WhatsApp', 'Site', 'Chatbot'],
            action: 'Nova oportunidade',
            columns: ['Contato', 'Assunto', 'Canal', 'Etapa'],
            mono: [],
            rows: [
                row(['Carla M.', 'Revisional bancária', 'WhatsApp'], 'Qualificação', 'info'),
                row(['Joana T.', 'Rescisão indireta', 'Chatbot'], 'Conflito verificado', 'ok'),
                row(['Espólio de A. Souza', 'Inventário extrajudicial', 'Site'], 'Proposta enviada', 'gold'),
                row(['Silva & Filhos Ltda.', 'Consultoria trabalhista', 'Portal'], 'Contrato assinado', 'ok'),
            ],
            asideTitle: 'Sem conflito',
            asideText: 'Nenhuma parte contrária coincide com clientes ativos. Liberado pela advogada responsável.',
        },
    },
    {
        id: 'financeiro',
        label: 'Financeiro',
        icon: 'M3 6h18v12H3zM3 10h18M7 15h3',
        title: 'Honorários, cobrança e conciliação no mesmo lugar',
        lead: 'Do acordo de honorários ao dinheiro na conta, com baixa automática e repasse ao cliente registrado.',
        features: [
            { t: 'Honorários', d: 'Contratuais, de sucumbência e por arbitramento, vinculados ao processo.' },
            { t: 'Boleto e PIX', d: 'Cobranças emitidas pelo sistema, com baixa automática.' },
            {
                t: 'Conciliação e impostos',
                d: 'Extrato OFX conciliado, livro-caixa e estimativa de impostos para o contador.',
            },
        ],
        mock: {
            crumbs: 'Financeiro / Recebíveis',
            screen: 'Títulos de março',
            chips: ['Boleto', 'PIX', 'Vencidos'],
            action: 'Emitir cobrança',
            columns: ['Título', 'Cliente', 'Valor', 'Situação'],
            mono: [2],
            rows: [
                row(['Honorários contratuais', 'Silva & Filhos', 'R$ 4.800,00'], 'Pago via PIX', 'ok'),
                row(['Parcela 3 de 6', 'Espólio de A. Souza', 'R$ 2.000,00'], 'Boleto emitido', 'info'),
                row(['Honorários de sucumbência', 'Carla M.', 'R$ 7.350,00'], 'Aguardando alvará', 'gold'),
                row(['Reembolso de custas', 'Joana T.', 'R$ 312,40'], 'Em aberto', 'warn'),
            ],
            asideTitle: 'Extrato conciliado',
            asideText: '42 de 44 lançamentos de março conciliados automaticamente.',
        },
    },
    {
        id: 'agentes',
        label: 'Agentes de IA',
        icon: 'M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9zM19 16l.8 2.2L22 19l-2.2.8L19 22l-.8-2.2L16 19l2.2-.8z',
        title: 'Agentes que mostram o plano e citam as fontes',
        lead: 'Quatro especialistas leem os dados do escritório, propõem um plano e só seguem depois da sua aprovação.',
        features: [
            {
                t: 'Somente leitura',
                d: 'Processo, prazos, financeiro e documentos, sem poder de alterar nada sozinhos.',
            },
            { t: 'Fontes oficiais', d: 'Súmulas, temas e legislação federal; citações inexistentes são descartadas.' },
            {
                t: 'Memória do escritório',
                d: 'Busca nos documentos do próprio escritório, sem enviar processos sigilosos.',
            },
        ],
        mock: {
            crumbs: 'Agentes de IA / Sessões',
            screen: 'Pedidos recentes',
            chips: ['Processo', 'Prazos', 'Documentos'],
            action: 'Nova pergunta',
            columns: ['Pedido', 'Agente', 'Fontes', 'Situação'],
            mono: [],
            rows: [
                row(['Resumo das publicações da semana', 'Prazos', '12 intimações'], 'Concluído', 'ok'),
                row(
                    ['Revisão do contrato da Silva & Filhos', 'Documentos', 'Playbook'],
                    'Aguardando aprovação',
                    'gold',
                ),
                row(['Recebíveis vencidos por cliente', 'Financeiro', 'Livro-caixa'], 'Concluído', 'ok'),
                row(['Linha do tempo do processo', 'Processo', '38 andamentos'], 'Em execução', 'info'),
            ],
            asideTitle: 'Fontes verificadas',
            asideText: 'Toda súmula, tema ou artigo citado é conferido na base oficial antes de aparecer.',
        },
    },
    {
        id: 'cofre',
        label: 'Cofre e documentos',
        icon: 'M6 11V8a6 6 0 0 1 12 0v3M5 11h14v10H5zM12 15v2',
        title: 'Documentos com versões, sigilo e assinatura',
        lead: 'Cada documento tem histórico imutável, nível de sigilo e regra de retenção, do rascunho ao arquivo.',
        features: [
            { t: 'Cofre criptografado', d: 'Armazenamento privado, versões imutáveis e registro de cada acesso.' },
            { t: 'Modelos e cláusulas', d: 'Minutas em PDF a partir da biblioteca de cláusulas do escritório.' },
            { t: 'Assinatura', d: 'ICP-Brasil A1 e A3 e assinatura eletrônica hospedada.' },
        ],
        mock: {
            crumbs: 'Cofre / Contratos',
            screen: 'Documentos',
            chips: ['Rascunho', 'Em revisão', 'Assinado'],
            action: 'Enviar para assinatura',
            columns: ['Documento', 'Versão', 'Sigilo', 'Situação'],
            mono: [1],
            rows: [
                row(['Contrato de honorários', 'v3', 'Normal'], 'Em revisão', 'info'),
                row(['Procuração ad judicia', 'v1', 'Normal'], 'Assinado', 'ok'),
                row(['Acordo extrajudicial', 'v2', 'Confidencial'], 'Aprovado', 'ok'),
                row(['Laudo pericial', 'v1', 'Sigiloso'], 'Acesso registrado', 'gold'),
            ],
            asideTitle: 'Conferido antes de assinar',
            asideText: 'Uma pessoa confirma o hash do PDF antes do envio. O documento assinado vira a versão 4.',
        },
    },
    {
        id: 'peticionamento',
        label: 'Peticionamento assistido',
        icon: 'M14 3H6v18h12V7zM14 3v4h4M9 13l2 2 4-4',
        title: 'Protocolo no PJe com confirmação a cada ato',
        lead: 'O pacote é montado e conferido pelo sistema; o protocolo só acontece quando a pessoa responsável confirma.',
        features: [
            {
                t: 'Checklist por tribunal',
                d: 'Tribunal identificado pelo número CNJ e conferência prévia dos anexos.',
            },
            { t: 'Confirmação humana', d: 'Cada ato é confirmado por uma pessoa, com dupla checagem opcional.' },
            { t: 'Comprovante guardado', d: 'O recibo de protocolo vai para o cofre e encerra o prazo.' },
        ],
        mock: {
            crumbs: 'Jurídico / Peticionamento',
            screen: 'Pacote de protocolo',
            chips: ['PJe', 'TJSP'],
            action: 'Confirmar ato',
            columns: ['Item', 'Tamanho', 'Conferência', 'Situação'],
            mono: [1],
            rows: [
                row(['Contestação (PDF/A)', '1,2 MB', 'Assinatura válida'], 'Pronto', 'ok'),
                row(['Procuração', '210 KB', 'Assinatura válida'], 'Pronto', 'ok'),
                row(['Documentos pessoais', '480 KB', 'Legível'], 'Pronto', 'ok'),
                row(['Guia de custas', '96 KB', 'Valor conferido'], 'Pronto', 'ok'),
            ],
            asideTitle: 'Aguardando confirmação',
            asideText: 'Tudo conferido. O protocolo depende da confirmação da advogada responsável.',
        },
    },
    {
        id: 'portal',
        label: 'Portal do cliente',
        icon: 'M4 4h16v12H4zM8 20h8M12 16v4',
        title: 'O cliente acompanha sem precisar ligar',
        lead: 'Acesso sem senha, andamentos explicados em português claro e documentos enviados direto para o cofre.',
        features: [
            { t: 'Acesso sem senha', d: 'Link por e-mail e código de verificação.' },
            { t: 'Linguagem simples', d: 'Explicações revisadas por um advogado antes de chegar ao cliente.' },
            { t: 'Documentos e dados', d: 'Envio de documentos e pedidos de dados pessoais pela LGPD.' },
        ],
        mock: {
            crumbs: 'Portal do cliente / Meu processo',
            screen: 'Atualizações',
            chips: ['Andamentos', 'Documentos'],
            action: 'Enviar documento',
            columns: ['Atualização', 'Data', 'Explicação', 'Situação'],
            mono: [1],
            rows: [
                row(['Audiência de conciliação marcada', '14/04/2027', 'Revisada'], 'Novo', 'info'),
                row(['A outra parte apresentou defesa', '02/04/2027', 'Revisada'], 'Lido', 'ok'),
                row(['RG e comprovante de residência', '28/03/2027', 'Não se aplica'], 'Enviados', 'ok'),
                row(['Procuração', '20/03/2027', 'Não se aplica'], 'Assinar', 'warn'),
            ],
            asideTitle: 'Em linguagem simples',
            asideText: '“O juiz marcou uma audiência para tentar um acordo. Você precisa comparecer.”',
        },
    },
];

export const CONNECTORS = [
    {
        t: 'WhatsApp',
        d: 'Atendimento com assistente de IA e caixa de entrada da equipe.',
        icon: 'M21 12a9 9 0 0 1-13.5 7.8L3 21l1.2-4.5A9 9 0 1 1 21 12z',
    },
    {
        t: 'Assinatura eletrônica',
        d: 'Envio de PDFs aprovados para assinatura hospedada.',
        icon: 'M3 17c3-3 5 1 8-2s3-6 6-4M15 5l4 4M4 21h16',
    },
    {
        t: 'Boleto e PIX',
        d: 'Cobranças com baixa automática pelo retorno do banco.',
        icon: 'M3 6h18v12H3zM3 10h18M7 15h3',
    },
    {
        t: 'Andamentos processuais',
        d: 'Movimentações diárias dos processos do próprio escritório.',
        icon: 'M3 12h4l3-8 4 16 3-8h4',
    },
    {
        t: 'Microsoft 365 e DMS',
        d: 'Arquivos externos disponíveis para os agentes, com permissões.',
        icon: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
    },
    {
        t: 'Certificado digital',
        d: 'ICP-Brasil A3 em nuvem ou A1 sob custódia opcional.',
        icon: 'M12 3l8 4v5c0 5-3.5 8-8 9-4.5-1-8-4-8-9V7zM9 12l2 2 4-4',
    },
];
