/**
 * pt-BR copy for ActaZ's marketing site (#210). Honest claims only: every statement describes
 * shipped behaviour (docs/roadmap.md M0–M8). No certifications, no promised legal outcomes.
 */
import type { FaqItem } from './types';

export const NAV_LINKS = [
    { href: '/', label: 'Início' },
    { href: '/seguranca', label: 'Segurança' },
    { href: '/planos', label: 'Planos' },
    { href: '/contato', label: 'Contato' },
] as const;

export const DEMO_HREF = '/contato';
export const DEMO_LABEL = 'Solicitar demonstração';

export const HERO = {
    eyebrow: 'ERP jurídico para escritórios brasileiros',
    title: 'Rigor de cartório, fluidez de software moderno.',
    lead: 'O ActaZ reúne prazos processuais, publicações, CRM, financeiro, documentos e agentes de IA revisáveis em um só sistema, com isolamento por escritório e sigilo tratado na arquitetura.',
    imageAlt:
        'Estátua de mármore de Têmis, de olhos vendados, segurando a balança diante de colunas clássicas ao entardecer.',
};

export type Pillar = { title: string; text: string; reference: string };

export const PILLARS: Pillar[] = [
    {
        title: 'Isolamento multi-tenant',
        text: 'Cada consulta a dados do escritório é filtrada pelo escritório resolvido na requisição, com testes automatizados de isolamento.',
        reference: 'Arquitetura',
    },
    {
        title: 'Motor de prazos determinístico',
        text: 'Prazos em dias úteis calculados por código testado, com calendário de cada tribunal. Nenhum prazo é calculado por IA.',
        reference: 'Art. 219 CPC',
    },
    {
        title: 'Segredo de justiça',
        text: 'Processos sigilosos têm dados criptografados, visibilidade restrita e registro de acesso, e não são enviados a provedores de IA.',
        reference: 'Art. 189 CPC',
    },
    {
        title: 'LGPD e EOAB',
        text: 'Minimização de dados, consentimento registrado, fluxos de exportação e exclusão e política de retenção.',
        reference: 'Lei 13.709/2018 · Lei 8.906/1994',
    },
];

export const SECURITY_BAND = {
    title: 'Segurança, LGPD e sigilo profissional como requisitos de arquitetura',
    lead: 'O sigilo do cliente não é uma configuração opcional. Ele orienta como os dados são guardados, quem pode vê-los e o que pode ou não sair do sistema.',
    points: [
        'Dados de processos em segredo de justiça e credenciais de tribunais ficam criptografados em repouso.',
        'Antes de qualquer envio a um provedor de IA, identificadores pessoais passam por um filtro de redação.',
        'Agentes de IA propõem; uma pessoa do escritório aprova tudo o que for protocolado, enviado ou assinado.',
        'Ações relevantes ficam em um registro de atividades somente de inclusão, para auditoria interna.',
    ],
};

export const HOME_FAQ: FaqItem[] = [
    {
        question: 'O ActaZ calcula prazos com inteligência artificial?',
        answer: 'Não. Prazos processuais e materiais são calculados por um motor determinístico, coberto por testes que citam a regra legal aplicável, como o Art. 219 do CPC. A IA nunca define datas de prazo.',
    },
    {
        question: 'De onde vêm as publicações e intimações?',
        answer: 'O ActaZ captura publicações do DJEN, de Diários de Justiça estaduais e do Domicílio Judicial Eletrônico, e as organiza em uma fila de triagem para a equipe revisar.',
    },
    {
        question: 'Os dados do meu escritório ficam separados dos de outros escritórios?',
        answer: 'Sim. Todos os dados pertencem a um escritório e toda consulta é filtrada por ele. O isolamento entre escritórios é verificado por testes automatizados.',
    },
    {
        question: 'Os agentes de IA podem protocolar ou enviar documentos sozinhos?',
        answer: 'Não. Os agentes apresentam um plano e uma minuta com fontes citadas. Uma pessoa do escritório revisa e aprova tudo o que for protocolado, enviado para fora ou assinado.',
    },
    {
        question: 'Como funciona a demonstração?',
        answer: 'Você preenche o formulário de contato e nossa equipe agenda uma apresentação com dados fictícios. Agendamos uma apresentação guiada pelos módulos do ActaZ conforme o perfil do escritório.',
    },
];

export const FOOTER_NOTE =
    'O ActaZ é uma ferramenta de gestão para escritórios de advocacia. Não presta serviços jurídicos nem substitui o juízo profissional do advogado. O tratamento de dados segue a LGPD (Lei 13.709/2018), e o sigilo profissional observa o Estatuto da Advocacia (Lei 8.906/1994).';

export const CTA_BAND = {
    title: 'Veja o ActaZ com os fluxos do seu escritório',
    text: 'Em uma conversa online, mostramos prazos, publicações, CRM e financeiro com dados fictícios e respondemos às suas dúvidas sobre segurança e LGPD.',
};
