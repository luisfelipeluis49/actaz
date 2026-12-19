/**
 * Placeholder pricing (#210 out of scope: "Real pricing and legal copy approval"). Every tier is
 * explicitly "sob consulta": no price is invented until the owner approves real pricing.
 */
import type { FaqItem } from './types';

export type Tier = {
    id: string;
    name: string;
    audience: string;
    price: string;
    highlights: string[];
    featured?: boolean;
};

export const PLANS_NOTICE =
    'Os planos abaixo são uma referência de escopo e ainda não têm preço definido. Os valores são sob consulta e a proposta comercial considera o tamanho da equipe e os módulos contratados.';

export const TIERS: Tier[] = [
    {
        id: 'essencial',
        name: 'Essencial',
        audience: 'Advocacia autônoma e escritórios em início de operação',
        price: 'Sob consulta',
        highlights: ['Processos e prazos determinísticos', 'Publicações DJEN, DJE e Domicílio', 'Agenda e tarefas'],
    },
    {
        id: 'profissional',
        name: 'Profissional',
        audience: 'Escritórios com equipe e carteira em crescimento',
        price: 'Sob consulta',
        highlights: ['Tudo do Essencial', 'CRM jurídico e financeiro completo', 'GED, cofre e portal do cliente'],
        featured: true,
    },
    {
        id: 'escritorio',
        name: 'Escritório',
        audience: 'Sociedades com várias áreas e unidades',
        price: 'Sob consulta',
        highlights: ['Tudo do Profissional', 'Agentes de IA com plano revisável', 'WhatsApp Cloud API e conectores'],
    },
];

/** One row of the comparison table: label + one cell per tier, in TIERS order. */
export const COMPARISON: { feature: string; values: [string, string, string] }[] = [
    { feature: 'Processos, prazos e agenda', values: ['Incluído', 'Incluído', 'Incluído'] },
    { feature: 'Captura de publicações', values: ['Incluído', 'Incluído', 'Incluído'] },
    { feature: 'Segredo de justiça e trilha de auditoria', values: ['Incluído', 'Incluído', 'Incluído'] },
    { feature: 'CRM jurídico e propostas', values: ['Opcional', 'Incluído', 'Incluído'] },
    { feature: 'Financeiro, boleto e PIX', values: ['Opcional', 'Incluído', 'Incluído'] },
    { feature: 'GED, cofre e assinaturas', values: ['Opcional', 'Incluído', 'Incluído'] },
    { feature: 'Portal do cliente', values: ['Não incluído', 'Incluído', 'Incluído'] },
    { feature: 'Agentes de IA', values: ['Não incluído', 'Opcional', 'Incluído'] },
    { feature: 'WhatsApp Cloud API', values: ['Não incluído', 'Opcional', 'Incluído'] },
];

export const PLANS_FAQ: FaqItem[] = [
    {
        question: 'Por que os planos não mostram preço?',
        answer: 'Os preços ainda estão em definição. Até lá, cada proposta é feita sob consulta, de acordo com o tamanho da equipe e os módulos escolhidos.',
    },
    {
        question: 'Posso começar com poucos módulos e ampliar depois?',
        answer: 'Sim. Os módulos são independentes e podem ser habilitados conforme a necessidade do escritório.',
    },
    {
        question: 'O custo dos provedores de IA e do WhatsApp está incluído?',
        answer: 'Essas condições fazem parte da proposta comercial. Mensagens do WhatsApp seguem as regras e a tabela de preços da Meta.',
    },
    {
        question: 'Como meus dados são tratados se eu encerrar o contrato?',
        answer: 'O escritório pode exportar seus dados, e a exclusão segue as regras de retenção configuradas e as obrigações legais aplicáveis.',
    },
];
