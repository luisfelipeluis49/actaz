/**
 * /recursos copy (canvas Recursos.dc.html). No article is published yet, so every card is a
 * non-link teaser labelled "Em breve"; help links go only to pages that exist.
 */
export type StripDay = { n: number; kind: 'day' | 'weekend' | 'holiday' | 'due' };

/** 22 to 31 March 2027, then 1 to 4 April: the Art. 219 illustration. */
export const STRIP_DAYS: StripDay[] = [
    ...Array.from({ length: 10 }, (_, index): StripDay => {
        const n = index + 22;
        if (n === 26) return { n, kind: 'holiday' };
        if (n === 30) return { n, kind: 'due' };
        return { n, kind: (n - 1) % 7 >= 5 ? 'weekend' : 'day' };
    }),
    // 3 and 4 April 2027 fall on Saturday and Sunday.
    ...[1, 2, 3, 4].map((n): StripDay => ({ n, kind: n >= 3 ? 'weekend' : 'day' })),
];

export const FEATURED = {
    cat: 'Guia de prazos',
    title: 'Por que prazos processuais não devem ser calculados por IA',
    text: 'Dias úteis, feriados locais e suspensões de expediente: como um motor de regras conta prazos com o calendário de cada tribunal, e por que isso precisa ser verificável.',
};

export type Teaser = {
    cat: string;
    title: string;
    text: string;
    media:
        | { kind: 'photo'; src: string; alt: string; w: number; h: number }
        | { kind: 'cover'; text: string; className: string };
};

export const TEASERS: Teaser[] = [
    {
        cat: 'LGPD',
        title: 'Como responder a um pedido de titular dentro do prazo',
        text: 'Identificação, exportação e anonimização com dupla aprovação, passo a passo.',
        media: { kind: 'cover', text: '15 dias', className: 'bg-(--mk-floresta) text-(--mk-lime)' },
    },
    {
        cat: 'Publicações',
        title: 'DJEN, DJEs e Domicílio Judicial: de onde vêm as intimações',
        text: 'O que cada fonte publica e como organizar a triagem da equipe.',
        media: { kind: 'cover', text: 'DJEN', className: 'bg-(--mk-lime) text-(--mk-noite)' },
    },
    {
        cat: 'Inteligência artificial',
        title: 'Agentes que citam fontes e descartam o que não confere',
        text: 'Bases oficiais, verificação de citações e aprovação humana.',
        media: { kind: 'photo', src: 'contract', alt: 'Mão assinando um contrato com caneta', w: 1000, h: 668 },
    },
    {
        cat: 'Sigilo',
        title: 'Segredo de justiça dentro do software do escritório',
        text: 'Criptografia, visibilidade restrita e registro de cada acesso.',
        media: { kind: 'photo', src: 'books', alt: 'Estante de livros antigos em luz baixa', w: 1000, h: 667 },
    },
    {
        cat: 'Financeiro',
        title: 'Honorários de sucumbência: do registro ao repasse',
        text: 'Do acordo de honorários ao título recebido e dividido.',
        media: { kind: 'photo', src: 'finance', alt: 'Documentos fiscais e calculadora sobre a mesa', w: 1000, h: 574 },
    },
    {
        cat: 'Gestão',
        title: 'Taxa de êxito com os dados do próprio escritório',
        text: 'Por área, tribunal e responsável, com grupos pequenos ocultados.',
        media: { kind: 'cover', text: 'Êxito', className: 'bg-(--mk-surface) text-(--mk-floresta)' },
    },
];

export const HELP_LINKS = [
    {
        t: 'Fale com a equipe',
        d: 'Dúvidas sobre o sistema e a demonstração.',
        href: '/contato',
        icon: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM9.5 9a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6M12 17h.01',
    },
    {
        t: 'Segurança e LGPD',
        d: 'Como os dados são protegidos hoje.',
        href: '/seguranca',
        icon: 'M12 3l8 4v5c0 5-3.5 8-8 9-4.5-1-8-4-8-9V7zM9 12l2 2 4-4',
    },
    {
        t: 'Produtos',
        d: 'O que cada módulo faz, com telas de exemplo.',
        href: '/produtos',
        icon: 'M4 4h16v16H4zM8 9h8M8 13h8M8 17h5',
    },
];
