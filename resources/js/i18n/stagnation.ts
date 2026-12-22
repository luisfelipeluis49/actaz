// pt-BR strings for stagnation alerts ("Processos parados", #31).

export const stagnationStrings = {
    title: 'Processos parados',
    intro: 'Processos ativos sem movimentação há pelo menos o número de dias configurado, e alertas de prazos legais de paralisação (art. 485, II e III, e art. 921 do CPC; art. 40 da Lei 6.830/1980). Movimentação inclui publicações, prazos, tarefas, compromissos, audiências, perícias e qualquer registro de atividade do processo. O alerta é resolvido sozinho quando o processo volta a ter movimentação e nunca altera o processo ou seus prazos.',
    rulesLink: 'Configurar dias de alerta',
    filters: {
        label: 'Filtros de processos parados',
        scope: 'Responsável',
        mine: 'Meus processos',
        all: 'Todos',
        status: 'Situação',
        open: 'Em aberto',
        dismissed: 'Descartados',
        practiceArea: 'Área',
        anyArea: 'Todas as áreas',
        apply: 'Filtrar',
    },
    columns: {
        case: 'Processo',
        responsible: 'Responsável',
        lastMovement: 'Última movimentação',
        days: 'Dias parado',
        threshold: 'Limite',
        actions: 'Ações',
    },
    empty: 'Nenhum processo parado neste filtro.',
    noResponsible: 'Sem responsável',
    daysValue: (days: number) => `${days} ${days === 1 ? 'dia' : 'dias'}`,
    dismissedUntil: (date: string) => `Volta a alertar em ${date} se continuar parado`,
    dismiss: 'Descartar',
    dismissTitle: 'Descartar alerta',
    dismissIntro:
        'O alerta não volta enquanto o processo continuar sem movimentação, a menos que você escolha uma data para ser lembrado de novo.',
    reason: 'Motivo',
    reasonHint: 'Por exemplo: aguardando sentença, processo suspenso por acordo.',
    until: 'Lembrar de novo em (opcional)',
    untilHint: 'Se o processo continuar parado, o alerta volta nesta data.',
    cancel: 'Cancelar',
    confirmDismiss: 'Descartar alerta',
    widget: {
        title: 'Meus processos parados',
        empty: 'Nenhum processo seu está parado.',
        count: (count: number) => (count === 1 ? '1 processo sem movimentação' : `${count} processos sem movimentação`),
        seeAll: 'Ver todos',
    },
    rules: {
        title: 'Dias de alerta de processos parados',
        intro: 'Um processo ativo gera alerta quando fica sem movimentação por este número de dias corridos (de 7 a 730). A regra da área do processo tem preferência sobre o padrão do escritório. Sem nenhuma regra, nenhum alerta é gerado.',
        back: 'Voltar para processos parados',
        area: 'Área',
        days: 'Dias sem movimentação',
        defaultArea: 'Padrão do escritório',
        save: 'Salvar',
        remove: 'Excluir',
        confirmRemove: 'Excluir esta regra?',
        add: 'Nova regra',
        create: 'Adicionar regra',
        empty: 'Nenhuma regra cadastrada: nenhum alerta será gerado.',
    },
    // Statutory stall periods (#106). Texts are for the lawyer to act on; alerts never change the case.
    kinds: {
        threshold: 'Limite do escritório',
        cpc_485_ii: 'Paralisação (art. 485, II, CPC)',
        cpc_485_iii: 'Abandono pelo autor (art. 485, III, CPC)',
        enforcement_suspension: 'Suspensão da execução (art. 921, CPC; art. 40, Lei 6.830/1980)',
        intercurrent_prescription: 'Prescrição intercorrente (art. 921, § 4º, CPC; art. 40, § 4º, Lei 6.830/1980)',
    } as Record<string, string>,
    lastMovementOrMilestone: 'Última movimentação / marco',
    stall: {
        title: 'Prazos legais de paralisação',
        intro: 'Avisos que se somam aos dias de alerta do escritório. Eles nunca alteram a situação do processo nem os prazos.',
        rule: 'Contados em dias e anos corridos, por serem prazos de paralisação e de prescrição, não prazos processuais (arts. 219, parágrafo único, 485, II e III, e 921 do CPC; art. 40 da Lei 6.830/1980).',
        define: 'Definir prazos legais',
        change: 'Alterar prazos legais',
        enforcementKind: 'Tipo de execução',
        enforcementNone: 'Não é execução',
        enforcementKinds: {
            execution: 'Execução de título extrajudicial (art. 921, CPC)',
            sentence_enforcement: 'Cumprimento de sentença (art. 921, § 7º, CPC)',
            tax_enforcement: 'Execução fiscal (art. 40, Lei 6.830/1980)',
        } as Record<string, string>,
        milestone: 'Ciência da primeira tentativa infrutífera',
        milestoneHint:
            'Data em que o exequente teve ciência da primeira tentativa infrutífera de localizar o devedor ou bens penhoráveis (art. 921, § 4º, CPC).',
        prescriptionYears: 'Prazo de prescrição do direito (anos)',
        prescriptionYearsHint: 'Prazo prescricional material da pretensão. Em branco na execução fiscal: 5 anos.',
        pendingSince: 'Ato a cargo do cliente (autor) pendente desde',
        pendingSinceHint:
            'Preencha quando houver ato ou diligência que cabe ao autor e ainda não foi cumprido; apague quando for cumprido (art. 485, III, CPC).',
        save: 'Salvar prazos legais',
        suspensionWarning: 'Alerta de 330 dias',
        suspensionEnd: 'Fim da suspensão (1 ano)',
        prescription: 'Prescrição intercorrente',
        yearsValue: (years: number) => (years === 1 ? '1 ano' : `${years} anos`),
        openAlerts: 'Alertas em aberto',
        noAlerts: 'Nenhum alerta em aberto neste processo.',
        notes: {
            before_lei_14195:
                'Processo iniciado antes da Lei 14.195/2021 (vigente desde 27/08/2021), que deu a redação atual ao art. 921 do CPC. O regime da prescrição intercorrente pode ser diferente, por isso não são gerados alertas automáticos de suspensão e prescrição: confira as datas manualmente.',
            opened_on_missing:
                'Informe a data de início do processo no cadastro: execuções iniciadas antes de 27/08/2021 (Lei 14.195/2021) podem seguir outro regime. Até lá, os alertas continuam sendo gerados.',
            prescription_years_missing: 'Sem o prazo de prescrição do direito, só os alertas da suspensão são gerados.',
        } as Record<string, string>,
    },
} as const;

