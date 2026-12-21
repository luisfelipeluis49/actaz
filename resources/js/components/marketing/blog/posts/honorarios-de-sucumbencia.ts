import type { Post } from '../types';

export const honorariosDeSucumbencia: Post = {
    slug: 'honorarios-de-sucumbencia-do-registro-ao-repasse',
    topic: 'Financeiro',
    title: 'Honorários de sucumbência: do registro ao repasse',
    lead: 'Do acordo de honorários ao título recebido e dividido: como registrar a sucumbência para que ela não se perca entre o processo e o financeiro.',
    publishedAt: '2026-12-21',
    cover: {
        kind: 'photo',
        src: 'finance',
        alt: 'Documentos fiscais e calculadora sobre a mesa',
        w: 1000,
        h: 574,
    },
    body: [
        {
            kind: 'p',
            text: 'A sentença sai, o cliente vence e os honorários de sucumbência são fixados. Meses depois, quando o valor é pago, ninguém lembra quem atuou em cada fase nem como a divisão foi combinada. O problema raramente é jurídico. É de registro.',
        },
        { kind: 'h2', id: 'de-quem', text: 'De quem são os honorários' },
        {
            kind: 'p',
            text: 'O Estatuto da Advocacia (Lei 8.906/1994, art. 22) prevê três espécies: honorários convencionados com o cliente, fixados por arbitramento judicial e de sucumbência. Os de sucumbência pertencem ao advogado, que tem direito autônomo para executá-los (art. 23).',
        },
        {
            kind: 'law',
            source: 'CPC, art. 85, § 14',
            text: 'Os honorários constituem direito do advogado e têm natureza alimentar, com os mesmos privilégios dos créditos oriundos da legislação do trabalho, sendo vedada a compensação em caso de sucumbência parcial.',
        },
        {
            kind: 'p',
            text: 'Em regra, o juiz fixa o valor entre 10% e 20% da condenação, do proveito econômico ou do valor atualizado da causa (art. 85, § 2º), e o tribunal pode majorá-lo no julgamento do recurso (§ 11). O advogado pode pedir que o pagamento seja feito em favor da sociedade de advogados que integra (§ 15).',
        },
        { kind: 'h2', id: 'registro', text: 'O que registrar, e quando' },
        {
            kind: 'points',
            items: [
                {
                    t: 'No contrato.',
                    d: 'O acordo de honorários diz como a sucumbência será tratada: se é do escritório, de quem atuou ou dividida, e em que proporção.',
                },
                {
                    t: 'Na decisão.',
                    d: 'Fixados os honorários, o valor entra como título a receber, ligado ao processo e à decisão que o fixou.',
                },
                {
                    t: 'No recurso.',
                    d: 'Se houver majoração, o título é atualizado, com a nova decisão anexada.',
                },
                {
                    t: 'No recebimento.',
                    d: 'O pagamento dá baixa no título e dispara a divisão combinada.',
                },
            ],
        },
        { kind: 'h2', id: 'divisao', text: 'A divisão entre quem atuou' },
        {
            kind: 'p',
            text: 'A regra de divisão precisa existir antes do dinheiro chegar. Percentuais por advogado, parcela do escritório e tratamento de quem saiu da sociedade devem estar escritos. Com a regra registrada, o repasse é uma conta, e não uma negociação.',
        },
        {
            kind: 'pull',
            text: 'Honorário fixado e não registrado é receita que depende da memória de alguém.',
        },
        { kind: 'h2', id: 'conciliacao', text: 'Recebimento e conciliação' },
        {
            kind: 'p',
            text: 'O valor pode chegar por alvará, depósito judicial ou pagamento direto. Em qualquer caso, ele deve ser conciliado com o extrato bancário e separado dos valores que pertencem ao cliente. Misturar as duas coisas é um risco contábil e ético.',
        },
        {
            kind: 'p',
            text: 'No ActaZ, os honorários contratuais, de sucumbência e por arbitramento ficam vinculados ao processo. O título nasce no financeiro, a baixa acontece na conciliação do extrato, e o repasse segue a divisão registrada, com os valores de clientes em controle separado.',
        },
    ],
    closing: {
        text: 'Honorários, cobrança e conciliação estão em',
        linkLabel: 'Financeiro',
        href: '/produtos#financeiro',
    },
    ctaTitle: 'Veja honorários e repasses funcionando no ActaZ',
};
