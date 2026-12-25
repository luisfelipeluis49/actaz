/** The opposing parties a firm marked as frequent (ADR 0025). */
export const frequentText = {
    title: 'Partes frequentes',
    description: 'Partes contrárias que não geram aviso quando também são parte contrária em outro processo.',
    empty: 'Nenhuma parte frequente. Para marcar uma, verifique os conflitos de um processo ou de uma oportunidade e use “Não avisar mais sobre esta parte”.',
    party: 'Parte',
    chooseParty: 'Escolha a parte',
    reason: 'Motivo',
    reasonHelp: 'Por exemplo: ré em muitos processos do escritório. Não cite pessoas.',
    cnpj: 'CNPJ (opcional)',
    cnpjHelp: 'Somente empresas e órgãos públicos. CPF não é aceito.',
    cnpjSaved: 'CNPJ registrado',
    markedBy: 'Marcada por',
    markedOn: 'Data',
    actions: 'Ações',
    mark: 'Não avisar mais sobre esta parte',
    effect: 'Novas verificações deixam de avisar quando esta parte é a parte contrária aqui e também em outro processo do escritório. Se ela for ou virar contato, lead, cliente ou ex-cliente, o aviso continua.',
    save: 'Não avisar mais',
    cancel: 'Cancelar',
    undo: 'Voltar a avisar',
    undoLabel: (name: string) => `Voltar a avisar sobre ${name}`,
    undoTitle: (name: string) => `Voltar a avisar sobre ${name}?`,
    undoDescription: 'As próximas verificações voltam a avisar sobre esta parte.',
    note: (name: string, cases: number) => {
        const lead = `${name} é parte contrária frequente`;
        if (cases === 0) return `${lead}: processos contra essa parte não geram aviso.`;
        return cases === 1 ? `${lead}: 1 processo não gera aviso.` : `${lead}: ${cases} processos não geram aviso.`;
    },
};
