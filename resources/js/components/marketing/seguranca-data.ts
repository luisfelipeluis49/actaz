/**
 * Copy of /seguranca (canvas Seguranca.dc.html). Each statement describes an architectural
 * property that exists in the codebase today (ADRs 0003, 0011, 0014, 0017, 0019, 0046, 0050,
 * 0051, 0075). No certification or compliance seal is claimed.
 */
export const PILLARS = [
    {
        t: 'Isolamento por escritório',
        d: 'Cada consulta a dados do escritório é filtrada pelo escritório da requisição, com testes automatizados de isolamento.',
        ref: 'Arquitetura',
        icon: 'M3 21h18M5 21V8l7-5 7 5v13M9 21v-6h6v6',
    },
    {
        t: 'Prazos determinísticos',
        d: 'Dias úteis calculados por código testado, com o calendário de cada tribunal. A IA nunca define datas.',
        ref: 'Art. 219 do CPC',
        icon: 'M4 5h16v15H4zM4 9h16M8 3v4M16 3v4M8 13h3M8 16h6',
    },
    {
        t: 'Segredo de justiça',
        d: 'Processos sigilosos têm dados criptografados, visibilidade restrita e registro de cada acesso.',
        ref: 'Art. 189 do CPC',
        icon: 'M6 11V8a6 6 0 0 1 12 0v3M5 11h14v10H5zM12 15v2',
    },
    {
        t: 'LGPD e sigilo profissional',
        d: 'Minimização de dados, consentimento registrado, pedidos de titulares em 15 dias e política de retenção.',
        ref: 'Lei 13.709/2018 e Lei 8.906/1994',
        icon: 'M12 3l8 4v5c0 5-3.5 8-8 9-4.5-1-8-4-8-9V7zM9 12l2 2 4-4',
    },
];

export const CONTROLS = [
    { t: 'Níveis de sigilo', d: 'Normal, confidencial e sigiloso em processos e documentos.' },
    { t: 'Acesso emergencial', d: 'Para processos confidenciais: outra pessoa aprova, e o acesso expira em 24 horas.' },
    { t: 'Dois fatores', d: 'TOTP com códigos de recuperação e bloqueio após tentativas falhas.' },
    { t: 'Segregação de funções', d: 'Quem aprova não é quem executa; revogação imediata de acesso.' },
    { t: 'Incidentes e encarregado', d: 'Registro de incidentes (LGPD Art. 48) e dados do encarregado.' },
];

export const AI_FLOW = [
    {
        kicker: 'Dados do escritório',
        title: 'Processos, documentos e financeiro',
        text: 'O que o assistente for criar ou alterar espera a aprovação de uma pessoa.',
        dark: false,
    },
    {
        kicker: 'Filtro de redação',
        title: 'CPF, CNPJ, OAB, número do processo, e-mail e telefone viram marcadores',
        text: 'No texto, antes do envio. É minimização, não anonimização: nomes e endereços permanecem.',
        dark: true,
    },
    {
        kicker: 'Provedor de IA',
        title: 'Recebe só o necessário para responder',
        text: 'O consumo de cada chamada fica registrado por escritório.',
        dark: false,
    },
];
