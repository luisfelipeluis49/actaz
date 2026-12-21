import type { Post } from '../types';

export const agentesQueCitamFontes: Post = {
    slug: 'agentes-que-citam-fontes-e-descartam-o-que-nao-confere',
    topic: 'Inteligência artificial',
    title: 'Agentes que citam fontes e descartam o que não confere',
    lead: 'Bases oficiais, verificação de citações e aprovação humana: o que um agente de IA precisa ter para trabalhar dentro de um escritório de advocacia.',
    publishedAt: '2026-12-21',
    cover: { kind: 'photo', src: 'contract', alt: 'Mão assinando um contrato com caneta', w: 1000, h: 668 },
    body: [
        {
            kind: 'p',
            text: 'Já houve petições protocoladas com precedentes que não existem, escritos por uma IA com toda a aparência de verdade: número, relator e data. O problema não é usar IA. É usar um texto que ninguém conferiu.',
        },
        { kind: 'h2', id: 'por-que', text: 'Por que a IA inventa citações' },
        {
            kind: 'p',
            text: 'Um modelo de linguagem produz o texto mais provável para o pedido que recebeu. Uma citação tem um formato previsível, então o modelo consegue escrever uma que parece correta sem que ela exista. Pedir “não invente” no comando não resolve, porque o modelo não sabe o que inventou.',
        },
        { kind: 'h2', id: 'tres-regras', text: 'Três regras para um agente confiável' },
        {
            kind: 'points',
            items: [
                {
                    t: 'Fontes fechadas.',
                    d: 'O agente só cita o que encontrou em uma base conhecida: súmulas, temas repetitivos, legislação federal e os documentos do próprio escritório.',
                },
                {
                    t: 'Verificação por código.',
                    d: 'Cada citação da resposta é conferida contra a base. A que não confere é descartada antes de chegar ao advogado.',
                },
                {
                    t: 'Aprovação humana.',
                    d: 'O agente mostra o plano, espera a aprovação e só então segue. Ele lê; não altera o processo sozinho.',
                },
            ],
        },
        {
            kind: 'pull',
            text: 'A IA propõe e o advogado decide. A citação que não pode ser conferida não entra na minuta.',
        },
        { kind: 'h2', id: 'responsabilidade', text: 'A responsabilidade continua com o advogado' },
        {
            kind: 'p',
            text: 'Quem assina a peça responde por ela. O Conselho Federal da OAB recomenda, desde 2024, que o advogado revise o que a IA generativa produz e preserve o sigilo das informações do cliente. Um agente bem construído facilita essa revisão: mostra de onde veio cada afirmação e deixa o texto aberto para edição.',
        },
        { kind: 'h2', id: 'sigilo', text: 'O que nunca chega à IA' },
        {
            kind: 'p',
            text: 'Citar fontes não basta se os dados do cliente saem do escritório sem controle. No ActaZ, nomes, CPFs e contatos são removidos antes de qualquer envio a um provedor externo, e processos em segredo de justiça, documentos sigilosos e credenciais de tribunais nunca saem do sistema.',
        },
        { kind: 'h2', id: 'actaz', text: 'Como os agentes do ActaZ trabalham' },
        {
            kind: 'p',
            text: 'Quatro especialistas leem os dados do escritório: processo, prazos, documentos e financeiro. Cada um propõe um plano em passos, cita as fontes de cada trecho e só executa depois da aprovação. As citações que não existem nas bases oficiais são descartadas automaticamente, e o histórico da sessão fica registrado.',
        },
    ],
    closing: {
        text: 'Os agentes e as fontes que eles consultam estão em',
        linkLabel: 'Agentes de IA',
        href: '/produtos#agentes',
    },
    ctaTitle: 'Veja um agente montar o plano e citar as fontes',
};