/** The pt-BR message of a stagnation alert (#31 threshold or #106 statutory kinds). */
export function stagnationAlertMessage(
    alert: { kind: string; stage: string | null; days_without_movement: number; legal_date: string | null },
    formatDate: (iso: string) => string,
): string {
    const date = alert.legal_date ? formatDate(alert.legal_date) : '';
    switch (alert.kind) {
        case 'cpc_485_ii':
            return alert.stage === '365'
                ? 'Paralisação superior a 1 ano — verificar necessidade de impulsionamento'
                : 'Paralisação próxima a 1 ano — verificar necessidade de impulsionamento';
        case 'cpc_485_iii':
            return `Ato a cargo do autor pendente há ${alert.days_without_movement} dias — risco de abandono da causa (30 dias em ${date})`;
        case 'enforcement_suspension':
            return alert.stage === 'end'
                ? `Fim da suspensão de 1 ano em ${date} — a prescrição intercorrente está correndo`
                : `A suspensão de 1 ano termina em ${date} — verificar diligências para localizar o devedor ou bens`;
        case 'intercurrent_prescription':
            return alert.stage === 'reached'
                ? `Prazo de prescrição intercorrente atingido em ${date} — verificar o processo`
                : `Prescrição intercorrente em ${date} (faltam ${alert.stage} dias ou menos) — verificar bens ou causas de interrupção`;
        default:
            return '';
    }
}
