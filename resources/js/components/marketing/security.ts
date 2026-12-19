/**
 * /seguranca copy (#210). Each section states an architectural property that exists in the
 * codebase today (ADRs 0003, 0011, 0014, 0017, 0019, 0046, 0050, 0051, 0075). No certification
 * or compliance seal is claimed.
 */
export type SecuritySection = { id: string; eyebrow: string; title: string; paragraphs: string[]; points: string[] };

export const SECURITY_INTRO = {
    eyebrow: 'Segurança e LGPD',
    title: 'Sigilo profissional tratado como requisito de engenharia',
    lead: 'Nesta página explicamos, sem jargão de marketing, como o ActaZ protege os dados do seu escritório e dos seus clientes. Não exibimos selos ou certificações que não temos.',
};

export const SECURITY_SECTIONS: SecuritySection[] = [
    {
        id: 'isolamento',
        eyebrow: 'Arquitetura',
        title: 'Isolamento entre escritórios',
        paragraphs: [
            'Cada registro pertence a um escritório. O escritório é resolvido em cada requisição, e toda consulta a dados do escritório é filtrada por ele.',
        ],
        points: [
            'Testes automatizados tentam acessar dados de outro escritório e esperam a recusa.',
            'Quando um registro é de outro escritório, a resposta é "não encontrado", sem revelar que ele existe.',
            'Perfis e permissões definem o que cada pessoa da equipe pode ver e fazer.',
        ],
    },
    {
        id: 'segredo-de-justica',
        eyebrow: 'Art. 189 CPC',
        title: 'Processos em segredo de justiça',
        paragraphs: ['Processos marcados como sigilosos têm tratamento próprio, do banco de dados à tela.'],
        points: [
            'Dados sigilosos e credenciais de tribunais ficam criptografados em repouso.',
            'A visibilidade é restrita às pessoas autorizadas, e cada acesso fica registrado.',
            'Esses dados não aparecem em logs, mensagens de erro ou pedidos a provedores de IA.',
        ],
    },
    {
        id: 'prazos',
        eyebrow: 'Art. 219 CPC',
        title: 'Prazos determinísticos, nunca estimados por IA',
        paragraphs: [
            'Prazos processuais em dias úteis e prazos materiais em dias corridos são calculados por código determinístico, com o calendário de feriados e suspensões de cada tribunal.',
        ],
        points: [
            'Cada regra de contagem tem testes que citam o dispositivo legal correspondente.',
            'O sistema registra o prazo interno da equipe e o prazo fatal separadamente.',
            'A conferência final do prazo continua sendo responsabilidade do advogado.',
        ],
    },
    {
        id: 'lgpd-ia',
        eyebrow: 'LGPD · Lei 13.709/2018',
        title: 'Minimização de dados antes de qualquer IA',
        paragraphs: [
            'O uso de IA depende de habilitação pelo escritório. Antes de um texto seguir para um provedor de modelos, um filtro de redação remove identificadores pessoais.',
        ],
        points: [
            'Conteúdo de processos sigilosos e credenciais nunca são enviados a provedores de IA.',
            'Agentes apresentam um plano que a equipe pode editar e aprovar antes da execução.',
            'Consentimento de leads do site é registrado, e há fluxos de exportação e exclusão de dados.',
        ],
    },
    {
        id: 'auditoria',
        eyebrow: 'Auditoria',
        title: 'Registro de atividades somente de inclusão',
        paragraphs: [
            'Ações relevantes geram entradas em um registro de atividades somente de inclusão: a aplicação não edita essas entradas e só remove as que a política de retenção prevê.',
        ],
        points: [
            'Chamadas a modelos de IA registram entradas, modelo usado, ferramentas e citações.',
            'Tudo o que for protocolado, enviado para fora ou assinado exige aprovação humana.',
            'Políticas de retenção definem por quanto tempo cada tipo de dado é guardado.',
        ],
    },
];
