/**
 * Copy of /solucoes (canvas Solucoes.dc.html): plans by firm size ("Sob consulta", no price), the
 * area tabs with their illustrations (fictitious data) and the team rows.
 */
import type { PillTone } from './blocks';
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
    { id: 'civel', label: 'Contencioso cível', text: 'Publicações, prazos, audiências e perícias.' },
    { id: 'trab', label: 'Trabalhista', text: 'Prazos da Justiça do Trabalho e cálculos.' },
    { id: 'trib', label: 'Tributário', text: 'Súmulas, temas e legislação federal versionada.' },
    { id: 'contr', label: 'Contratos e empresarial', text: 'Cláusulas, modelos, revisão e assinatura.' },
];

export const HEARINGS: {
    day: string;
    wd: string;
    t: string;
    where: string;
    time: string;
    mode: string;
    tone: PillTone;
}[] = [
    {
        day: '05',
        wd: 'seg',
        t: 'Conciliação, revisional bancária',
        where: '3ª Vara Cível do Foro Central, TJSP',
        time: '14h00',
        mode: 'Virtual',
        tone: 'info',
    },
    {
        day: '07',
        wd: 'qua',
        t: 'Instrução e julgamento',
        where: '1ª Vara de Família, TJRJ',
        time: '10h30',
        mode: 'Presencial',
        tone: 'gold',
    },
    {
        day: '08',
        wd: 'qui',
        t: 'Perícia contábil',
        where: 'Silva & Filhos Ltda., TRF3',
        time: '09h00',
        mode: 'Presencial',
        tone: 'gold',
    },
    {
        day: '09',
        wd: 'sex',
        t: 'Mediação, inventário',
        where: 'CEJUSC, TJSP',
        time: '15h00',
        mode: 'Virtual',
        tone: 'info',
    },
];

export const CALC_INPUTS = [
    { l: 'Salário mensal', v: 'R$ 4.200,00' },
    { l: 'Admissão', v: '03/02/2023' },
    { l: 'Desligamento', v: '15/03/2027' },
    { l: 'Saldo do FGTS', v: 'R$ 16.128,00' },
];

export const CALC_OUTPUTS = [
    { l: 'Saldo de salário', how: '15 dias de março', v: 'R$ 2.100,00' },
    { l: 'Aviso prévio indenizado', how: '30 dias + 3 por ano completo = 42 dias', v: 'R$ 5.880,00' },
    { l: 'Multa de 40% do FGTS', how: 'Sobre o saldo informado', v: 'R$ 6.451,20' },
];

export const CLAUSES: { k: string; got: string; want: string; s: string; tone: PillTone }[] = [
    { k: 'Reajuste', got: 'IGP-M anual', want: 'IPCA anual', s: 'Divergente', tone: 'warn' },
    { k: 'Multa rescisória', got: '30% do saldo', want: 'Até 10% do saldo', s: 'Divergente', tone: 'warn' },
    { k: 'Foro', got: 'Comarca de São Paulo', want: 'Comarca de São Paulo', s: 'Conforme', tone: 'ok' },
    { k: 'Vigência', got: '24 meses', want: 'Livre', s: 'Conforme', tone: 'ok' },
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
