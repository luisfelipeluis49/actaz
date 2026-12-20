/**
 * Shared pt-BR copy for ActaZ's marketing site (#210, redesign #380). Honest claims only: every
 * statement describes shipped behaviour (docs/roadmap.md M0-M11). No certifications, no
 * customers, no prices, no promised legal outcomes.
 */
import type { FaqItem } from './types';

export const DEMO_HREF = '/contato';
export const DEMO_LABEL = 'Solicitar demonstração';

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
        answer: 'Você preenche o formulário de contato e nossa equipe agenda uma apresentação guiada pelos módulos do ActaZ, com dados fictícios, conforme o perfil do escritório.',
    },
];

export const FOOTER_NOTE =
    'O ActaZ é uma ferramenta de gestão para escritórios de advocacia. Não presta serviços jurídicos nem substitui o juízo profissional do advogado. O tratamento de dados segue a LGPD (Lei 13.709/2018), e o sigilo profissional observa o Estatuto da Advocacia (Lei 8.906/1994).';

export const FOOTER_TAGLINE =
    'ERP jurídico para escritórios brasileiros: Jurídico, CRM e Administrativo em um só sistema.';
