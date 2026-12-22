/**
 * Copy of the home page (canvas Main.dc.html). The flow dates are an example; the module screens
 * are listed in screens.ts.
 */
import type { PillTone } from './blocks';
import type { TabDef } from './tabs';

export const HOME_TABS: TabDef[] = [
    {
        id: 'prazos',
        label: 'Prazos',
        text: 'Cada dia contado aparece com a regra usada. Nenhuma data é calculada por IA.',
    },
    {
        id: 'crm',
        label: 'CRM jurídico',
        text: 'Do primeiro contato ao contrato assinado, sem perder o fio da conversa.',
    },
    { id: 'fin', label: 'Financeiro', text: 'O que entrou, o que saiu e o que vem pela frente, em uma só tela.' },
    { id: 'ia', label: 'Agentes de IA', text: 'O assistente mostra o plano antes de começar. Você aprova ou cancela.' },
];

export const FLOW: { when: string; t: string; d: string; who: string; tone: PillTone; dot: string }[] = [
    {
        when: '05/03',
        t: 'Captura no DJEN',
        d: 'A intimação chega à fila de triagem do escritório.',
        who: 'Automático',
        tone: 'info',
        dot: 'bg-(--mk-link)',
    },
    {
        when: '08/03, 09h',
        t: 'Triagem',
        d: 'A controladoria confere o processo e define o ato.',
        who: 'Pessoa',
        tone: 'ink',
        dot: 'bg-(--mk-noite)',
    },
    {
        when: '08/03, 09h',
        t: 'Prazo calculado',
        d: 'Publicação em 08/03, 15 dias úteis no calendário do TJSP: vence em 31/03.',
        who: 'Regra fixa',
        tone: 'ink',
        dot: 'bg-(--mk-noite)',
    },
    {
        when: '12/03',
        t: 'Minuta com fontes',
        d: 'O agente propõe um plano e uma minuta citada.',
        who: 'IA, com aprovação',
        tone: 'gold',
        dot: 'bg-(--mk-lime)',
    },
    {
        when: '24/03',
        t: 'Dupla checagem',
        d: 'Uma segunda pessoa confere a peça e os anexos.',
        who: 'Pessoa',
        tone: 'ink',
        dot: 'bg-(--mk-noite)',
    },
    {
        when: '29/03',
        t: 'Protocolo e comprovante',
        d: 'A pessoa responsável confirma o envio e guarda o comprovante no cofre.',
        who: 'Pessoa',
        tone: 'ok',
        dot: 'bg-[#3f6212]',
    },
];

export const SECURITY_CARDS = [
    {
        t: 'Isolamento por escritório',
        d: 'Toda consulta é filtrada pelo escritório, com testes automatizados.',
        icon: 'M3 21h18M5 21V8l7-5 7 5v13M9 21v-6h6v6',
    },
    {
        t: 'Segredo de justiça',
        d: 'Dados criptografados, acesso restrito e registrado; nunca vão para a IA.',
        icon: 'M6 11V8a6 6 0 0 1 12 0v3M5 11h14v10H5zM12 15v2',
    },
    {
        t: 'Redação antes da IA',
        d: 'CPF, telefone e outros identificadores viram marcadores no texto antes do envio.',
        icon: 'M4 6h16M4 12h10M4 18h7M17 15l4 4M21 15l-4 4',
    },
    {
        t: 'Registro de atividades',
        d: 'Ações relevantes ficam em um log somente de inclusão.',
        icon: 'M8 4h11v16H8zM5 7v13h11M11 9h5M11 13h5',
    },
];

export const PHOTO_CARDS = [
    {
        photo: 'gavel',
        alt: 'Martelo de juiz de madeira sobre fundo escuro',
        width: 1000,
        height: 553,
        kicker: 'Para o contencioso',
        title: 'Publicações, prazos e audiências sob controle',
        text: 'Publicações do DJEN e do Domicílio Judicial, prazos em dias úteis e comprovante de protocolo guardado.',
    },
    {
        photo: 'meeting',
        alt: 'Equipe reunida em sala de reuniões com notebooks',
        width: 1000,
        height: 667,
        kicker: 'Para sócios e gestão',
        title: 'Do primeiro contato ao honorário recebido',
        text: 'CRM com funil e propostas, cobrança por boleto e PIX, conciliação, relatórios e jurimetria.',
    },
];
