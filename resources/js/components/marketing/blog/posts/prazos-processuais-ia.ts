import type { Post } from '../types';

export const prazosProcessuaisIa: Post = {
    slug: 'prazos-processuais-nao-devem-ser-calculados-por-ia',
    topic: 'Prazos',
    title: 'Por que prazos processuais não devem ser calculados por IA',
    lead: 'Dias úteis, feriados locais e suspensões de expediente: como um motor de regras conta prazos com o calendário de cada tribunal, e por que isso precisa ser verificável.',
    publishedAt: '2026-12-21',
    cover: { kind: 'art219' },
    body: [
        {
            kind: 'p',
            text: 'Perder um prazo é o erro mais caro da advocacia. Por isso a pergunta “quando vence?” não admite uma resposta aproximada. Ela precisa ser a mesma hoje e amanhã, e alguém tem que conseguir conferir como se chegou a ela.',
        },
        { kind: 'h2', id: 'regra', text: 'A regra é simples, o calendário não' },
        {
            kind: 'p',
            text: 'O Código de Processo Civil conta os prazos processuais em dias úteis (art. 219), exclui o dia do começo e inclui o dia do vencimento (art. 224). A contagem começa no primeiro dia útil depois da publicação.',
        },
        {
            kind: 'law',
            source: 'CPC, art. 219',
            text: 'Na contagem de prazo em dias, estabelecido por lei ou pelo juiz, computar-se-ão somente os dias úteis.',
        },
        {
            kind: 'p',
            text: 'O difícil é saber quais dias são úteis. Sábados, domingos e dias sem expediente forense não contam (art. 216). O recesso de 20 de dezembro a 20 de janeiro suspende os prazos (art. 220). E cada tribunal tem os seus feriados: na Justiça Federal, por exemplo, a Semana Santa vai da quarta-feira ao domingo de Páscoa (Lei 5.010/1966, art. 62).',
        },
        { kind: 'h2', id: 'ia', text: 'Onde um modelo de linguagem erra' },
        {
            kind: 'p',
            text: 'Um modelo de linguagem escreve o texto mais provável. Ele não consulta o calendário do tribunal, e pode dar duas respostas diferentes para a mesma pergunta. Três erros aparecem com frequência:',
        },
        {
            kind: 'points',
            items: [
                {
                    t: 'Feriado local ignorado.',
                    d: 'O feriado municipal ou a suspensão de expediente daquele dia não estão no texto que o modelo viu.',
                },
                { t: 'Dia do começo contado.', d: 'A soma parece certa, mas está um dia adiantada ou atrasada.' },
                {
                    t: 'Resposta sem memória de cálculo.',
                    d: 'Vem uma data, sem a lista dos dias contados e dos dias pulados.',
                },
            ],
        },
        {
            kind: 'pull',
            text: 'Uma data de prazo só serve se outra pessoa conseguir refazer a conta e chegar ao mesmo dia.',
        },
        { kind: 'h2', id: 'motor', text: 'O que faz um motor de regras' },
        {
            kind: 'p',
            text: 'No ActaZ, a data do prazo vem de código determinístico. A mesma publicação, com o mesmo calendário, dá sempre o mesmo vencimento. O motor parte da data da publicação, aplica o calendário do tribunal e guarda cada passo.',
        },
        {
            kind: 'p',
            text: 'No exemplo do topo desta página, a publicação é de 8 de março de 2027, uma segunda-feira. A contagem começa no dia 9. A sexta-feira, 26 de março, é feriado e não entra. O 15º dia útil cai em 30 de março. No TJSP, que também fecha na quinta-feira, cairia em 31 de março. Quem abre o prazo vê essa lista de dias, e a controladoria confere antes do protocolo.',
        },
        { kind: 'h2', id: 'papel', text: 'Onde a IA ajuda' },
        {
            kind: 'p',
            text: 'A IA continua útil ao redor do prazo: ler a intimação, sugerir qual é o ato e preparar a minuta com as fontes citadas. A data, a conferência e o protocolo ficam com regras fixas e com pessoas.',
        },
    ],
    closing: {
        text: 'Veja como isso aparece no produto em',
        linkLabel: 'Prazos e publicações',
        href: '/produtos#juridico',
    },
    ctaTitle: 'Veja o cálculo de prazos funcionando no ActaZ',
};
