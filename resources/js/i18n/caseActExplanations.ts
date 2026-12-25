// pt-BR strings for plain-language case-act explanations (#220, ADR 0082).
import type { BadgeTone } from '../components/ui';

export const explanationText = {
    section: {
        title: 'Explicações em linguagem simples para o cliente',
        subtitle:
            'O texto nasce de uma publicação ou movimentação do processo. Nada chega ao Portal do Cliente nem ao WhatsApp sem a aprovação de um advogado, e toda data, valor ou número é conferido com os fatos do ato.',
        listLabel: 'Explicações do processo',
        empty: 'Nenhuma explicação gerada para este processo.',
        waiting: (drafts: number) => {
            if (drafts === 0) return 'Nenhum rascunho à espera de revisão.';
            return drafts === 1 ? '1 rascunho à espera de revisão.' : `${drafts} rascunhos à espera de revisão.`;
        },
    },
    generate: {
        open: 'Novo rascunho',
        title: 'Gerar novo rascunho',
        actLabel: 'Ato processual',
        actPlaceholder: 'Selecione um ato…',
        actHint: 'As publicações e movimentações mais recentes deste processo.',
        kindLabel: 'Tipo do ato (opcional)',
        kindPlaceholder: 'Identificar automaticamente',
        kindHint: 'Em branco, o tipo vem do texto do ato.',
        submit: 'Gerar rascunho',
        submitting: 'Gerando…',
        actRequired: 'Selecione o ato que deseja explicar.',
    },
    review: {
        open: 'Revisar e aprovar',
        change: 'Alterar texto e canais',
        formLabel: (act: string) => `Revisão da explicação: ${act}`,
        textLabel: 'Texto para o cliente',
        textHint: 'É exatamente isto que o cliente vai ler.',
        publish: 'Publicar no Portal do Cliente',
        whatsapp: 'Avisar o cliente por WhatsApp',
        portalOnly:
            'Processo confidencial: esta explicação não é enviada por WhatsApp. Se o cliente perguntar por lá, o assistente responde com o que está liberado no processo.',
        whatsappHint: 'Passadas 24 horas da última mensagem do cliente, é preciso que ele tenha autorizado o envio.',
        approve: 'Aprovar explicação',
        approveAndSend: 'Aprovar e enviar',
        approving: 'Aprovando…',
        reject: 'Rejeitar',
        rejecting: 'Rejeitando…',
        rejectTitle: 'Rejeitar esta explicação?',
        rejectConfirm: 'Ela deixa de aparecer no Portal do Cliente e não pode ser reaberta.',
        textRequired: 'Informe o texto aprovado da explicação antes de confirmar.',
        channelsLegend: 'Como o cliente recebe',
    },
    readOnly: {
        approvedAt: 'Aprovada em',
        rejectedAt: 'Rejeitada em',
        sentAt: 'Enviada por WhatsApp em',
        textLabel: 'Texto aprovado',
        draftLabel: 'Rascunho gerado',
        writtenBy: (model: string) => `Escrito por IA (${model})`,
    },
    guard: {
        rejected: (tokens: string[]) =>
            `Guarda numérica ativada: o texto sugerido continha dados fora dos fatos (${tokens.join(', ')}) e foi substituído por modelo seguro.`,
        fallback: 'Modelo determinístico seguro',
        verified: 'Fatos numéricos verificados',
    },
    badges: {
        portal: 'Visível no Portal',
        whatsappSession: 'WhatsApp enviado · Via janela 24h',
        whatsappTemplate: 'WhatsApp enviado · Via modelo utilitário (atualizacao_portal)',
        whatsappSent: 'WhatsApp enviado',
    },
    source: {
        publication: 'Publicação',
        process_movement: 'Movimentação',
    } as Record<string, string>,
    meta: {
        actDate: 'Data do ato',
        noDate: 'Sem data',
        model: 'Modelo',
    },
    portal: {
        title: 'O que aconteceu no seu processo',
        intro: 'Explicamos, em linguagem simples, os últimos atos do seu processo.',
        reviewed: 'Explicação revisada e aprovada pela equipe do escritório.',
        listLabel: 'Explicações dos atos do processo',
    },
} as const;

export const actKindOptions = [
    { value: 'citacao', label: 'Citação' },
    { value: 'audiencia', label: 'Audiência' },
    { value: 'sentenca', label: 'Sentença' },
    { value: 'transito', label: 'Trânsito em julgado' },
    { value: 'despacho', label: 'Despacho' },
    { value: 'decisao', label: 'Decisão' },
    { value: 'publicacao', label: 'Publicação' },
    { value: 'movimentacao', label: 'Movimentação' },
];

const STATUS_LABELS: Record<string, string> = {
    draft: 'Rascunho',
    approved: 'Aprovada',
    sent: 'Enviada',
    rejected: 'Rejeitada',
};

const STATUS_TONES: Record<string, BadgeTone> = {
    draft: 'warning',
    approved: 'success',
    sent: 'info',
    rejected: 'neutral',
};

export function explanationStatusLabel(status: string, fallback?: string): string {
    return STATUS_LABELS[status] ?? fallback ?? status;
}

export function explanationStatusTone(status: string): BadgeTone {
    return STATUS_TONES[status] ?? 'neutral';
}

export function sourceKindLabel(kind: string): string {
    return explanationText.source[kind] ?? kind;
}

/** Shortens an act preview for a `<select>` option without cutting a word in half. */
export function truncatePreview(text: string, max = 80): string {
    const clean = text.replace(/\s+/g, ' ').trim();
    if (clean.length <= max) return clean;
    const cut = clean.slice(0, max);
    const space = cut.lastIndexOf(' ');
    return `${(space > max / 2 ? cut.slice(0, space) : cut).trimEnd()}…`;
}
