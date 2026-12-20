// pt-BR copy for the editorial review checklist shown on agent drafts (#219).
// The checklist is advisory only: it never edits text, and the lawyer remains the author.
export const draftLintText = {
    summaryTitle: 'Checklist de revisão editorial',
    summaryCount: (count: number) => (count === 1 ? '1 ponto para revisar' : `${count} pontos para revisar`),
    authorshipNote:
        'Sugestões de revisão editorial (somente leitura). Nenhum trecho é alterado automaticamente; a autoria e a edição final são do advogado.',
    lineLabel: (line: number) => `Linha ${line}`,
    excerptLabel: 'Trecho apontado',
    listLabel: 'Pontos para revisar',
    draftContentToggle: 'Ver texto da minuta',
};
