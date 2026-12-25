/** A stored text that no key opens (#519). The server never stores these words, and a form never shows them in a field. */
export const unreadableText = {
    /** The same words as `UNREADABLE_TEXT` on the server. */
    placeholder: 'Texto ilegível: fale com o suporte',
    /** Under an empty field of a form. */
    fieldHint: 'O texto guardado está ilegível. Deixe em branco para mantê-lo ou digite outro para substituí-lo.',
    caseNumber: 'Número CNJ ilegível',
    caseTitle: 'O texto deste processo está ilegível',
    caseShow:
        'O título, o número CNJ, o assunto, a parte contrária e a descrição estão guardados, mas não puderam ser lidos. O sigilo e os prazos continuam como estavam. Fale com o suporte: o texto ainda pode ser recuperado se ninguém o substituir.',
    caseForm:
        'Os campos título, número CNJ, assunto, parte contrária e descrição estão vazios porque o texto guardado não pôde ser lido. Deixe os cinco em branco para mantê-lo. Se você preencher algum deles, o que digitar substitui os cinco, e o texto guardado não poderá mais ser recuperado.',
};

/** What stands in the place of a CNJ number that the page does not have. */
export function missingCaseNumber(unreadable: boolean | undefined): string {
    return unreadable ? unreadableText.caseNumber : 'Sem número CNJ';
}
