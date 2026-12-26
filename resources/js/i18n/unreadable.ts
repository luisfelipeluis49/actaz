/** A stored text that no key opens (#519). The server never stores these words, and a form never shows them in a field. */
export const unreadableText = {
    /** The same words as `UNREADABLE_TEXT` on the server. */
    placeholder: 'Texto ilegível: fale com o suporte',
    /** Under an empty field of a form. */
    fieldHint: 'O texto guardado está ilegível. Deixe em branco para mantê-lo ou digite outro para substituí-lo.',
    /** The same, where the form does not accept an empty field. */
    replaceHint: 'O texto guardado está ilegível. O que você digitar substitui esse texto.',
    note: 'A nota guardada está ilegível. Deixe em branco para mantê-la ou digite outra para substituí-la.',
    templateTerms: 'Os termos guardados deste modelo estão ilegíveis. Preencha-os de novo ou exclua o modelo.',
    payment: 'O código de pagamento guardado está ilegível. Fale com o suporte.',
    paymentKey:
        'A chave guardada do provedor está ilegível: nenhuma cobrança é gerada, cancelada ou baixada. Um administrador precisa informar a chave de novo.',
    paymentToken:
        'O token guardado do webhook está ilegível: os avisos de pagamento do provedor são recusados. Um administrador precisa gerar outro token.',
    credential: 'O login ou a senha guardada está ilegível. Edite a credencial e digite de novo.',
    plan: 'O plano guardado está ilegível. Cancele-o e faça o pedido de novo.',
    planLost: 'O plano desta execução está guardado, mas não pôde ser lido.',
    caseNumber: 'Número CNJ ilegível',
    domicilioSecret:
        'As credenciais guardadas estão ilegíveis, e o Domicílio desta empresa não é consultado. Cadastre-as de novo.',
    domicilioCpf: 'CPF ilegível: remova e cadastre de novo',
    caseTitle: 'O texto deste processo está ilegível',
    caseShow:
        'O título, o número CNJ, o assunto, a parte contrária e a descrição estão guardados, mas não puderam ser lidos. O sigilo continua valendo, e os prazos já cadastrados não mudaram. Fale com o suporte: o texto ainda pode ser recuperado se ninguém o substituir.',
    /** For a judicial case, on its page and in its form. */
    caseNotSearched:
        'Enquanto o texto estiver ilegível, as publicações deste processo não são buscadas pelo número. Alguém precisa acompanhá-lo no tribunal.',
    /** The warning beside the one about the tribunals without publications. */
    unsearchedCases: (count: number) =>
        count === 1
            ? '1 processo não é buscado pelo número nas publicações'
            : `${count} processos não são buscados pelo número nas publicações`,
    unsearchedCasesHelp:
        'O número guardado está ilegível, e uma intimação pode passar sem aviso. Acompanhe no tribunal os processos que aparecem na lista como “Texto ilegível” e fale com o suporte.',
    caseForm:
        'Os campos título, número CNJ, assunto, parte contrária e descrição estão vazios porque o texto guardado não pôde ser lido. Deixe os cinco em branco para mantê-lo. Se você preencher algum deles, o que digitar substitui os cinco, e o texto guardado não poderá mais ser recuperado.',
};

/** What stands in the place of a CNJ number that the page does not have. */
export function missingCaseNumber(unreadable: boolean | undefined): string {
    return unreadable ? unreadableText.caseNumber : 'Sem número CNJ';
}

/** The hint of a field: that its text is lost, or else the usual one. */
export function hintFor(lost: boolean | undefined, usual?: string): string | undefined {
    return lost ? unreadableText.fieldHint : usual;
}
