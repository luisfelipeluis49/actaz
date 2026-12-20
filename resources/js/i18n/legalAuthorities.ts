/** pt-BR copy and formatters for the STF/STJ legal-authority corpus (#215, ADR 0080). */

export const legalAuthoritiesText = {
    navLabel: 'Jurisprudência',
    pageTitle: 'Jurisprudência e Súmulas (STF/STJ)',
    headTitle: 'Jurisprudência e Súmulas — ActaZ',
    subtitle:
        'Acervo oficial somente leitura para consulta e citações do Assistente. A verificação de vigência na fonte oficial permanece sob responsabilidade do advogado.',
    syncDisabled:
        'A atualização automática do acervo está desativada neste ambiente. As datas de consulta indicam a última coleta na fonte oficial.',
    filters: {
        title: 'Filtrar acervo',
        search: 'Buscar',
        searchPlaceholder: 'Número, palavra-chave ou trecho do enunciado',
        court: 'Tribunal',
        kind: 'Tipo',
        validity: 'Vigência',
        all: 'Todos',
        allFeminine: 'Todas',
        submit: 'Filtrar',
        clear: 'Limpar',
    },
    resultCount: (total: number) => (total === 1 ? '1 enunciado encontrado' : `${total} enunciados encontrados`),
    listCaption: 'Enunciados do acervo',
    emptyTitle: 'Nenhum enunciado encontrado',
    emptyBody: 'Ajuste a busca ou limpe os filtros para ver todo o acervo oficial.',
    validity: {
        vigente: 'Vigente',
        cancelada: 'Cancelada',
        superada: 'Superada',
        revogada: 'Revogada',
        parcialmenteRevogada: 'Parcialmente revogada',
        unverified: 'Não verificado',
        label: 'Vigência',
    },
    unverifiedFallbackWarning:
        'Vigência não confirmada automaticamente; confirme no portal oficial do tribunal antes de citar.',
    officialSource: 'Fonte oficial',
    opensInNewTab: '(abre em nova aba)',
    noSafeSource: 'Link oficial indisponível',
    retrievedOn: (date: string) => `Consultado em ${date}`,
    publishedOn: (date: string) => `Publicado em ${date}`,
    edition: (edition: string) => `Edição: ${edition}`,
    oabReminder:
        'Rascunho de pesquisa: confirme o enunciado e a vigência na fonte oficial antes de citar em peças (dever de diligência, EOAB).',
    show: {
        back: '← Voltar à jurisprudência',
        enunciadoTitle: 'Enunciado',
        enunciadoNotice:
            'Texto coletado da fonte oficial do tribunal. Antes de citar em peça, o advogado deve conferir a redação e a vigência no portal oficial.',
        provenanceTitle: 'Proveniência oficial',
        provenanceDescription: 'Origem e integridade do texto armazenado no acervo.',
        sourceUrl: 'Fonte oficial',
        editionLabel: 'Edição',
        publishedLabel: 'Publicação',
        retrievedLabel: 'Consultado em',
        checkedLabel: 'Vigência verificada em',
        notChecked: 'Não verificada',
        hashLabel: 'Hash SHA-256 do texto',
        revisionsTitle: 'Histórico de revisões',
        revisionsDescription: 'Alterações de texto ou de vigência detectadas nas coletas da fonte oficial.',
        revisionsEmpty: 'Nenhuma alteração de texto ou status detectada desde a coleta inicial.',
        detectedOn: (date: string) => `Detectada em ${date}`,
        previousStatus: 'Vigência anterior',
        newStatus: 'Nova vigência',
        previousText: 'Enunciado anterior',
        newText: 'Novo enunciado',
        previousHash: 'SHA-256 anterior',
        newHash: 'SHA-256 novo',
    },
    citations: {
        authorityTitle: 'Jurisprudência citada',
    },
} as const;

const PLAIN_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;

/**
 * `dd/MM/yyyy` in America/Sao_Paulo. Plain dates (`2026-12-20`) are civil dates and are
 * never shifted by timezone; timestamps are converted to São Paulo time.
 */
export function formatAuthorityDate(value: string | null | undefined): string {
    if (!value) return '—';
    const plain = PLAIN_DATE.exec(value.trim());
    if (plain) return `${plain[3]}/${plain[2]}/${plain[1]}`;
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return value;
    return new Intl.DateTimeFormat('pt-BR', {
        timeZone: 'America/Sao_Paulo',
        day: '2-digit',
        month: '2-digit',
        year: 'numeric',
    }).format(date);
}
