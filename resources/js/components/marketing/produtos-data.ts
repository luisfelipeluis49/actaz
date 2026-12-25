/**
 * The seven product modules and the connectors of /produtos (canvas Produtos.dc.html).
 * Each claim describes what the ERP does today; the screens are listed in screens.ts.
 */
import type { ScreenId } from './screens';

export type ProductModule = {
    id: string;
    label: string;
    icon: string;
    title: string;
    lead: string;
    features: { t: string; d: string }[];
    screen: ScreenId;
};

export const MODULES: ProductModule[] = [
    {
        id: 'juridico',
        label: 'Jurídico',
        icon: 'M12 3v18M5 7h14M7 7l-3 7a3 3 0 0 0 6 0zM17 7l-3 7a3 3 0 0 0 6 0zM8 21h8',
        title: 'Prazos, publicações e processos em um só lugar',
        lead: 'As publicações chegam à fila do escritório, a equipe confere e o prazo é contado por regra fixa. Você vê cada dia contado e o motivo.',
        features: [
            {
                t: 'Prazos determinísticos',
                d: 'Dias úteis (Art. 219 CPC), feriados e suspensões de cada tribunal. Nenhum prazo é calculado por IA.',
            },
            {
                t: 'Publicações',
                d: 'DJEN e Domicílio Judicial Eletrônico, organizados em uma fila para a equipe revisar.',
            },
            { t: 'Processos', d: 'Partes, andamentos, audiências, perícias e alertas de processos parados.' },
        ],
        screen: 'calculo',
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
                d: 'Propostas versionadas, comparadas com a tabela mínima que o escritório cadastra.',
            },
        ],
        screen: 'funil',
    },
    {
        id: 'financeiro',
        label: 'Financeiro',
        icon: 'M3 6h18v12H3zM3 10h18M7 15h3',
        title: 'O dinheiro do escritório, claro e no mesmo lugar',
        lead: 'Do acordo de honorários ao dinheiro na conta: o que entrou, o que saiu e o que ainda vem.',
        features: [
            { t: 'Honorários', d: 'Contratuais, de sucumbência e por arbitramento, vinculados ao processo.' },
            { t: 'Boleto e PIX', d: 'Cobranças pela conta do próprio escritório no Asaas, com baixa automática.' },
            {
                t: 'Conciliação e impostos',
                d: 'Extrato OFX conciliado, livro-caixa e estimativa de impostos para o contador.',
            },
        ],
        screen: 'fluxo',
    },
    {
        id: 'agentes',
        label: 'Agentes de IA',
        icon: 'M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9zM19 16l.8 2.2L22 19l-2.2.8L19 22l-.8-2.2L16 19l2.2-.8z',
        title: 'O assistente mostra o plano antes de agir',
        lead: 'Pergunte sobre um processo. Ele propõe os passos, você aprova, e a resposta vem com as fontes.',
        features: [
            {
                t: 'Nada muda sozinho',
                d: 'O que for criado ou alterado vira uma proposta, que só vale depois da sua aprovação.',
            },
            { t: 'Fontes oficiais', d: 'Súmulas, temas e legislação federal; citações inexistentes são descartadas.' },
            {
                t: 'Memória do escritório',
                d: 'Busca nos documentos do próprio escritório, sem enviar processos sigilosos.',
            },
        ],
        screen: 'plano',
    },
    {
        id: 'cofre',
        label: 'Cofre e documentos',
        icon: 'M6 11V8a6 6 0 0 1 12 0v3M5 11h14v10H5zM12 15v2',
        title: 'Cada documento no seu lugar, com a versão certa',
        lead: 'Cada documento tem histórico imutável, nível de sigilo e regra de retenção, do rascunho ao arquivo.',
        features: [
            { t: 'Cofre criptografado', d: 'Armazenamento privado, versões imutáveis e registro de cada acesso.' },
            { t: 'Modelos e cláusulas', d: 'Minutas em PDF a partir da biblioteca de cláusulas do escritório.' },
            { t: 'Assinatura', d: 'Envio de PDFs aprovados para assinatura eletrônica hospedada.' },
        ],
        screen: 'documentos',
    },
    {
        id: 'peticionamento',
        label: 'Peticionamento assistido',
        icon: 'M14 3H6v18h12V7zM14 3v4h4M9 13l2 2 4-4',
        title: 'Nada é protocolado sem a sua confirmação',
        lead: 'O sistema ajuda a montar e conferir o pacote. Quem revisa, confirma e decide o envio é você.',
        features: [
            {
                t: 'Checklist por tribunal',
                d: 'Tribunal identificado pelo número CNJ e conferência prévia dos anexos.',
            },
            {
                t: 'Confirmação humana',
                d: 'Cada pacote é confirmado por uma pessoa, com conferência em segunda pessoa quando exigida.',
            },
            { t: 'Comprovante guardado', d: 'O recibo do protocolo fica no cofre, junto do processo.' },
        ],
        screen: 'peticao',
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
        screen: 'portal',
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
        d: 'Cobranças pela conta Asaas do escritório, com baixa automática.',
        icon: 'M3 6h18v12H3zM3 10h18M7 15h3',
    },
    {
        t: 'Andamentos processuais',
        d: 'Movimentações diárias dos processos do próprio escritório.',
        icon: 'M3 12h4l3-8 4 16 3-8h4',
    },
    {
        t: 'Microsoft 365',
        d: 'Arquivos do OneDrive e do SharePoint ao alcance do assistente, com permissões.',
        icon: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
    },
    {
        t: 'Certificado digital',
        d: 'ICP-Brasil A1 sob custódia opcional. A3 em nuvem: em desenvolvimento.',
        icon: 'M12 3l8 4v5c0 5-3.5 8-8 9-4.5-1-8-4-8-9V7zM9 12l2 2 4-4',
    },
];
