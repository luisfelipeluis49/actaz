/**
 * Copy of /solucoes (canvas Solucoes.dc.html): plans by firm size ("Sob consulta", no price), the
 * area tabs (screens in screens.ts) and the team rows.
 */
import type { TabDef } from './tabs';

export type SizePlan = {
    plan: string;
    title: string;
    text: string;
    base: string;
    items: string[];
    featured?: boolean;
};

export const SIZE_PLANS: SizePlan[] = [
    {
        plan: 'Essencial',
        title: 'Advocacia autônoma',
        text: 'Para quem advoga sozinho e precisa de prazos e clientes sem planilhas paralelas.',
        base: 'Inclui:',
        items: ['Prazos e publicações', 'Processos e agenda', 'Cadastro de clientes', 'Cofre de documentos'],
    },
    {
        plan: 'Profissional',
        title: 'Escritórios em crescimento',
        text: 'Para equipes que dividem processos e precisam de atendimento e cobrança organizados.',
        base: 'Tudo do Essencial, mais:',
        items: ['CRM com funil e propostas', 'Boleto e PIX com baixa automática', 'Agentes de IA', 'Portal do cliente'],
        featured: true,
    },
    {
        plan: 'Escritório',
        title: 'Escritórios estruturados',
        text: 'Para escritórios com várias áreas, sócios e controles formais de acesso.',
        base: 'Tudo do Profissional, mais:',
        items: [
            'Perfis e segregação de funções',
            'Revisão periódica de acessos',
            'Relatórios gerenciais e jurimetria',
            'Peticionamento assistido',
        ],
    },
];

export const AREA_TABS: TabDef[] = [
    { id: 'civel', label: 'Contencioso cível', text: 'As audiências que vêm por aí, com data, horário e processo.' },
    { id: 'trab', label: 'Trabalhista', text: 'O que vem a seguir em cada reclamação, sem procurar em planilhas.' },
    {
        id: 'trib',
        label: 'Tributário',
        text: 'Cada processo fiscal com seu próximo passo, e a legislação federal para consultar.',
    },
    {
        id: 'contr',
        label: 'Contratos e empresarial',
        text: 'As cláusulas do escritório, cada uma com categoria e versão.',
    },
];

export const TEAMS = [
    {
        t: 'Sócios e gestão',
        d: 'Indicadores do escritório, conversão do funil, recebíveis e taxa de êxito por área, tribunal e responsável.',
        uses: ['Relatórios', 'Jurimetria', 'Financeiro'],
        img: 'meeting',
        w: 1000,
        h: 667,
        alt: 'Sócios em reunião com notebooks',
    },
    {
        t: 'Controladoria jurídica',
        d: 'Fila de triagem de publicações, distribuição de prazos e dupla checagem com comprovante de protocolo.',
        uses: ['Publicações', 'Prazos', 'Peticionamento'],
        img: 'desk-women',
        w: 1000,
        h: 667,
        alt: 'Duas profissionais revisando documentos ao notebook',
    },
    {
        t: 'Financeiro',
        d: 'Cobrança por boleto e PIX, conciliação bancária, repasses de valores de clientes e estimativa de impostos.',
        uses: ['Recebíveis', 'Conciliação', 'Impostos'],
        img: 'finance',
        w: 1000,
        h: 574,
        alt: 'Planilhas, calculadora e documentos fiscais sobre a mesa',
    },
    {
        t: 'Atendimento e comercial',
        d: 'Caixa de entrada multicanal, triagem inicial, distribuição de contatos e lembretes de retorno.',
        uses: ['CRM', 'WhatsApp', 'Propostas'],
        img: 'phone',
        w: 1000,
        h: 667,
        alt: 'Pessoa respondendo mensagens no celular ao lado do notebook',
    },
];
