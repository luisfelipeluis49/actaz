import type { Post } from '../types';

export const djenDjesDomicilio: Post = {
    slug: 'djen-djes-e-domicilio-judicial-de-onde-vem-as-intimacoes',
    topic: 'Publicações',
    title: 'DJEN, DJEs e Domicílio Judicial: de onde vêm as intimações',
    lead: 'O que cada fonte publica, o que muda na contagem do prazo e como organizar a triagem da equipe para que nenhuma intimação fique sem dono.',
    publishedAt: '2026-12-21',
    cover: { kind: 'text', text: 'DJEN', tone: 'lime' },
    body: [
        {
            kind: 'p',
            text: 'Até pouco tempo, acompanhar publicações era ler o diário de cada tribunal. Hoje as comunicações processuais chegam por mais de um caminho, e cada caminho tem a sua regra. Saber de onde vem a intimação é o primeiro passo para contar o prazo certo.',
        },
        { kind: 'h2', id: 'fontes', text: 'Três fontes, três papéis' },
        {
            kind: 'points',
            items: [
                {
                    t: 'DJEN.',
                    d: 'O Diário de Justiça Eletrônico Nacional, mantido pelo CNJ, reúne em um só lugar as publicações dos tribunais. É a regra para as intimações que não precisam ser pessoais.',
                },
                {
                    t: 'Domicílio Judicial Eletrônico.',
                    d: 'É o endereço eletrônico em que a parte recebe citações e as comunicações que a lei exige que sejam pessoais.',
                },
                {
                    t: 'Diários estaduais (DJEs).',
                    d: 'Alguns tribunais ainda publicam parte dos atos no próprio diário. Enquanto isso durar, ele continua na rotina de leitura.',
                },
            ],
        },
        {
            kind: 'p',
            text: 'A Resolução CNJ 455/2022, com as alterações da Resolução 569/2024, organiza esse desenho: o DJEN para as publicações e o Domicílio para as comunicações pessoais. O cronograma de adoção varia entre os tribunais, por isso vale conferir as normas de cada um.',
        },
        { kind: 'h2', id: 'prazo', text: 'O que muda na contagem do prazo' },
        {
            kind: 'p',
            text: 'Na publicação em diário eletrônico, a data da publicação é o primeiro dia útil seguinte ao da disponibilização, e o prazo começa no primeiro dia útil depois da publicação (CPC, art. 224, §§ 2º e 3º). Uma intimação disponibilizada na sexta-feira é publicada na segunda, e o primeiro dia do prazo é a terça.',
        },
        {
            kind: 'p',
            text: 'No Domicílio Judicial Eletrônico a lógica é outra: o prazo depende da consulta à comunicação, e há prazo para que a consulta aconteça. Confundir as duas regras adianta ou atrasa o vencimento.',
        },
        {
            kind: 'pull',
            text: 'A mesma intimação, lida em fontes diferentes, pode ter datas de início diferentes. A fonte faz parte do prazo.',
        },
        { kind: 'h2', id: 'nomes', text: 'O nome e o número da OAB' },
        {
            kind: 'p',
            text: 'A publicação precisa trazer os nomes das partes e dos advogados, com o número de inscrição na OAB, sob pena de nulidade (CPC, art. 272, § 2º). Na prática, isso significa monitorar todas as grafias: nome completo, nome abreviado, sociedade de advogados e cada inscrição suplementar.',
        },
        { kind: 'h2', id: 'triagem', text: 'Como organizar a triagem' },
        {
            kind: 'points',
            items: [
                {
                    t: 'Uma fila só.',
                    d: 'Todas as fontes caem na mesma lista. Ninguém precisa lembrar de abrir três sistemas.',
                },
                {
                    t: 'Um responsável por item.',
                    d: 'Cada publicação é vinculada a um processo e distribuída a uma pessoa.',
                },
                {
                    t: 'Prazo criado na triagem.',
                    d: 'Quem classifica o ato já gera o prazo, com a data calculada por regra.',
                },
                {
                    t: 'Conferência antes do protocolo.',
                    d: 'Uma segunda pessoa confere o prazo e a peça. É a dupla checagem.',
                },
            ],
        },
        {
            kind: 'p',
            text: 'No ActaZ, as publicações do DJEN, dos DJEs e do Domicílio entram na mesma fila de triagem, com monitoramento dos nomes cadastrados. O prazo nasce da publicação e guarda a fonte e a data em que ela foi lida.',
        },
    ],
    closing: {
        text: 'A fila de triagem e o cálculo de prazos estão em',
        linkLabel: 'Jurídico',
        href: '/produtos#juridico',
    },
    ctaTitle: 'Veja a triagem de publicações funcionando no ActaZ',
};
