/**
 * The product screens of the marketing site: real ERP captures of a fictional firm, built by
 * `scripts/build-marketing-screens.sh`. `width` and `height` are the pixels of the larger AVIF
 * (2x), so a screen is never shown wider than half of `width`. `phone` is a narrower crop of the
 * same subject, served below 640px so the text stays readable.
 */
export type Shot = { name: string; width: number; height: number };

export type Screen = Shot & {
    /** Visible caption, next to "Dados fictícios". */
    title: string;
    alt: string;
    phone?: Shot;
};

const DOCUMENTS_PHONE: Shot = { name: 'documentos-cel', width: 482, height: 500 };

export const SCREENS = {
    inicio: {
        name: 'inicio',
        width: 2880,
        height: 1800,
        title: 'Tela inicial',
        alt: 'Tela inicial do ActaZ com os prazos fatais da semana, as intimações não lidas, as horas, os valores a receber, os próximos prazos e o assistente jurídico.',
    },
    calculo: {
        name: 'calculo',
        width: 1432,
        height: 1320,
        title: 'Cálculo de prazo',
        alt: 'Cálculo de prazo no ActaZ a partir de uma publicação: cada dia aparece com a regra aplicada, até chegar ao prazo interno e ao fatal.',
        phone: { name: 'calculo-cel', width: 660, height: 1196 },
    },
    funil: {
        name: 'funil',
        width: 1410,
        height: 1250,
        title: 'Funil de atendimento',
        alt: 'Funil de atendimento do ActaZ, com cada oportunidade na coluna da sua etapa, com cliente, área e responsável.',
        phone: { name: 'funil-cel', width: 940, height: 910 },
    },
    fluxo: {
        name: 'fluxo',
        width: 1494,
        height: 890,
        title: 'Fluxo de caixa',
        alt: 'Gráfico de fluxo de caixa do ActaZ com o que já entrou e saiu e o saldo previsto para os próximos meses.',
        phone: { name: 'fluxo-cel', width: 1040, height: 648 },
    },
    plano: {
        name: 'plano',
        width: 876,
        height: 834,
        title: 'Plano do assistente',
        alt: 'Assistente do ActaZ com um plano em duas etapas que espera o botão Aprovar e executar.',
    },
    resposta: {
        name: 'resposta',
        width: 1222,
        height: 942,
        title: 'Resposta do assistente',
        alt: 'Resposta do assistente do ActaZ sobre o que vence primeiro em um processo, com as fontes numeradas dentro do texto.',
        phone: { name: 'resposta-cel', width: 876, height: 280 },
    },
    documentos: {
        name: 'documentos',
        width: 1494,
        height: 756,
        title: 'Cofre de documentos',
        alt: 'Cofre de documentos do ActaZ com o nome, o estado, a versão e o código de integridade de um arquivo.',
        phone: DOCUMENTS_PHONE,
    },
    peticao: {
        name: 'peticao',
        width: 1074,
        height: 682,
        title: 'Confirmação do pacote',
        alt: 'Confirmação humana no ActaZ: o pacote de petição só segue depois que uma pessoa declara que revisou tudo e confirma.',
    },
    portal: {
        name: 'portal',
        width: 1740,
        height: 1126,
        title: 'Portal do cliente',
        alt: 'Portal do cliente do ActaZ no computador, com o resumo escrito pelo escritório, os documentos pedidos e os prazos do processo.',
    },
    portalCelular: {
        name: 'portal-celular',
        width: 780,
        height: 1688,
        title: 'Portal no celular',
        alt: 'Portal do cliente do ActaZ aberto no celular, com o processo explicado em linguagem simples.',
    },
    integracoes: {
        name: 'integracoes',
        width: 1500,
        height: 1098,
        title: 'API e webhooks',
        alt: 'Tela de API e webhooks do ActaZ, em que cada token de acesso recebe só as permissões escolhidas.',
        phone: { name: 'integracoes-cel', width: 704, height: 512 },
    },
    audiencias: {
        name: 'audiencias',
        width: 1200,
        height: 1048,
        title: 'Audiências',
        alt: 'Lista de audiências no ActaZ, com data, horário, tipo e processo de cada uma.',
        phone: { name: 'audiencias-cel', width: 650, height: 1048 },
    },
    trabalhista: {
        name: 'trabalhista',
        width: 1500,
        height: 1344,
        title: 'Processo trabalhista',
        alt: 'Processo trabalhista no ActaZ, com prazos, tarefas e audiência em ordem de data.',
        phone: { name: 'trabalhista-cel', width: 962, height: 686 },
    },
    tributario: {
        name: 'tributario',
        width: 1500,
        height: 1006,
        title: 'Processo tributário',
        alt: 'Processo tributário no ActaZ, com a próxima tarefa e o próximo prazo logo no começo da página.',
        phone: { name: 'tributario-cel', width: 962, height: 420 },
    },
    // The clause cards run the full width of the window, so phones get a document card instead.
    clausulas: {
        name: 'clausulas',
        width: 2140,
        height: 1266,
        title: 'Cláusulas e documentos',
        alt: 'Textos do escritório no ActaZ, cada um identificado pelo nome e pela versão.',
        phone: DOCUMENTS_PHONE,
    },
    sigilo: {
        name: 'sigilo',
        width: 2148,
        height: 1406,
        title: 'Processo sigiloso',
        alt: 'Processo sigiloso no ActaZ, com o registro de quem o abriu, em que tela e quando.',
        phone: { name: 'sigilo-cel', width: 1050, height: 786 },
    },
} satisfies Record<string, Screen>;

export type ScreenId = keyof typeof SCREENS;
