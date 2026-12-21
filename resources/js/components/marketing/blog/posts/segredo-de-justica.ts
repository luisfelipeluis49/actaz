import type { Post } from '../types';

export const segredoDeJustica: Post = {
    slug: 'segredo-de-justica-dentro-do-software-do-escritorio',
    topic: 'Sigilo',
    title: 'Segredo de justiça dentro do software do escritório',
    lead: 'Criptografia, visibilidade restrita e registro de cada acesso: como o sigilo do processo se traduz em controles concretos dentro do sistema.',
    publishedAt: '2026-12-21',
    cover: { kind: 'photo', src: 'books', alt: 'Estante de livros antigos em luz baixa', w: 1000, h: 667 },
    body: [
        {
            kind: 'p',
            text: 'Um processo de família, uma disputa societária em arbitragem, um caso com dados de saúde. No fórum, o segredo de justiça limita quem pode ver os autos. Dentro do escritório, essa proteção depende do software e de quem tem acesso a ele.',
        },
        { kind: 'h2', id: 'lei', text: 'O que a lei protege' },
        {
            kind: 'p',
            text: 'A regra é a publicidade dos atos processuais. O art. 189 do CPC lista as exceções: processos em que o interesse público ou social exigir, os de família (casamento, divórcio, união estável, filiação, alimentos e guarda), os que tragam dados protegidos pelo direito à intimidade e os de arbitragem com confidencialidade comprovada.',
        },
        {
            kind: 'law',
            source: 'CPC, art. 189, § 1º',
            text: 'O direito de consultar os autos de processo que tramite em segredo de justiça e de pedir certidões de seus atos é restrito às partes e aos seus procuradores.',
        },
        {
            kind: 'p',
            text: 'Além do segredo de justiça, há o sigilo profissional. O Código de Ética e Disciplina da OAB impõe ao advogado o dever de guardar sigilo dos fatos de que tome conhecimento no exercício da profissão. Esse dever vale para todos os clientes, não só para os processos sigilosos.',
        },
        { kind: 'h2', id: 'riscos', text: 'Onde o sigilo se perde no dia a dia' },
        {
            kind: 'points',
            items: [
                {
                    t: 'Acesso amplo demais.',
                    d: 'Todo o escritório enxerga todos os processos, inclusive estagiários e áreas que não atuam no caso.',
                },
                {
                    t: 'Cópias fora do sistema.',
                    d: 'Peças e documentos circulam por e-mail e aplicativos de mensagem, sem registro de quem recebeu.',
                },
                {
                    t: 'Falta de rastro.',
                    d: 'Quando surge uma dúvida, ninguém consegue dizer quem abriu aquele processo e quando.',
                },
            ],
        },
        { kind: 'h2', id: 'controles', text: 'Quatro controles que o software precisa ter' },
        {
            kind: 'points',
            items: [
                {
                    t: 'Nível de sigilo por processo.',
                    d: 'Normal, confidencial ou sigiloso, definido no cadastro e herdado pelos documentos.',
                },
                {
                    t: 'Visibilidade restrita.',
                    d: 'O processo sigiloso aparece apenas para a equipe designada. Para os demais, ele não existe nas buscas nem nos relatórios.',
                },
                {
                    t: 'Criptografia.',
                    d: 'Os dados sensíveis do processo ficam criptografados no banco, e não apenas na transmissão.',
                },
                {
                    t: 'Registro de acesso.',
                    d: 'Cada abertura fica anotada, com pessoa, data e hora, em um histórico que não pode ser editado.',
                },
            ],
        },
        {
            kind: 'pull',
            text: 'Sigilo que depende da memória de cada pessoa não é um controle. É uma esperança.',
        },
        { kind: 'h2', id: 'emergencia', text: 'E quando alguém de fora da equipe precisa entrar' },
        {
            kind: 'p',
            text: 'Férias, licenças e urgências acontecem. A saída é o acesso emergencial: a pessoa pede o acesso, escreve a justificativa, e a autorização expira sozinha em 24 horas. O pedido e a justificativa ficam no histórico.',
        },
        {
            kind: 'p',
            text: 'No ActaZ, processos sigilosos têm dados criptografados, visibilidade restrita e registro de cada acesso. Eles também ficam fora do alcance da IA: nenhum conteúdo de processo em segredo de justiça é enviado a provedores externos.',
        },
    ],
    closing: {
        text: 'Todos os controles de acesso e de auditoria estão em',
        linkLabel: 'Segurança',
        href: '/seguranca',
    },
    ctaTitle: 'Veja os controles de sigilo funcionando no ActaZ',
};
