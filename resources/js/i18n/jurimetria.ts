/** pt-BR strings for case outcomes and the jurimetrics page (#71, #186). */
export const outcomeLabels: Record<string, string> = {
    procedente: 'Procedente',
    parcialmente_procedente: 'Parcialmente procedente',
    improcedente: 'Improcedente',
    acordo: 'Acordo',
    desistencia: 'Desistência',
    extinto_sem_merito: 'Extinto sem resolução do mérito',
    outro: 'Outro',
};

export const outcomeOptions = Object.entries(outcomeLabels).map(([value, label]) => ({ value, label }));

export const outcomeText = {
    title: 'Desfecho do processo',
    intro: 'Registre o resultado do ponto de vista do cliente do escritório. Alimenta a jurimetria e a taxa de êxito.',
    none: 'Sem desfecho registrado.',
    outcome: 'Desfecho',
    noOutcome: 'Sem desfecho',
    at: 'Data do desfecho',
    amount: 'Valor (R$)',
    amountHint: 'Opcional. Valor obtido ou pago, por exemplo 1.234,56.',
    save: 'Salvar desfecho',
    saving: 'Salvando…',
    clearHint: 'Para limpar o desfecho, escolha “Sem desfecho” e salve.',
    staleHint: 'Se outra aba alterou o desfecho, recarregue a página antes de salvar.',
    saved: 'Desfecho do processo salvo.',
};

export const jurimetriaText = {
    title: 'Jurimetria',
    intro: 'Estatísticas históricas do próprio escritório, calculadas sobre os desfechos registrados. Não há modelo de IA nem aconselhamento jurídico: são frequências observadas, que não garantem resultados futuros.',
    privacy:
        'Processos sigilosos ou confidenciais que você não pode ver não entram nas contagens. Grupos com menos de 5 processos não são exibidos.',
    filters: 'Filtros',
    from: 'Mês inicial',
    to: 'Mês final',
    responsible: 'Responsável',
    allMembers: 'Todos os membros',
    polo: 'Polo do cliente',
    allPolos: 'Todos os polos',
    apply: 'Aplicar filtros',
    reportsLink: 'Ver na aba Taxa de êxito dos relatórios',
    insufficientHistory: 'Amostra insuficiente: há menos de 5 desfechos registrados no período.',
    totals: {
        n: 'Desfechos registrados',
        success: 'Taxa de êxito',
        settlement: 'Taxa de acordo',
        days: 'Duração média',
    },
    successHelp:
        'Êxito = procedente ou parcialmente procedente, sobre os processos decididos no mérito (procedente, parcialmente procedente e improcedente). Acordo = acordos sobre todos os desfechos.',
    distribution: 'Distribuição dos desfechos',
    noData: 'Nenhum grupo com 5 processos ou mais no período.',
    columns: {
        group: 'Grupo',
        n: 'Processos',
        success: 'Êxito',
        interval: 'IC 95%',
        settlement: 'Acordos',
        days: 'Duração média',
    },
    dimensions: {
        area: 'Por área de atuação',
        tribunal: 'Por tribunal / comarca',
        fase: 'Por fase',
        polo: 'Por polo do cliente',
        responsavel: 'Por responsável',
        cliente: 'Por tipo de cliente',
        periodo: 'Por mês do desfecho',
    },
    estimate: {
        title: 'Estimativa para um processo em andamento',
        help: 'Taxa observada entre processos semelhantes já encerrados (mesma área, tribunal e polo do cliente; se faltar amostra, a base é ampliada até a mesma área), com intervalo de Wilson de 95%. É estatística histórica, não aconselhamento jurídico.',
        select: 'Processo em andamento',
        choose: 'Escolha um processo',
        submit: 'Calcular estimativa',
        insufficient: 'Amostra insuficiente: há menos de 10 processos semelhantes decididos no mérito.',
        basis: {
            area_court_polo: 'Base: mesma área, tribunal e polo do cliente.',
            area_polo: 'Base: mesma área e polo do cliente (não há amostra suficiente no mesmo tribunal).',
            area_court: 'Base: mesma área de atuação e mesmo tribunal.',
            area: 'Base: mesma área de atuação (não há amostra suficiente no mesmo tribunal ou polo).',
        },
        sample: 'Processos semelhantes decididos no mérito',
        rate: 'Taxa de êxito observada',
        interval: 'Intervalo de confiança de 95%',
        settlement: 'Taxa de acordo entre os semelhantes',
    },
    empty: '—',
    days: 'dias',
} as const;
