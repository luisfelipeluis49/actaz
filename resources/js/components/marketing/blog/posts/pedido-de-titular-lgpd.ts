import type { Post } from '../types';

export const pedidoDeTitularLgpd: Post = {
    slug: 'como-responder-a-um-pedido-de-titular-dentro-do-prazo',
    topic: 'LGPD',
    title: 'Como responder a um pedido de titular dentro do prazo',
    lead: 'Identificação, exportação e anonimização com dupla aprovação, passo a passo, para o escritório que recebe um pedido com base na LGPD.',
    publishedAt: '2026-12-21',
    cover: { kind: 'text', text: '15 dias', tone: 'floresta' },
    body: [
        {
            kind: 'p',
            text: 'Um ex-cliente escreve pedindo cópia de tudo o que o escritório guarda sobre ele. Outro pede que os dados sejam apagados. Os dois pedidos têm base na Lei Geral de Proteção de Dados (Lei 13.709/2018), e o escritório, como controlador, precisa responder.',
        },
        { kind: 'h2', id: 'direitos', text: 'O que o titular pode pedir' },
        {
            kind: 'p',
            text: 'O art. 18 da LGPD lista os direitos do titular: confirmar se há tratamento, acessar os dados, corrigir o que está errado, pedir anonimização, bloqueio ou eliminação do que for desnecessário, e receber os dados em formato que permita a portabilidade. O pedido é gratuito para o titular (art. 18, § 5º).',
        },
        { kind: 'h2', id: 'prazo', text: 'Qual é o prazo' },
        {
            kind: 'p',
            text: 'Para a confirmação de existência e o acesso aos dados, a lei dá dois caminhos: uma resposta imediata, em formato simplificado, ou uma declaração completa em até 15 dias.',
        },
        {
            kind: 'law',
            source: 'LGPD, art. 19, II',
            text: 'por meio de declaração clara e completa, que indique a origem dos dados, a inexistência de registro, os critérios utilizados e a finalidade do tratamento, observados os segredos comercial e industrial, fornecida no prazo de até 15 (quinze) dias, contado da data do requerimento do titular.',
        },
        {
            kind: 'p',
            text: 'Quando não for possível atender de imediato, o controlador responde explicando as razões de fato ou de direito que impedem a providência (art. 18, § 4º). Ficar em silêncio não é uma opção.',
        },
        { kind: 'h2', id: 'passos', text: 'Quatro passos para responder' },
        {
            kind: 'points',
            items: [
                {
                    t: 'Registrar o pedido.',
                    d: 'Anote a data do requerimento e o canal de entrada. O prazo de 15 dias conta dessa data.',
                },
                {
                    t: 'Confirmar a identidade.',
                    d: 'Entregar dados a quem não é o titular é um incidente. Confira a identidade ou a procuração antes de qualquer envio.',
                },
                {
                    t: 'Reunir os dados.',
                    d: 'Cadastro, contatos, documentos e financeiro. Exporte tudo em um arquivo que o titular consiga abrir.',
                },
                {
                    t: 'Decidir o que pode ser eliminado.',
                    d: 'O que a lei manda guardar continua guardado. O restante é eliminado ou anonimizado, com registro da decisão.',
                },
            ],
        },
        { kind: 'h2', id: 'eliminar', text: 'Nem tudo pode ser apagado' },
        {
            kind: 'p',
            text: 'O escritório tem motivos legítimos para conservar parte dos dados mesmo depois de um pedido de eliminação: cumprimento de obrigação legal ou regulatória (art. 16, I) e exercício regular de direitos em processo judicial, administrativo ou arbitral (art. 7º, VI). Documentos de processos, registros fiscais e a prova da prestação do serviço entram aqui. A resposta ao titular deve dizer o que foi eliminado e o que foi mantido, com o fundamento.',
        },
        {
            kind: 'pull',
            text: 'Eliminar dados é uma decisão que não se desfaz. Por isso ela pede duas pessoas.',
        },
        { kind: 'h2', id: 'actaz', text: 'Como o ActaZ trata o pedido' },
        {
            kind: 'p',
            text: 'No ActaZ, cada pedido de titular entra em um registro próprio, com a data e o prazo. A exportação reúne os dados da pessoa em um só arquivo. A anonimização só acontece depois de dupla aprovação, e o histórico mostra quem pediu, quem aprovou e quando.',
        },
    ],
    closing: {
        text: 'Os controles de privacidade do sistema estão descritos em',
        linkLabel: 'Segurança e LGPD',
        href: '/seguranca',
    },
    ctaTitle: 'Veja o registro de pedidos de titulares no ActaZ',
};
