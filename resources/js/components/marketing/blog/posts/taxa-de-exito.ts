import type { Post } from '../types';

export const taxaDeExito: Post = {
    slug: 'taxa-de-exito-com-os-dados-do-proprio-escritorio',
    topic: 'Gestão',
    title: 'Taxa de êxito com os dados do próprio escritório',
    lead: 'Por área, tribunal e responsável, com grupos pequenos ocultados: como medir resultado sem tirar conclusões de amostras que não dizem nada.',
    publishedAt: '2026-12-21',
    cover: { kind: 'text', text: 'Êxito', tone: 'surface' },
    body: [
        {
            kind: 'p',
            text: '“Qual é a nossa taxa de êxito?” parece uma pergunta simples. Para respondê-la, o escritório precisa decidir antes o que conta como êxito, quais processos entram na conta e a partir de quantos casos o número merece confiança.',
        },
        { kind: 'h2', id: 'definir', text: 'Primeiro, definir êxito' },
        {
            kind: 'p',
            text: 'Procedência total é êxito. E a procedência parcial? E o acordo? Para quem defende o réu, reduzir a condenação pode ser o melhor resultado possível. Não existe definição única; existe a definição do escritório, escrita e aplicada do mesmo jeito a todos os processos.',
        },
        {
            kind: 'points',
            items: [
                {
                    t: 'Resultado registrado no encerramento.',
                    d: 'Cada processo encerrado recebe um resultado de uma lista fechada, e não um texto livre.',
                },
                {
                    t: 'Polo do cliente.',
                    d: 'O mesmo desfecho é vitória para um lado e derrota para o outro. A conta precisa saber de que lado o escritório estava.',
                },
                {
                    t: 'Só processos encerrados.',
                    d: 'Casos em andamento ficam fora do denominador, para não distorcer a taxa.',
                },
            ],
        },
        { kind: 'h2', id: 'cortes', text: 'Os cortes que ajudam a decidir' },
        {
            kind: 'p',
            text: 'A taxa geral diz pouco. O que orienta decisões é o corte: por área de atuação, por tribunal, por tipo de ação e por responsável. É assim que o escritório descobre onde uma tese funciona, onde vale propor acordo mais cedo e que tipo de caso precisa de outra estratégia.',
        },
        { kind: 'h2', id: 'amostra', text: 'O cuidado com grupos pequenos' },
        {
            kind: 'p',
            text: 'Dois processos ganhos em dois dão 100% de êxito, e isso não quer dizer nada. Com poucos casos, uma única decisão muda a taxa inteira. Há ainda um segundo problema: em grupos muito pequenos, o número acaba apontando para um processo ou para uma pessoa específica.',
        },
        {
            kind: 'pull',
            text: 'Uma taxa calculada sobre três processos é uma história, e não uma estatística.',
        },
        {
            kind: 'p',
            text: 'A solução é ocultar os grupos que não atingem um número mínimo de casos. O relatório mostra que o grupo existe, mas não exibe a taxa. Quem lê não toma decisão com base em ruído, e ninguém é avaliado por dois processos.',
        },
        { kind: 'h2', id: 'uso', text: 'Para que o número serve, e para que não serve' },
        {
            kind: 'p',
            text: 'A taxa de êxito é um instrumento de gestão interna. Ela ajuda a precificar, a distribuir casos e a rever estratégias. Não serve como promessa a clientes: as regras de publicidade da OAB (Provimento 205/2021) vedam a divulgação que prometa resultados, e cada caso tem as suas particularidades.',
        },
        {
            kind: 'p',
            text: 'No ActaZ, a jurimetria usa os processos encerrados do próprio escritório. A taxa aparece por área, tribunal e responsável, e os grupos pequenos ficam ocultos. Nenhum dado de outro escritório entra na conta.',
        },
    ],
    closing: {
        text: 'Relatórios e jurimetria para sócios e gestão estão em',
        linkLabel: 'Soluções por equipe',
        href: '/solucoes#equipes',
    },
    ctaTitle: 'Veja os relatórios de resultado no ActaZ',
};
